# 0015 — Som da tela capturado pelo Rust

Data: 22/12/2026 · Situação: em teste (v0.2)

## Contexto

O WebView2 só separa o som dos programas no Windows 11. No 10, a tela vai muda (ADR 0012). É também
a primeira parte da saída do navegador: pequena e sem mexer na voz.

## Decisão

- O crate `jambo-media`, sem Tauri, captura pelo process loopback do Windows. Tela inteira: tudo
  menos o WebView2 do app, que toca a voz da galera. Janela: só o programa dela.
- O som vai pra página por um canal do Tauri, entra numa fila e vira a trilha `screenSound` que já
  existia. **Quem recebe não muda:** a v0.1.3 ouve.
- O seletor e a opção de áudio dele continuam os do WebView2 até a fase do vídeo.
- **O alvo é o WebView2, não o Jambo Talk.** O Windows só acompanha os filhos diretos do processo
  apontado, e a voz sai de um neto do app. Os avisos curtos do próprio app, que saem do Rust, vão
  junto com o som da tela.
- **Na dúvida, não manda.** Se o app não achar o próprio WebView2, ou se o Windows recusar a captura,
  vale o caminho do WebView2, com as conferências do ADR 0012.
- Sem a opção de áudio ligada no seletor, nada é capturado, nem onde ele não a oferece.
- Se a captura cair de vez, ou o áudio do navegador parar, a trilha termina e quem compartilha
  recebe um aviso.
- O `AudioContext` da fila não usa `sinkId: none`: com ele, o relógio do Chromium andava aos trancos
  e quem assistia ouvia falhas (até 33 em 10 s, contra 0 ou 1 no normal).
- O som é pedido com casas decimais. Pedindo em 16 bits, o Windows soma um chiado de 1 em 32 mil, e
  silêncio deixa de ser zero.

## O que foi medido

Num Windows 11, com o app de verdade tocando um tom baixo pelo caminho da voz (22/12/2026):

| Processo apontado | Tudo menos ele | Só ele |
| --- | --- | --- |
| Jambo Talk | **−38 dB: vazou** | nada |
| Navegador do WebView2 | nada | −38 dB |
| Serviço de som do WebView2 | nada | −38 dB |

Por isso a primeira versão, que apontava pro Jambo Talk, devolveria a voz a todos. Com o alvo
corrigido, o app capturou 4 s sem nada do tom, que de fora chegava a −34 dB. O teste está em
`testes/eco-da-tela`, na tag `v0.1.3` e seguintes até a troca (ADR 0018).

Num Windows 11, sem tocar nada: enquanto outro programa fazia som, a captura "tudo menos o teste"
trouxe esse som e a "só o teste" trouxe zeros. A captura desliga em cerca de 10 ms.

## O que falta

- A mesma prova no Windows 10.
- Um vigia que compare o que é capturado com a voz da galera. Ele pegaria também o caso do
  Voicemeeter e do SteelSeries Sonar, que nenhuma separação por programa pega.
- Dez minutos com o app na bandeja, e a troca de aparelho no meio.
