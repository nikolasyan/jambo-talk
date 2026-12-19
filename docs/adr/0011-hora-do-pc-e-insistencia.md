# ADR 0011 — Conferir a hora do PC e insistir nas conexões

**Estado:** aceita · v0.1.1

## Contexto

Na v0.1.0 um amigo não achava o grupo e o app não dizia por quê. Era o relógio
do Windows errado: os PCs se acham na DHT por um endereço que muda a cada
minuto, calculado com a hora do PC. Depois de acertar a hora, ele ainda demorou
a aparecer pra uma das pessoas.

Olhando o código, dois defeitos deixavam pessoas sem se ver:

- As mensagens de presença têm um número que nasce da hora do PC. Quem estava
  adiantado, acertou a hora e reabriu o app voltava com números menores, e quem
  já tinha visto essa pessoa ignorava tudo dela até a hora certa alcançar a
  errada.
- A oferta do WebRTC saía uma vez só. Se ela se perdesse, a dupla ficava em
  "conectando" pra sempre, porque o estado nunca virava `failed`.

- Quando os dois lados mandavam a oferta no mesmo instante, o que cede desfazia a
  própria oferta logo depois de criá-la. No Chromium isso trava a procura de
  caminhos (ICE) daquela conexão. Reproduzido com WebRTC puro, 6 de 6 vezes.

## Decisão

- O núcleo pergunta a hora certa a servidores públicos por SNTP
  (`time.cloudflare.com`, depois `time.google.com` e `pool.ntp.org`), ao abrir e
  a cada 10 minutos. Com mais de 1 minuto de diferença, avisa na tela. Com a
  hora errada ou desconhecida, confere de novo a cada 30 segundos.
- Se a hora do Windows muda com o app aberto, a busca recomeça sozinha. Também
  recomeça quando a internet volta, no "Tentar de novo" e ao digitar o mesmo
  código. Com alguém já conectado, nada disso derruba a conexão.
- A contagem de presença de quem ficou offline recomeça do zero, e o tempo de
  offline usa um contador que não depende da hora do PC.
- Um vigia confere as conexões do WebRTC. Sem conectar em 10 segundos, manda a
  oferta de novo, depois refaz o caminho (ICE) e, na terceira vez, os dois lados
  recomeçam do zero.
- O lado que cede espera 100 ms antes de trocar a própria oferta pela do outro, e
  as mensagens de cada pessoa são tratadas uma de cada vez, na ordem.
- Os problemas de conexão aparecem num aviso por cima dos canais, com o motivo
  e o que fazer. Só um por vez: o que explica os outros.

## Consequências

- O app passa a falar com um servidor de hora. A pergunta não leva nada do grupo
  nem da pessoa, mas o servidor vê o IP, como já acontece com o STUN.
- O app não corrige a hora sozinho: a busca usa a do Windows, e mudar isso
  exigiria mexer na biblioteca da DHT.
- O recomeço do zero só funciona se os dois lados tiverem a v0.1.1.
