"""Converte o htdemucs ou o htdemucs_6s para ONNX, deixando STFT e iSTFT fora do grafo.

Uso: export_htdemucs.py <saida.onnx> [htdemucs_6s]

Entradas:  mix  [1, 2, 343980]      audio do segmento
           spec [1, 4, 2048, 336]   espectrograma (real e imaginario por canal)
Saidas:    spec_out [1, F, 4, 2048, 336], wave_out [1, F, 2, 343980], com F = 4 ou 6 faixas
"""

import argparse
import types
from pathlib import Path

import torch
from demucs.pretrained import get_model


class Core(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model
        self.captured = None
        self.spec = None
        model._spec = types.MethodType(lambda _, mix: self.spec, model)
        model._magnitude = types.MethodType(lambda _, z: z, model)
        model._mask = types.MethodType(lambda _, z, m: m, model)
        model._ispec = types.MethodType(self._capture, model)

    def _capture(self, _, z, length=None, scale=0):
        self.captured = z
        return torch.zeros(1)

    def forward(self, mix, spec):
        self.spec = spec
        wave = self.model(mix)
        return self.captured, wave


def load(name):
    bag = get_model(name)
    model = getattr(bag, "models", [bag])[0]
    return model.cpu().float().eval()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("output", type=Path)
    parser.add_argument("name", nargs="?", default="htdemucs")
    args = parser.parse_args()

    torch.backends.mha.set_fastpath_enabled(False)
    model = load(args.name)
    samples = int(model.segment * model.samplerate)
    print("fontes:", model.sources, "amostras:", samples)

    torch.manual_seed(0)
    mix = torch.randn(1, model.audio_channels, samples) * 0.1
    spec = model._magnitude(model._spec(mix))
    core = Core(model)

    args.output.parent.mkdir(parents=True, exist_ok=True)
    with torch.no_grad():
        torch.onnx.export(
            core,
            (mix, spec),
            str(args.output),
            input_names=["mix", "spec"],
            output_names=["spec_out", "wave_out"],
            opset_version=18,
            dynamo=True,
            external_data=False,
        )
        expected = core(mix, spec)

    import onnxruntime

    session = onnxruntime.InferenceSession(str(args.output), providers=["CPUExecutionProvider"])
    actual = session.run(None, {"mix": mix.numpy(), "spec": spec.numpy()})
    for name, want, got in zip(("spec_out", "wave_out"), expected, actual):
        error = (want - torch.from_numpy(got)).abs().max().item()
        print(f"{name}: formato {tuple(want.shape)}, erro maximo {error:.2e}, pico {want.abs().max().item():.2e}")


if __name__ == "__main__":
    main()
