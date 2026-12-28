"""Converte os modelos de batidas (Beat This!) e de acordes (BTC) para ONNX.

Os arquivos gerados não vão para o repositório: `make_recipe.py` cria com eles as
receitas que o aplicativo usa para montar os modelos com os pesos dos autores.

    git clone https://github.com/CPJKU/beat_this
    git clone https://github.com/jayg996/BTC-ISMIR19 btc
    curl -O https://cloud.cp.jku.at/public.php/dav/files/7ik4RrBKTS273gp/small0.ckpt
    python export_analysis.py beat_this small0.ckpt btc modelos
"""

import argparse
import codecs
import pickle
import sys
from collections import OrderedDict
from pathlib import Path

import numpy as np
import onnxruntime
import torch
import yaml

CHORD_FRAMES = 108


class Beats(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, mel):
        output = self.model(mel)
        return output["beat"], output["downbeat"]


class Chords(torch.nn.Module):
    """Recebe o espectro já em logaritmo e devolve log-probabilidades por quadro."""

    def __init__(self, model, mean, std):
        super().__init__()
        self.model = model
        self.mean, self.std = float(mean), float(std)

    def forward(self, cqt):
        hidden, _ = self.model.self_attn_layers((cqt - self.mean) / self.std)
        return self.model.output_layer.output_projection(hidden).log_softmax(-1)


def load_beats(repository, checkpoint):
    sys.path.insert(0, str(repository))
    from beat_this.inference import load_model

    return Beats(load_model(str(checkpoint))).eval()


class Restricted(pickle.Unpickler):
    """Formato antigo do PyTorch, que o carregador seguro recusa. Só aceita números."""

    ALLOWED = {
        ("_codecs", "encode"): codecs.encode,
        ("collections", "OrderedDict"): OrderedDict,
        ("numpy", "dtype"): np.dtype,
        ("numpy.core.multiarray", "scalar"): np._core.multiarray.scalar,
        ("torch", "FloatStorage"): np.float32,
        ("torch", "LongStorage"): np.int64,
        ("torch._utils", "_rebuild_tensor_v2"): lambda *args: args[:4],
    }

    def find_class(self, module, name):
        if (module, name) not in self.ALLOWED:
            raise pickle.UnpicklingError(f"{module}.{name} não é permitido")
        return self.ALLOWED[module, name]

    def persistent_load(self, saved):
        _, dtype, key, _, _, view = saved
        assert view is None
        return key, dtype


def read_legacy(path):
    with open(path, "rb") as file:
        _magic, _protocol, _system, content, keys = (Restricted(file).load() for _ in range(5))
        types = {key: dtype for (key, dtype), *_ in content["model"].values()}
        storages = {}
        for key in keys:
            size = int.from_bytes(file.read(8), "little")
            storages[key] = np.frombuffer(file.read(size * types[key]().nbytes), types[key])
    content["model"] = {
        name: torch.tensor(np.lib.stride_tricks.as_strided(
            storages[key][offset:], shape, [step * storages[key].itemsize for step in strides]
        ).copy())
        for name, ((key, _), offset, shape, strides) in content["model"].items()
    }
    return content


def load_chords(repository):
    np.float = float  # Nome removido do NumPy, ainda usado pelo BTC.
    sys.path.insert(0, str(repository))
    from btc_model import BTC_model

    config = yaml.safe_load((repository / "run_config.yaml").read_text())["model"]
    config["num_chords"] = 170
    checkpoint = read_legacy(repository / "test/btc_model_large_voca.pt")
    model = BTC_model(config=config)
    model.load_state_dict(checkpoint["model"])
    return Chords(model, checkpoint["mean"], checkpoint["std"]).eval()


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
    parser.add_argument("btc", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    torch.manual_seed(0)
    export(
        load_beats(args.beat_this, args.checkpoint), torch.rand(1, 700, 128) * 5, args.output / "beats.onnx",
        "mel", ["beat", "downbeat"], {"mel": {1: "frames"}, "beat": {1: "frames"}, "downbeat": {1: "frames"}},
    )
    export(
        load_chords(args.btc), torch.rand(2, CHORD_FRAMES, 144) * 8 - 9, args.output / "chords.onnx",
        "cqt", ["chords"], {"cqt": {0: "batch"}, "chords": {0: "batch"}},
    )


if __name__ == "__main__":
    main()
