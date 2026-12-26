# ADR 0004 — Câmera e tela na mesma malha, com limite de resolução

**Estado:** substituída pela 0018 na v0.2.0 · Sprints 3 e 4. A malha continua; o WebRTC, não.

## Contexto

A voz já vai em malha (ADR 0003). Câmera e tela pesam bem mais: com 6
pessoas, cada PC manda o próprio vídeo pra 5 outros.

## Decisão

- Câmera e tela entram nas mesmas conexões da voz, com `addTrack`. Desligar só
  muda a direção da linha combinada, e ligar de novo usa a mesma linha. A
  negociação perfeita refaz a oferta sozinha. Até a v0.1.1 cada vez criava uma
  linha nova: depois de umas 8 a oferta passava dos 64 KB do gossip e o vídeo
  parava de chegar.
- Câmera e tela chegam do outro lado como vídeo. Pra saber qual é qual, cada
  PC avisa antes, pela sinalização, o id de cada stream (`media`).
- Cada pessoa escolhe a qualidade da câmera e da tela (fluida, alta, média
  ou leve),
  pela setinha ao lado do botão ou em Ajustes, antes ou durante o envio.
  Cada qualidade tem resolução, quadros por segundo e um teto de banda por
  pessoa (`maxBitrate` no sender):

  | | Câmera | Tela |
  | --- | --- | --- |
  | Fluida | 720p, 60 quadros, 2,5 Mbps | 1080p, 60 quadros, 6 Mbps |
  | Alta | 720p, 30 quadros, 1,5 Mbps | 1080p, 30 quadros, 4 Mbps |
  | Média | 360p, 30 quadros, 600 kbps | 720p, 30 quadros, 2 Mbps |
  | Leve | 180p, 15 quadros, 200 kbps | 480p, 10 quadros, 600 kbps |

- Com mais de 3 câmeras ligadas no canal, quem está na fluida ou na alta cai
  pra média,
  sem renegociar (`applyConstraints`).
- Na fluida, a tela vai com a dica `motion`: se faltar banda, o WebRTC
  segura os 60 quadros e baixa a nitidez (bom pra jogo). Nas outras, vai com
  `detail`: segura a nitidez e baixa os quadros (bom pra texto). Na tela o limite é teto, então
  uma janela pequena não é esticada.
- A presença (`cam`, `screen`) é a fonte da verdade pra mostrar ou esconder
  um quadro, porque chega mais rápido que o fim da trilha do outro lado.

## Consequências

- Nada de servidor de mídia, mas o upload de quem tem câmera ligada cresce
  com o número de pessoas: com 5 amigos, a média manda até 3 Mbps e a leve,
  até 1 Mbps.
- Se a galera reclamar de travamento, o próximo passo é simulcast ou passar
  a mídia pelo iroh.
