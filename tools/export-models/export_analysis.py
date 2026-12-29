"""Converte os modelos de batidas (Beat This!) e de acordes (Jiang et al., ISMIR 2019) para ONNX.

Os arquivos gerados não vão para o repositório: `make_recipe.py` cria com eles as
receitas que o aplicativo usa para montar os modelos com os pesos dos autores.

    git clone https://github.com/CPJKU/beat_this
    git clone https://github.com/music-x-lab/ISMIR2019-Large-Vocabulary-Chord-Recognition acordes
    curl -O https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/small0.ckpt
    python export_analysis.py beat_this small0.ckpt acordes modelos
"""

import argparse
import pickle
import sys
from collections import OrderedDict
from pathlib import Path
from unittest.mock import MagicMock

import numpy as np
import onnxruntime
import torch

# Tríade, sétima, sexta e notas de cada tipo de acorde, na ordem de `Quality::ALL`.
MAJ, MIN, SUS4, SUS2, DIM, AUG = range(6)
QUALITIES = [
    (MIN, 0, 0, (0, 3, 7)), (MAJ, 0, 0, (0, 4, 7)), (DIM, 0, 0, (0, 3, 6)), (AUG, 0, 0, (0, 4, 8)),
    (MIN, 0, 1, (0, 3, 7)), (MAJ, 0, 1, (0, 4, 7)), (MIN, 2, 0, (0, 3, 7)), (MIN, 1, 0, (0, 3, 7)),
    (MAJ, 1, 0, (0, 4, 7)), (MAJ, 2, 0, (0, 4, 7)), (DIM, 3, 0, (0, 3, 6)), (DIM, 2, 0, (0, 3, 6)),
    (SUS2, 0, 0, (0, 2, 7)), (SUS4, 0, 0, (0, 5, 7)),
]


class Beats(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, mel):
        output = self.model(mel)
        return output["beat"], output["downbeat"]


class Chords(torch.nn.Module):
    """Média das cinco redes publicadas. Junta as respostas delas (tríade, baixo, sétima e
    sexta) em uma pontuação para cada acorde, seguida de "outro" e "sem acorde"."""

    def __init__(self, networks, sizes):
        super().__init__()
        self.networks = torch.nn.ModuleList(networks)
        self.sizes = sizes
        roots = range(12)
        self.triads = torch.tensor([1 + triad * 12 + root for root in roots for triad, *_ in QUALITIES])
        self.sevenths = torch.tensor([seventh for _ in roots for _, seventh, *_ in QUALITIES])
        self.sixths = torch.tensor([sixth for _ in roots for *_, sixth, _ in QUALITIES])
        # O baixo pode estar em qualquer nota da tríade.
        self.basses = torch.tensor([[1 + (root + note) % 12 for note in notes]
                                    for root in roots for *_, notes in QUALITIES])

    def forward(self, cqt):
        outputs = []
        for network in self.networks:
            hidden, _ = network.lstm1(network.audio_feature_block(cqt))
            groups = torch.split(network.final_fc1(hidden)[0], self.sizes, 1)
            outputs.append(torch.cat([group.softmax(1) for group in groups], 1))
        mean = torch.stack(outputs).mean(0).clamp(min=1e-6)
        triad, bass, seventh, _, _, sixth = torch.split(mean, self.sizes, 1)
        basses = bass[:, self.basses.flatten()].reshape(-1, *self.basses.shape).sum(2)
        chords = (triad[:, self.triads].log() + basses.log()
                  + seventh[:, self.sevenths].log() + sixth[:, self.sixths].log())
        none = triad[:, :1].log() + bass[:, :1].log()
        return torch.cat([chords, torch.full_like(none, -99.0), none], 1)


def load_beats(repository, checkpoint):
    sys.path.insert(0, str(repository))
    from beat_this.inference import load_model

    return Beats(load_model(str(checkpoint))).eval()


class Restricted(pickle.Unpickler):
    """Formato antigo do PyTorch, que o carregador seguro recusa. Só aceita números."""

    ALLOWED = {
        ("collections", "OrderedDict"): OrderedDict,
        ("torch", "FloatStorage"): np.float32,
        ("torch", "LongStorage"): np.int64,
        ("torch._utils", "_rebuild_tensor_v2"): lambda *args: args[:4],
    }

    def find_class(self, module, name):
        if (module, name) not in self.ALLOWED:
            raise pickle.UnpicklingError(f"{module}.{name} não é permitido")
        return self.ALLOWED[module, name]

    def __init__(self, file, types):
        super().__init__(file)
        self.types = types

    def persistent_load(self, saved):
        _, dtype, key, _, _, view = saved
        assert view is None
        self.types[key] = dtype
        return key


def read_legacy(path):
    with open(path, "rb") as file:
        types, storages = {}, {}
        _magic, _protocol, _system, content, keys = (Restricted(file, types).load() for _ in range(5))
        for key in keys:
            size = int.from_bytes(file.read(8), "little")
            storages[key] = np.frombuffer(file.read(size * types[key]().nbytes), types[key])
    return {
        name: torch.tensor(np.lib.stride_tricks.as_strided(
            storages[key][offset:], shape, [step * storages[key].itemsize for step in strides]
        ).copy())
        for name, (key, offset, shape, strides) in content["net"].items()
    }


def load_chords(repository):
    sys.path.insert(0, str(repository))
    # Só a rede interessa: o que serve para treinar fica de fora.
    unused = ("mir", "mir.nn", "mir.nn.train", "mir.nn.data_storage", "mir.nn.data_decorator",
              "mir.nn.data_provider", "train_eval_test_split")
    sys.modules.update({name: MagicMock() for name in unused})
    sys.modules["mir.nn.train"].NetworkBehavior = torch.nn.Module
    sys.modules["mir.nn.data_decorator"].AbstractPitchShifter = object
    from chordnet_ismir_naive import ChordNet, chord_limit

    networks = []
    for path in sorted((repository / "cache_data").glob("*.best.sdict")):
        network = ChordNet(None)
        network.load_state_dict(read_legacy(path))
        networks.append(network)
    sizes = [chord_limit.bass_slice_begin, 13, *(size + 1 for size in (
        chord_limit.seventh_limit, chord_limit.ninth_limit,
        chord_limit.eleventh_limit, chord_limit.thirteenth_limit))]
    return Chords(networks, sizes).eval()


def export(model, example, path, inputs, outputs, axes):
    with torch.no_grad():
        torch.onnx.export(
            model, (example,), str(path), input_names=[inputs], output_names=outputs,
            dynamic_axes=axes, opset_version=17, dynamo=False,
            # Sem fundir camadas, para os pesos continuarem iguais aos publicados.
            training=torch.onnx.TrainingMode.PRESERVE,
        )
        session = onnxruntime.InferenceSession(str(path))
        expected = model(example)
        expected = expected if isinstance(expected, tuple) else (expected,)
        for name, value, reference in zip(outputs, session.run(None, {inputs: example.numpy()}), expected):
            print(f"{path.name} {name}: diferença máxima {np.abs(value - reference.numpy()).max():.4f}")
    print(f"{path.name}: {path.stat().st_size / 1e6:.1f} MB")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("beat_this", type=Path)
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("chords", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(0)
    export(
        load_beats(args.beat_this, args.checkpoint), torch.rand(1, 700, 128) * 5, args.output / "beats.onnx",
        "mel", ["beat", "downbeat"], {"mel": {1: "frames"}, "beat": {1: "frames"}, "downbeat": {1: "frames"}},
    )
    export(
        load_chords(args.chords), torch.rand(1, 60, 252), args.output / "chords-cnn.onnx",
        "cqt", ["chords"], {"cqt": {1: "frames"}, "chords": {0: "frames"}},
    )


if __name__ == "__main__":
    main()
