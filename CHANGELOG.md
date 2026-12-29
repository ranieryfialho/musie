# Novidades

O GitHub usa a seção de cada versão como texto da página de download.

## 0.3.3

- Os acordes correm bem mais suaves, na velocidade do monitor. Na 0.3.2 eles tinham ficado um pouco travados

## 0.3.2

- Tocar uma música pesa bem menos: a tela só redesenha o que se mexe
- Com a música pausada, o musie quase não usa o processador
- A separação cede a vez aos outros programas do computador

## 0.3.1

- **macOS:** a separação ficava dezenas de vezes mais lenta que o normal, e uma música podia passar de uma hora. Agora
  ela usa a placa de vídeo do chip Apple ou, se não der, o processador de verdade
- Acordes mais certos e no tempo da música, com um modelo novo. Em 13 músicas reais, com acordes anotados por pessoas,
  as trocas de acorde mostradas no lugar certo passaram de 72% para 87%
- Músicas afinadas um pouco acima ou abaixo do padrão também são reconhecidas
- Na primeira abertura, o aplicativo baixa o modelo novo (29 MB). As músicas são reconhecidas de novo ao abrir
- A opção "6 faixas" avisa que guitarra e teclado saem menos limpos que as outras faixas
- Mensagem mais clara quando a placa de vídeo não serve para a separação

## 0.3.0

**Novo**

- 6 faixas: guitarra e teclado podem ter faixas próprias. Marque a opção no menu de qualidade ou, em uma música já
  separada, use "Separar guitarra e teclado" no menu de faixas do player
- Playlists e álbuns do YouTube e do Spotify, com o nome que você escolher. Dá para pausar, fechar o aplicativo e
  continuar depois
- A música continua tocando quando você sai do player, com uma barra de controle em todas as telas. Playlists tocam em
  sequência
- Versão para macOS, ainda experimental
- O aplicativo avisa quando há versão nova e se atualiza no Windows, no macOS e no Linux instalado pelo `.deb`
- Botão "Efeitos" visível no player
- Botões para ir ao começo e ao fim da música, também nas teclas Home e End

**Acordes e metrônomo**

- As batidas são contadas do mesmo jeito na música toda. Antes, algumas músicas alternavam entre o andamento certo e o
  dobro ou a metade dele, e os acordes saíam do lugar
- O acorde pode mudar também no meio da batida, e a introdução e o final passam a ter acordes
- A faixa de acordes desconta o atraso da saída de som, para o acorde mudar junto com o que se ouve
- Músicas já separadas são reconhecidas de novo na primeira vez que você abrir

**Bom saber**

- Guitarra e violão ficam juntos em uma faixa; piano e teclado, em outra. Pode vazar som entre elas, e em
  algumas músicas o teclado continua quase todo em "outros"
- Quem usa a 0.2.2 ou anterior precisa instalar esta versão à mão. As próximas chegam pelo aviso
- O AppImage não se atualiza sozinho: baixe o arquivo novo nesta página

## 0.2.2

- A tela de modelos passa a se chamar Downloads e inclui os programas usados nos links do YouTube e do Spotify
- Os modelos de letra têm nomes mais claros

## 0.2.1

- A alta qualidade usa a placa de vídeo. Antes, placas de 8 GB ficavam sem memória e o trabalho voltava ao processador
  sem aviso
- A tela mostra onde a separação está sendo feita e, se a placa não servir, o motivo

## 0.2.0

- Tela que mostra o tamanho dos modelos baixados e permite excluir e baixar de novo
- Ícone próprio

## 0.1.0

Primeira versão, para Windows e Linux.

- Separação em voz, bateria, baixo e outros, em qualidade rápida ou alta
- Importação de arquivos e de links do YouTube e do Spotify
- Mixer com volume, lado, mudo e solo, e efeitos por faixa: equalizador, compressor, eco e reverberação
- Velocidade e tom independentes, repetição de um trecho e metrônomo que segue a música
- Acordes, tom, BPM e letra reconhecidos no computador
- Exportação em MP3 ou WAV
- Uso da placa de vídeo na qualidade rápida, quando for mais rápida que o processador
