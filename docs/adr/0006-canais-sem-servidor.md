# ADR 0006 — Canais criados pela galera, sem servidor

**Estado:** aceita · ajustes do primeiro teste

## Contexto

No primeiro teste a galera pediu pra começar só com o Geral e criar os
próprios canais. Sem servidor, não existe uma lista oficial.

## Decisão

- Cada PC guarda a própria cópia do nome do grupo e dos canais
  (`group.json`) e espalha a cópia inteira pelo gossip a cada 30 segundos e
  quando alguém chega.
- Cada campo (nome do grupo, nome de cada canal, apagado ou não) guarda o
  carimbo da última mudança: horário e autor. Ao fundir duas cópias, vale a
  mudança mais recente ("última escrita vence").
- Canal apagado vira lápide e nunca sai da lista, pra quem volta com uma
  cópia velha não ressuscitar o canal.
- Cada canal tem um id fixo. A presença leva o id, então renomear não tira
  ninguém do canal.
- O Geral sempre existe e não pode ser apagado.

## Consequências

- Duas pessoas renomeando o mesmo canal ao mesmo tempo: fica o nome de quem
  mudou por último. Pra um grupo de amigos, isso basta.
- O relógio de cada PC decide quem é "mais recente". Um PC com o relógio
  muito errado pode ganhar ou perder disputas; não quebra nada.
- Qualquer um do grupo pode mudar tudo. Não existe dono.
