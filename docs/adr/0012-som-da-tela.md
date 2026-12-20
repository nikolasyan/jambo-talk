# ADR 0012 — Som da tela compartilhada, sem eco

**Estado:** aceita · v0.1.2

## Contexto

A tela era compartilhada sem som nenhum. O som do PC inclui a voz da galera,
que sai pelo próprio Jambo Talk: mandar tudo junto faria cada um ouvir a
própria voz de volta.

## Decisão

- O som vem do seletor de tela do WebView2, e quem compartilha escolhe lá se
  manda. De uma janela, vai só o som daquele programa (`windowAudio`). Da tela
  inteira, vai o som do PC menos o do app (`restrictOwnAudio`).
- Se o WebView2 não confirmar que tirou o som do app da captura, a tela inteira
  vai sem som: é melhor do que eco pra todo mundo.
- O som vai no mesmo stream da tela, em Opus estéreo a 128 kbps. Quem está na
  v0.1.1 vê a tela normalmente e só não ouve esse som.
- O WebRTC só manda estéreo se quem recebe pedir `stereo=1`, e o navegador não
  tem opção pra isso. O app acrescenta o pedido na própria oferta ou resposta, só
  na seção do som da tela; se não der, segue em mono.
- Com "ver só ao clicar", o som da tela também só vem depois do clique.

## Medição

No WebView2 159, com a tela inteira compartilhada e três tons iguais, um por vez
(19/12/2026): o de outro programa chegou inteiro (-45 dB) e o do próprio app ficou
no silêncio digital (abaixo de -230 dB). Sem a proteção, o do app também chegava a
-45 dB, ou seja, haveria eco.

## Consequências

- Cada pessoa que assiste custa até 128 kbps a mais de envio, pouco perto da
  imagem.
- Compartilhar a janela do próprio Jambo Talk com som manda a voz da galera de
  volta.
