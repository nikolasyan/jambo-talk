# ADR 0019 — Som baixo da tela sobe sozinho, e tela inteira sem borda no Windows 10

**Estado:** aceita · v0.2.1.

## Contexto

Na primeira chamada com a v0.2.0 (25/12/2026), um amigo no Windows 10 (19045) compartilhou a tela e:

- **ninguém ouvia o som dela**, nem com o volume da tela em 400%. O diagnóstico de quem assistia mostrou que
  o som chegava, sem perda, mas entre -61 e -73 dB na maior parte. O normal, em outras telas, fica entre -37 e
  -48 dB. 400% sobe só 12 dB.
- **uma borda amarela ficava em volta da tela inteira.** Na v0.1.3 ela só aparecia ao compartilhar uma janela.

O Windows entrega o som de cada programa com o volume que a pessoa pôs nele (no próprio programa ou no Mixer
de Volume), mas antes do volume geral. Quem deixa o programa baixo e o fone alto ouve bem, e a galera não.
É a causa mais provável, ainda não conferida no PC dele.

A borda é do Windows.Graphics.Capture, o caminho que a v0.2 usava pra tudo. O Windows 10 não deixa tirar. A
v0.1.3 usava o navegador, que copiava a tela inteira por outro caminho.

## Decisão

- **Quem compartilha sobe o som que sai baixo** (`boost.rs`), até a parte alta ficar em torno de -30 dB, com no
  máximo 36 dB de ganho. Som num volume bom sai igual. O ganho sobe devagar e cai na hora: um susto depois de
  uma cena quieta não sai mais alto do que ele mesmo. Chiado abaixo de -75 dB não sobe.
- É no envio, e não em quem ouve: assim vale também pra quem ainda está na v0.2.0.
- O som da tela anda com casas decimais até a compressão. Em 16 bits, subir 36 dB subiria o chiado junto.
- **Abaixo de -60 dB por 20 s, quem compartilha recebe um aviso** com o que fazer (ADR 0016). Silêncio de
  verdade não avisa.
- **No Windows 10, a tela inteira é copiada direto da área de trabalho** (Desktop Duplication, `desktop.rs`),
  sem borda. O cursor não vem na imagem, e o app desenha por cima.
- Se não der (monitor em outra placa ou virado de lado), volta pro caminho com borda e anota no registro.
- Uma janela no Windows 10 continua com a borda: o outro caminho só conhece monitores.
- No Windows 11 nada muda: lá a borda já saía.

## Medição

Num notebook com Windows 11 e placa Intel, `cargo run -p jambo-video --example tela_sem_borda`: a imagem copiada
saiu igual à do caminho normal, ponto por ponto, e com o cursor mudaram só os pontos dele. A primeira imagem
leva de 9 a 26 ms, como antes. O primeiro quadro que o Windows entrega vem preto e é pulado.

Falta conferir num PC com Windows 10: o som, a borda e os 60 quadros por segundo num jogo.
