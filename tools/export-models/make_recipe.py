"""Cria a receita que o aplicativo usa para montar o modelo com os pesos oficiais.

Uso: make_recipe.py <modelo.onnx> <pesos baixados> <endereço dos pesos> <receita.zip>

htdemucs: https://dl.fbaipublicfiles.com/demucs/hybrid_transformer/955717e8-8726e21a.th
scnet-xl: https://github.com/ZFTurbo/Music-Source-Separation-Training/releases/download/v1.0.15/model_scnet_ep_36_sdr_10.0891.ckpt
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


def main():
    source, weights, url, target = sys.argv[1:5]
    model = open(source, "rb").read()
    weights = open(weights, "rb").read()
    digest = hashlib.sha256(weights).hexdigest()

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

    parts, graph, position = [], b"", 0
    for tensor in onnx.load_from_string(model).graph.initializer:
        part = len(tensor.raw_data) >= SMALLEST and find(tensor)
        if not part:
            continue
        start = locate(model, tensor.raw_data, position)
        parts += [{"graph": start - position}, part]
        graph += model[position:start]
        position = start + len(tensor.raw_data)
    parts.append({"graph": len(model) - position})
    graph += model[position:]

    recipe = {
        "url": url,
        "bytes": len(weights),
        "sha256": digest,
        "half": half,
        "model_sha256": hashlib.sha256(model).hexdigest(),
        "parts": parts,
    }
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as output:
        output.writestr("recipe.json", json.dumps(recipe))
        output.writestr("graph.bin", graph)
    print(f"{len(parts) // 2} tensores, {len(graph)} bytes de grafo")


if __name__ == "__main__":
    main()
