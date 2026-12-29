"""Cria a receita que o aplicativo usa para montar o modelo com os pesos oficiais.

Uso: make_recipe.py <modelo.onnx> <receita.zip> <pesos baixados> <endereço dos pesos> [...]

htdemucs: https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th
htdemucs_6s: https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/5c90dfd2-34c22ccb.th
scnet-xl: https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/download/v1.0.15/model_scnet_ep_36_sdr_10.0891.ckpt
beats:    https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/small0.ckpt
chords-cnn: os cinco cache_data/*.best.sdict de
          https://github.com/music-x-lab/ISMIR2019-Large-Vocabulary-Chord-Recognition
"""

import hashlib
import io
import json
import sys
import zipfile

import numpy as np
import onnx

SMALLEST = 256  # tensores menores ficam no grafo


def locate(model, data, position):
    """Procura pelo começo do tensor: a busca de um trecho de megabytes pode demorar demais."""
    while model[(position := model.index(data[:64], position)) : position + len(data)] != data:
        position += 1
    return position


def by_name(weights):
    """Tensores de um arquivo compactado, achados pelo nome."""
    exact, by_size = {}, {}
    archive = zipfile.ZipFile(io.BytesIO(weights))
    # O htdemucs é publicado em meia precisão; o SCNet, em precisão simples.
    half = b"HalfStorage" in archive.read(next(n for n in archive.namelist() if n.endswith("data.pkl")))
    for name in archive.namelist():
        if "/data/" in name and (half or archive.getinfo(name).file_size % 4 == 0):
            values = np.frombuffer(archive.read(name), "<f2" if half else "<f4").astype("<f4")
            exact.setdefault(values.tobytes(), name)
            by_size.setdefault(values.size, []).append((name, values))

    def find(tensor):
        if tensor.raw_data in exact:
            return {"tensor": exact[tensor.raw_data]}
        if tensor.data_type == onnx.TensorProto.FLOAT and len(tensor.dims) == 2:
            columns, rows = tensor.dims
            original = np.frombuffer(tensor.raw_data, "<f4").reshape(columns, rows).T.ravel()
            for name, values in by_size.get(original.size, []):
                if np.array_equal(values, original):
                    return {"transposed": [name, rows, columns]}
        return None

    return half, find


def gates(tensor, weights):
    """LSTM: o ONNX junta as direções e muda a ordem das portas, que têm o mesmo tamanho."""
    size = len(tensor.raw_data) // tensor.dims[0] // 4
    starts = [weights.find(tensor.raw_data[i : i + size]) for i in range(0, len(tensor.raw_data), size)]
    return None if min(starts) < 0 else [{"slice": [start, size]} for start in starts]


def by_position(weights):
    """Tensores em precisão simples, achados pela posição no arquivo sem compressão."""

    def find(tensor):
        if tensor.data_type != onnx.TensorProto.FLOAT:
            return None
        if (start := weights.find(tensor.raw_data)) >= 0:
            return {"slice": [start, len(tensor.raw_data)]}
        if len(tensor.dims) == 2:
            columns, rows = tensor.dims
            original = np.frombuffer(tensor.raw_data, "<f4").reshape(columns, rows).T.tobytes()
            if (start := weights.find(original)) >= 0:
                return {"transposed_slice": [start, rows, columns]}
        if len(tensor.dims) == 3:
            return gates(tensor, weights)
        return None

    return find


def main():
    source, target = sys.argv[1:3]
    model = open(source, "rb").read()
    files = [open(path, "rb").read() for path in sys.argv[3::2]]
    sources = [
        {"url": url, "bytes": len(file), "sha256": hashlib.sha256(file).hexdigest()}
        for url, file in zip(sys.argv[4::2], files, strict=True)
    ]
    weights = b"".join(files)

    try:
        half, find = by_name(weights)
    except zipfile.BadZipFile:
        half, find = False, by_position(weights)

    parts, graph, position = [], b"", 0
    for tensor in onnx.load_from_string(model).graph.initializer:
        part = len(tensor.raw_data) >= SMALLEST and find(tensor)
        if not part:
            continue
        start = locate(model, tensor.raw_data, position)
        parts += [{"graph": start - position}, *(part if isinstance(part, list) else [part])]
        graph += model[position:start]
        position = start + len(tensor.raw_data)
    parts.append({"graph": len(model) - position})
    graph += model[position:]

    recipe = {
        **sources[0],
        # Os outros arquivos entram em seguida: as posições contam a partir do primeiro.
        "others": sources[1:],
        "half": half,
        "model_sha256": hashlib.sha256(model).hexdigest(),
        "parts": parts,
    }
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as output:
        output.writestr("recipe.json", json.dumps(recipe))
        output.writestr("graph.bin", graph)
    print(f"{len(parts)} partes, {len(graph)} bytes de grafo")


if __name__ == "__main__":
    main()
