# ADR 0012 — Som da tela compartilhada, sem eco

**Estado:** aceita · v0.1.2. Da v0.2 em diante, quem captura é o Rust, e isto aqui é a reserva
([ADR 0015](0015-som-da-tela-pelo-rust.md)).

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
- ~~Compartilhar a janela do próprio Jambo Talk com som manda a voz da galera de
  volta.~~ Resolvido na v0.1.3, abaixo.

## Complemento da v0.1.3

- **Janela que leva o som do app vai muda.** O som de uma janela inclui o dos programas
  abertos por ela. A do próprio Jambo Talk, e a do programa que o abriu, levariam a voz da
  galera. O Rust confere isso (`window_has_app_sound`).
- **A voz de volta era a janela no Windows 10** (22/12/2026). Os amigos contaram: tela inteira, muda;
  uma janela, cada um ouvia a própria voz dentro dela; ninguém usava caixa de som. Bate com o código do
  Chromium: no 10 ele não separa programas, então o som pedido de *uma janela* vira o do PC inteiro
  (`GetWindowCaptureAudioType`, em `desktop_media_picker_views.cc`), e `restrictOwnAudio` vira `false`
  sem avisar (`user_media_request.cc`). Na v0.1.2 só a tela inteira conferia esse valor. Agora a janela
  confere também. Falta confirmar num PC com Windows 10.
- **A janela é conferida a partir do mesmo processo que o Chromium:** o mais antigo com o mesmo programa.
- **O que nenhuma dessas proteções pega:** um programa que recebe o som do PC e toca de novo por
  conta própria (Voicemeeter, SteelSeries Sonar, Wave Link). Pro Windows, a voz passa a ser som dele,
  e vai junto na tela inteira. Hipótese, ainda sem caso confirmado. Compartilhar só a janela evita.
- **Tela sem som sempre avisa, com o motivo:** a opção não foi marcada, o WebView2 é antigo
  ou o Windows não confirmou a separação. Antes só o "sem som" no quadro contava.
- **A opção de áudio vem ligada no seletor.** O padrão do WebView2 é desligada, na tela inteira e
  na janela, e é a causa mais provável das telas mudas no Windows 11. O argumento
  `--system-audio-capture-default_checked` (com o `_`), no `additionalBrowserArgs` do
  `tauri.conf.json`, muda isso; conferido no app com o WebView2 159. O Chromium o descreve como
  coisa de teste: se sumir, a opção volta a vir desligada e o aviso continua lembrando. Os outros
  argumentos da linha são os que o wry usaria sozinho; ao atualizar o wry, conferir se mudaram.
- **No Windows 10 a tela vai sempre sem som,** a inteira ou uma janela: o que o WebView2 entrega lá traz a
  voz da galera. O app detecta e diz isso. Na v0.1.2 a janela ia com som, mas com esse defeito.
- **O elemento mudo segue a saída escolhida.** A voz passa pelo Web Audio, e o `<audio>` que
  puxa o stream original fica mudo. O cancelamento de eco do Chromium usa a saída *desse*
  elemento como referência, mesmo mudo. Ele ficava na saída padrão: com outra escolhida e
  caixa de som, o microfone devolvia a voz de todo mundo. Isso vale
  com certeza no Windows 10. No 11, o Chromium 159 usa como referência o som do sistema
  (`kSystemLoopbackAsAecReference`), e o eco da v0.1.2 pode ter tido outra causa. Falta
  confirmar com som, em dois PCs.
