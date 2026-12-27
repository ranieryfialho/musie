<img src="assets/icon.svg" width="64" height="64" alt="">

# musie

Created in [T3 Code](https://t3.codes).

Separador de faixas para músicos, em Rust. Tudo roda no seu computador, sem servidor e sem conta.

> Em desenvolvimento, por enquanto só para Linux x86_64.

- Separa a música em voz, bateria, baixo e outros, em qualidade rápida ou alta
- Importa arquivos ou links do YouTube e do Spotify
- Mixer com volume, lado, mudo e solo por faixa
- Velocidade de 0,5× a 1,5× e tom de −12 a +12 semitons, independentes; a bateria não muda de tom
- Repetição de um trecho
- Exporta uma faixa ou a mixagem em MP3 ou WAV

## Preparar

Requer Rust, Node.js, um compilador C e as bibliotecas do sistema. No Ubuntu:

```bash
sudo apt install build-essential pkg-config clang libasound2-dev libssl-dev \
  libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libayatana-appindicator3-dev
./tools/setup-dev.sh              # baixa o ONNX Runtime, uma única vez
cd apps/desktop && npm install
```

## Usar

```bash
npm run app                       # aplicativo em modo de desenvolvimento
npm run dev                       # só a tela, no navegador, com dados fictícios
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 npm run bundle   # gera AppImage e .deb em target/release/bundle
```

O pacote não inclui o modelo. Na primeira abertura, o aplicativo baixa os pesos oficiais do Demucs (84 MB),
monta o arquivo ONNX e confere o resultado. Isso exige internet só nessa vez.

Também dá para separar pelo terminal, na raiz do projeto:

```bash
cargo build --release
./target/release/musie separate musica.mp3
./target/release/musie separate musica.mp3 --quality alta
```

| Qualidade | Modelo | Download | Memória | 1 min de música em 8 threads de um Xeon de 2014 |
|---|---|---|---|---|
| Rápida | htdemucs | 84 MB | 2,6 GB | 33 s |
| Alta | SCNet XL | 214 MB | 3,0 GB | 3 min |

O modelo de alta qualidade só é baixado quando for usado. Uma música já separada pode ser refeita em alta
qualidade sem perder os ajustes. Cada minuto de música ocupa cerca de 42 MB na biblioteca.

## Links

Cole o link de uma música na biblioteca. Na primeira vez, o aplicativo baixa o
[yt-dlp](https://github.com/yt-dlp/yt-dlp) e o [Deno](https://deno.com) das páginas oficiais (cerca de 85 MB)
para `~/.local/share/musie/tools` e depois mantém o yt-dlp atualizado.

O áudio sempre vem do YouTube. Um link do Spotify só identifica a música: o musie mostra as gravações
encontradas e você escolhe a certa. Playlists e álbuns ainda não são aceitos.

Baixar vídeos contraria os termos de uso do YouTube. Use com músicas que você tem direito de copiar.

## Testes

```bash
cargo test
MUSIE_TEST_SONG=/caminho/musica.mp3 cargo test --release -p musie-app -- --ignored   # com o modelo real
cargo test -p musie-import -p musie-model -- --ignored   # links e modelo, usando a internet
```

## Trocar o modelo

As receitas em `crates/musie-model` têm o grafo ONNX e a posição de cada tensor, mas não os pesos. Para refazê-las,
instale `tools/export-models/requirements.txt` com Python 3.12, rode `export_htdemucs.py` ou `export_scnet.py` e
depois `make_recipe.py`.

## Organização

| Crate | Papel |
|---|---|
| `musie-domain` | Tipos e mensagens entre processos |
| `musie-audio` | Leitura, conversão de taxa e gravação |
| `musie-infer` | Modelo de separação no ONNX Runtime |
| `musie-worker` | Processo isolado que faz o trabalho pesado |
| `musie-engine` | Mixer, velocidade, tom e reprodução |
| `musie-store` | Biblioteca em SQLite |
| `musie-model` | Baixa os pesos oficiais e monta os modelos |
| `musie-net` | Downloads com verificação |
| `musie-import` | Links do YouTube e do Spotify, separado do resto |
| `musie-app` | Casos de uso: biblioteca, separação e exportação |
| `musie-cli` | Comando `musie` |
| `apps/desktop` | Aplicativo em Tauri e React |

## Licenças

O código é MIT. Os pesos do htdemucs não fazem parte deste repositório: o autor informa que a
[licença deles não é clara](https://github.com/adefossez/demucs#license), então confira antes de uso comercial.

Os pesos do SCNet XL são do projeto
[Music-Source-Separation-Training](https://github.com/ZFTurbo/Music-Source-Separation-Training) e foram treinados
só com o MUSDB18-HQ, um conjunto liberado apenas para uso não comercial.

A exportação em MP3 usa o LAME, sob LGPL.
