"""Converte o SCNet XL para ONNX, deixando STFT e iSTFT fora do grafo.

Uso: export_scnet.py <pasta do Music-Source-Separation-Training> <config.yaml> <pesos.ckpt> scnet-xl.onnx

Entrada: spec [1, 4, 2049, 476]      espectrograma (real e imaginario por canal)
Saida:   spec_out [1, 16, 2049, 476] na ordem bateria, baixo, outros, voz
"""

import sys
from collections import deque

import numpy as np
import onnx
import torch
import yaml
from onnx import helper, numpy_helper

FRAMES = 476


class Loader(yaml.SafeLoader):
    pass


Loader.add_constructor(
    "tag:yaml.org,2002:python/tuple", lambda loader, node: tuple(loader.construct_sequence(node))
)


class Separation(torch.nn.Module):
    """Mesma conta do `SeparationNet`, com os canais por ultimo.

    Evita transposicoes de quatro eixos e troca a FFT do tempo por multiplicacao de
    matrizes: as duas coisas sao lentas no ONNX Runtime.
    """

    def __init__(self, network):
        super().__init__()
        self.layers = network.dp_modules
        for layer in self.layers:
            for lstm in layer.lstm_layers:
                lstm.batch_first = False
        bins = FRAMES // 2 + 1
        basis = torch.fft.rfft(torch.eye(FRAMES, dtype=torch.float64), norm="ortho")
        unit = torch.eye(bins, dtype=torch.float64)
        zero = torch.zeros_like(unit)
        inverse = [
            torch.fft.irfft(torch.complex(*pair), n=FRAMES, norm="ortho")
            for pair in ((unit, zero), (zero, unit))
        ]
        for name, matrix in zip(("fr", "fi", "ir", "ii"), (basis.real, basis.imag, *inverse)):
            self.register_buffer(name, matrix.T.float().contiguous())

    @staticmethod
    def normalize(norm, x):
        x = x - x.mean()
        return x / (x.square().mean() + norm.eps).sqrt() * norm.weight + norm.bias

    def forward(self, x):
        x = x[0].permute(1, 2, 0)  # [F, T, C]
        for index, layer in enumerate(self.layers):
            # Eixo da frequencia: sequencia F, lote T.
            y, _ = layer.lstm_layers[0](self.normalize(layer.norm_layers[0], x))
            x = x + layer.linear_layers[0](y)
            # Eixo do tempo: sequencia T, lote F.
            x = x.transpose(0, 1)
            y, _ = layer.lstm_layers[1](self.normalize(layer.norm_layers[1], x))
            x = (x + layer.linear_layers[1](y)).transpose(0, 1)
            if index % 2 == 0:
                x = torch.cat([self.fr @ x, self.fi @ x], dim=2)
            else:
                real, imaginary = x.chunk(2, dim=2)
                x = self.ir @ real + self.ii @ imaginary
        return x.permute(2, 0, 1)[None]


class Core(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, x):
        skips, sizes = deque(), deque()
        for layer in self.model.encoder:
            x, skip, lengths, original = layer(x)
            skips.append(skip)
            sizes.append((lengths, original))
        x = self.model.separation_net(x)
        for fusion, up in self.model.decoder:
            x = up(fusion(x, skips.pop()), *sizes.pop())
        return x


def open_sizes(path):
    """Deixa os tamanhos do miolo da rede para a hora de rodar.

    Com tamanhos fixos, o ONNX Runtime guarda cada bloco grande a espera de outro igual
    e o pico de memoria vai de 3 para 5 GB. As contas nao mudam.
    """
    model = onnx.load(path)
    graph = model.graph
    core = next(i for i, node in enumerate(graph.node) if node.op_type == "ReduceMean")
    source = graph.node[core].input[0]
    bands, _, channels = next(
        [dim.dim_value for dim in info.type.tensor_type.shape.dim]
        for info in graph.value_info
        if info.name == source
    )
    for dim in graph.input[0].type.tensor_type.shape.dim[2:]:
        dim.Clear()
    graph.output[0].type.tensor_type.ClearField("shape")
    del graph.value_info[:]

    constants = {item.name: item for item in graph.initializer}
    producers = {name: node for node in graph.node for name in node.output}

    def constant(name, values):
        graph.initializer.append(numpy_helper.from_array(np.array(values, "i8"), name))

    for node in graph.node:
        node.input[:] = ["core_open" if name == source else name for name in node.input]
        previous = producers.get(node.input[0]) if node.op_type == "Reshape" else None
        if previous is None or previous.op_type != "Transpose":
            continue
        if getattr(producers.get(previous.input[0]), "op_type", None) == "LSTM":
            size = int(numpy_helper.to_array(constants[node.input[1]])[2])
            node.input[1] = f"open_{node.name}"
            constant(node.input[1], [0, 0, size])

    constant("core_axis_f", [2])
    constant("core_axis_t", [3])
    constant("core_less", [2049 - bands])
    constant("core_channels", [channels])
    for node in reversed(
        [
            helper.make_node("Shape", ["spec"], ["core_shape"]),
            helper.make_node("Gather", ["core_shape", "core_axis_f"], ["core_all"], axis=0),
            helper.make_node("Sub", ["core_all", "core_less"], ["core_f"]),
            helper.make_node("Gather", ["core_shape", "core_axis_t"], ["core_t"], axis=0),
            helper.make_node("Concat", ["core_f", "core_t", "core_channels"], ["core_dims"], axis=0),
            helper.make_node("Reshape", [source, "core_dims"], ["core_open"]),
        ]
    ):
        graph.node.insert(core, node)
    used = {name for node in graph.node for name in node.input}
    for item in [item for item in graph.initializer if item.name not in used]:
        graph.initializer.remove(item)
    onnx.save(model, path)


def main():
    code, config, weights, output = sys.argv[1:5]
    sys.path.insert(0, code)
    from models.scnet import SCNet

    settings = yaml.load(open(config), Loader)["model"]
    model = SCNet(**settings)
    state = torch.load(weights, map_location="cpu", weights_only=True)
    model.load_state_dict(state.get("state", state.get("state_dict", state)))
    model = model.float().eval()

    torch.manual_seed(0)
    spec = torch.randn(1, 4, 2049, FRAMES) * 0.1
    with torch.no_grad():
        expected = Core(model)(spec)
        model.separation_net = Separation(model.separation_net)
        rewritten = Core(model)(spec)
        print(f"reescrita: erro maximo {(expected - rewritten).abs().max().item():.2e}")
        torch.onnx.export(
            Core(model),
            (spec,),
            output,
            input_names=["spec"],
            output_names=["spec_out"],
            opset_version=18,
            dynamo=True,
            external_data=False,
        )

    open_sizes(output)

    import onnxruntime

    session = onnxruntime.InferenceSession(output, providers=["CPUExecutionProvider"])
    actual = torch.from_numpy(session.run(None, {"spec": spec.numpy()})[0])
    error = (expected - actual).abs().max().item()
    print(f"formato {tuple(actual.shape)}, erro maximo {error:.2e}, pico {expected.abs().max().item():.2e}")


if __name__ == "__main__":
    main()
