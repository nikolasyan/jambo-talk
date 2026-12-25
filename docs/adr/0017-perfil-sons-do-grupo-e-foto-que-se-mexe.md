# 0017 — Banner, foto que se mexe e sons do grupo vão em pedaços

Data: 25/12/2026 · Situação: aceita (v0.2)

## Contexto

Os amigos pediram um perfil com banner, foto em GIF e sons de entrada e saída do grupo. Tudo isso é
bem maior do que o app manda hoje, e passa pela mesma internet que a voz. Um banner de uma vez, pra
cinco amigos, ocuparia mais de um segundo de uma internet de 1 Mbps, e a voz falharia nessa hora.

## Decisão

- **Em pedaços** (`jambo-core/src/parts.rs`): 3 KB a cada meio segundo, no máximo. Só vai pra quem
  pede, e um envio serve a todos que precisam. Quem perdeu um pedaço pede só ele, a qualquer amigo que
  tenha o conteúdo. Cada PC guarda no disco, e pede de novo só quando alguém troca.
- **Quem tem o quê** vai como uma marca de 32 bits, no anúncio que já existia. Um app que não
  conhece as marcas ignora: vê a foto parada, sem banner, e ouve os sons do app.
- **Limites**: banner 32 KB, foto que se mexe 96 KB (3 s, 36 quadros de 128 × 128), cada som 32 KB (3 s).
  O que passa disso, ou não abre, é recusado por quem recebe.
- **Os sons são do grupo, e não de cada pessoa.** Um de entrada e um de saída, iguais pra todos.
  Qualquer um troca, e vale a última troca, como nos canais. Quem não quer ouvir desliga em Ajustes ›
  Áudio e volta aos do app, só pra si.
- O arquivo escolhido é aberto pelo Windows (Media Foundation), cortado, posto na altura dos avisos do
  app e compactado em Opus antes de sair do PC.
- Com um som do grupo na entrada, o microfone espera no máximo 1 s, e não o som inteiro.
- **A foto só se mexe enquanto a pessoa fala.** Com o "reduzir movimento" do Windows ela fica
  parada. Os quadros só ficam abertos pra quem está na sua chamada ou no perfil aberto.

## O que foi medido

Seis PCs simulados, um deles mandando banner, animação e os dois sons no tamanho máximo ao mesmo tempo
(167 KB): chegou aos cinco em 30 s. Quem mandava gastou 98 kbps em média e 193 no pior segundo; os que
ajudam a repassar, até 120 e 288. Uma voz pra cinco amigos gasta uns 320. Pra repetir:
`cargo test -p jambo-core -- --ignored --nocapture quanto_pesa`.

## Consequências

- Um conteúdo grande demora alguns segundos pra aparecer pros amigos.
- Os quadros abertos de uma foto que se mexe ocupam até 2,3 MB por pessoa na chamada.
- Falta medir numa chamada de verdade, com internet de verdade.
