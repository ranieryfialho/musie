<img src="assets/icon.svg" width="64" height="64" alt="">

# musie

Separador de faixas para músicos, em Rust. Tudo roda no seu computador, sem servidor e sem conta.

> Em desenvolvimento. Para Windows 10 ou 11 e Linux, em computadores x86_64, e, em fase experimental, para macOS 14 ou
> mais novo com chip Apple.

![Player com faixas, letra e acordes](docs/player.png)

- Separa a música em voz, bateria, baixo e outros, em qualidade rápida ou alta
- Guitarra e teclado em faixas próprias, se você quiser
- Importa arquivos ou links do YouTube e do Spotify, inclusive playlists e álbuns
- Playlists com o nome que você escolher, que tocam em sequência
- A música continua tocando enquanto você usa as outras telas
- Usa a placa de vídeo quando ela for mais rápida, e o processador nos outros casos
- Mixer com volume, lado, mudo e solo por faixa
- Efeitos por faixa: equalizador, compressor, eco e reverberação
- Velocidade de 0,5× a 1,5× e tom de −12 a +12 semitons, independentes; a bateria não muda de tom
- Metrônomo que segue as batidas da música, com volume, lado e 0,5×, 1× ou 2×
- Acordes, tom e BPM reconhecidos no próprio computador, sempre no tom e na velocidade atuais
- Letra reconhecida na faixa de voz, que acompanha a música e pode ser corrigida
- Repetição de um trecho
- Exporta uma faixa ou a mixagem em MP3 ou WAV
- Tela que mostra o tamanho de tudo o que foi baixado e permite excluir e baixar de novo
- Aviso de versão nova, com atualização pelo próprio aplicativo

| Biblioteca | Playlist |
|---|---|
| ![Biblioteca](docs/biblioteca.png) | ![Playlist](docs/playlist.png) |

| Efeitos | Downloads |
|---|---|
| ![Efeitos por faixa](docs/efeitos.png) | ![Downloads](docs/downloads.png) |

As músicas das imagens são fictícias.

## Instalar

Baixe o arquivo do seu sistema em [Releases](https://github.com/ranieryfialho/musie/releases): `.exe` no Windows,
`.dmg` no macOS, `.AppImage` ou `.deb` no Linux. O `.exe` ainda não tem
assinatura digital, então o Windows mostra um aviso na primeira vez: escolha "Mais informações" e "Executar assim mesmo".

### macOS

A versão para macOS é experimental: foi testada só nas máquinas do GitHub, não em um Mac de verdade.

- Funciona só em Macs com chip Apple (M1 em diante) e macOS 14 ou mais novo. O ONNX Runtime, que executa os modelos, não
  tem mais versão para processadores Intel.
- O aplicativo não é registrado na Apple, o que exige uma conta paga. Por isso o macOS bloqueia a primeira abertura:
  tente abrir, vá em Ajustes do Sistema > Privacidade e Segurança e clique em "Abrir Mesmo Assim".

### Atualizações

Ao abrir, o musie consulta a página de versões no GitHub e avisa se houver uma mais nova. Nada é baixado sem você pedir, e
o pacote só é instalado se a assinatura conferir. Funciona no Windows, no macOS e no Linux instalado pelo `.deb`, que pede a
senha de administrador. O AppImage precisa ser baixado de novo à mão, assim como a passagem da 0.2.2 ou anterior para a 0.3.0.

### Publicar uma versão

Atualize `version` em `apps/desktop/src-tauri/tauri.conf.json`, descreva as novidades em `CHANGELOG.md` e envie a tag:
`git tag v0.3.0 && git push origin v0.3.0`. O GitHub compila, testa, assina e publica os pacotes. A chave que assina as
atualizações fica no segredo `TAURI_SIGNING_PRIVATE_KEY` do repositório.

## Preparar para desenvolver

Requer Rust, Node.js, um compilador C e as bibliotecas do sistema. No Ubuntu:

```bash
sudo apt install build-essential pkg-config clang libasound2-dev libssl-dev \
  libwebkit2gtk-4.1-dev librsvg2-dev libxdo-dev libayatana-appindicator3-dev
./tools/setup-dev.sh              # baixa o ONNX Runtime, uma única vez
cd apps/desktop && npm install
```

No Windows, use o Visual Studio Build Tools com C++ e rode os comandos no Git Bash. No macOS, instale as ferramentas de
linha de comando do Xcode.

## Usar

```bash
npm run app                       # aplicativo em modo de desenvolvimento
npm run dev                       # só a tela, no navegador, com dados fictícios
APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=1 npm run bundle   # gera AppImage e .deb em target/release/bundle
```

O pacote não inclui os modelos. Na primeira abertura, uma tela mostra o que falta e baixa tudo de uma vez (357 MB; os
modelos de alta qualidade são opcionais). Os pesos vêm do endereço dos próprios autores, e o aplicativo monta os arquivos ONNX e
confere o resultado. Se a internet cair, os modelos que já terminaram ficam guardados.

O botão "Downloads", na barra lateral, mostra quanto ocupam os modelos e os programas usados nos links, e permite excluir
ou baixar um de cada vez. O que for excluído volta a ser baixado quando fizer falta.

Também dá para separar pelo terminal, na raiz do projeto:

```bash
cargo build --release
./target/release/musie separate musica.mp3
./target/release/musie separate musica.mp3 --quality alta
./target/release/musie separate musica.mp3 --instrumentos   # com guitarra e teclado à parte
```

| Qualidade | Modelo | Download | Memória | 1 min de música em 8 threads de um Xeon de 2014 |
|---|---|---|---|---|
| Rápida | htdemucs | 84 MB | 2,6 GB | 33 s |
| Alta | SCNet XL | 214 MB | 3,0 GB | 3 min |

O modelo de alta qualidade pode ser baixado na primeira abertura ou quando for usado. Uma música já separada pode ser refeita em alta
qualidade sem perder os ajustes. Cada minuto de música ocupa cerca de 42 MB na biblioteca.

### Guitarra e teclado

A opção "6 faixas" divide a faixa "outros" em guitarra, teclado e o que sobrar, com o htdemucs de 6 faixas (55 MB).
Voz, bateria e baixo não mudam. Uma música já separada também pode ganhar essas faixas, pelo menu de faixas do player,
sem precisar do arquivo original.

Guitarra e violão ficam juntos em uma faixa; piano e teclado, em outra. É a parte menos precisa da separação: pode vazar
som de uma para a outra. O teclado é o ponto mais fraco: em algumas músicas ele continua quase todo em "outros". Com 6 faixas, cada minuto ocupa cerca de 63 MB.

## Placa de vídeo

Se houver uma placa NVIDIA, AMD, Intel ou um chip Apple, a primeira abertura também baixa o
[componente WebGPU do ONNX Runtime](https://pypi.org/project/onnxruntime-ep-webgpu/) (18 MB no Windows, 7 MB no Linux, 5 MB no macOS).
Ele usa o Direct3D 12, o Vulkan ou, no macOS, o Metal, com os mesmos modelos, sem instalar CUDA.

Em cada música, o musie faz o primeiro trecho nos dois e compara o resultado; no segundo, mede o tempo. A placa só fica
com o trabalho se acertar e for mais rápida. Se ela falhar no meio, o processador continua de onde parou. A tela
mostra onde a separação está sendo feita e, se a placa não servir, o motivo. Batidas,
acordes e letra usam sempre o processador.

Em uma RTX 5060 Ti de 8 GB com um processador de 16 threads, cada trecho leva 0,3 s em vez de 2,3 s na qualidade rápida
e 11 s em vez de 20 s na alta. Na alta o ganho é menor porque uma parte do modelo continua no processador: na placa ela
é mais lenta e esgota a memória. A placa precisa de uns 4 GB livres na rápida e 5 GB na alta.

## Batidas e acordes

Depois de separar, o musie reconhece batidas, compassos, acordes e tom. Músicas que já estavam na biblioteca
passam por isso na primeira vez que forem abertas. Os dois modelos, [Beat This!](https://github.com/CPJKU/beat_this)
e o de [Jiang e outros](https://github.com/music-x-lab/ISMIR2019-Large-Vocabulary-Chord-Recognition), têm licença MIT; as licenças estão em
`crates/musie-model/LICENSES`.

O reconhecimento erra às vezes: trechos sem ritmo marcado, inversões e acordes com muitas notas são os casos mais
difíceis. Os acordes não informam o baixo (`C/E` aparece como `C`), e acordes de passagem
muito curtos podem faltar.

## Letra

O botão "Letra" reconhece o que é cantado na faixa de voz e acompanha a música linha a linha. Dá para corrigir o texto,
escolher o idioma e refazer com o modelo maior. Tudo roda no computador, com o [Whisper](https://github.com/openai/whisper)
convertido pela [comunidade ONNX](https://huggingface.co/onnx-community).

| Qualidade | Modelo | Download | Memória | 1 min de música em um Core i5 de 2012 | Licença |
|---|---|---|---|---|---|
| Rápida | Whisper small | 252 MB | 1,4 GB | cerca de 1 min | Apache 2.0 |
| Alta | Whisper large-v3-turbo | 1,1 GB | 3 GB | cerca de 2 min e meio | MIT |

O resultado é melhor com uma voz solista em destaque. Corais e vozes sobrepostas têm mais erros.

## Links

Cole o link de uma música, playlist ou álbum na biblioteca. Na primeira vez, o aplicativo baixa o
[yt-dlp](https://github.com/yt-dlp/yt-dlp) e o [Deno](https://deno.com) das páginas oficiais (cerca de 85 MB)
para `~/.local/share/musie/tools` e depois mantém o yt-dlp atualizado.

O áudio sempre vem do YouTube. Um link do Spotify só identifica a música: o musie mostra as gravações
encontradas e você escolhe a certa.

Em uma playlist, você dá o nome, marca as músicas que quer e vê o espaço estimado antes de começar. As músicas são separadas
uma por vez; dá para pausar, fechar o aplicativo e continuar depois. Em listas do Spotify, a gravação do YouTube é escolhida
automaticamente, então vale conferir. O limite é de 200 músicas por lista do YouTube e 100 do Spotify.

Baixar vídeos contraria os termos de uso do YouTube. Use com músicas que você tem direito de copiar.

## Testes

```bash
cargo test
python3 tools/test-song.py musica.wav   # cria uma música curta para o teste abaixo
MUSIE_TEST_SONG=/caminho/musica.mp3 cargo test --release -p musie-app -- --ignored   # com o modelo real
cargo test -p musie-analysis -- --ignored   # batidas e acordes de uma música sintetizada
cargo test -p musie-import -p musie-model -- --ignored   # links e modelo, usando a internet
```

## Trocar o modelo

As receitas em `crates/musie-model` têm o grafo ONNX e a posição de cada tensor, mas não os pesos. Para refazê-las,
instale `tools/export-models/requirements.txt` com Python 3.12, rode `export_htdemucs.py` (com `htdemucs_6s` para o de 6 faixas) ou `export_scnet.py` e
depois `make_recipe.py`. Os modelos de batidas e acordes vêm de `export_analysis.py`.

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

O código é [MIT](LICENSE). Os pesos do htdemucs, de 4 e de 6 faixas, não fazem parte deste repositório: o autor informa que a
[licença deles não é clara](https://github.com/adefossez/demucs#license), então confira antes de uso comercial.

Os pesos do SCNet XL são do projeto
[Music-Source-Separation-Training](https://github.com/ZFTurbo/Music-Source-Separation-Training) e foram treinados
só com o MUSDB18-HQ, um conjunto liberado apenas para uso não comercial.

A exportação em MP3 usa o LAME, sob LGPL.
