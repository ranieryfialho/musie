<img src="assets/icon.svg" width="64" height="64" alt="">

# musie

Created in [T3 Code](https://t3.codes).

Separador de faixas para músicos, em Rust. Tudo roda no seu computador, sem servidor e sem conta.

> Em desenvolvimento. Por enquanto só existe a separação pelo terminal, no Linux x86_64.

## Usar

Requer Rust, um compilador C e [uv](https://docs.astral.sh/uv/) (só para preparar o modelo).

```bash
./tools/setup-dev.sh        # baixa o ONNX Runtime e converte o modelo, uma única vez
cargo build --release
./target/release/musie separate musica.mp3
```

As faixas `voz`, `bateria`, `baixo` e `outros` saem em WAV na pasta `musica-faixas`.
Aceita MP3, WAV, FLAC, M4A e OGG. Ctrl+C cancela sem deixar arquivos pela metade.
A separação usa cerca de 2,6 GB de memória.

## Organização

| Crate | Papel |
|---|---|
| `musie-domain` | Tipos e mensagens entre processos |
| `musie-audio` | Leitura, conversão de taxa e gravação |
| `musie-infer` | Modelo de separação no ONNX Runtime |
| `musie-worker` | Processo isolado que faz o trabalho pesado |
| `musie-app` | Casos de uso, compartilhados com a futura interface |
| `musie-cli` | Comando `musie` |

## Licenças

O código é MIT. Os pesos do htdemucs não fazem parte deste repositório: o autor informa que a
[licença deles não é clara](https://github.com/adefossez/demucs#license), então confira antes de uso comercial.
