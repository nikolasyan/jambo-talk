# ADR 0006 — Canais criados pela galera, sem servidor

**Estado:** aceita · ajustes do primeiro teste, revista na v0.1.2

## Contexto

No primeiro teste a galera pediu pra começar só com o Geral e criar os
próprios canais. Sem servidor, não existe uma lista oficial.

## Decisão

- Cada PC guarda a própria cópia do nome do grupo e dos canais
  (`group.json`) e espalha a cópia inteira pelo gossip a cada 30 segundos e
  quando alguém chega.
- Cada campo (nome do grupo, nome de cada canal, apagado ou não) guarda o
  carimbo da última mudança: horário e autor. Ao fundir duas cópias, vale a
  mudança mais recente ("última escrita vence"). Uma mudança feita aqui sempre
  leva um carimbo maior que o da que ela substitui, mesmo com o relógio atrasado.
- Canal apagado vira lápide, e entre apagado e vivo, apagado ganha sempre. Ficam
  só as 64 lápides mais recentes, e vivos e apagados juntos não passam de 96, que
  é o que a v0.1.1 aceita. Canal vivo nunca perde lugar pra lápide.
- Cada canal tem um id fixo. A presença leva o id, então renomear não tira
  ninguém do canal.
- O Geral sempre existe e não pode ser apagado.

## Consequências

- Duas pessoas renomeando o mesmo canal ao mesmo tempo: fica o nome de quem
  mudou por último. Pra um grupo de amigos, isso basta.
- O relógio de cada PC decide disputas entre mudanças simultâneas. Mudança mais de
  5 minutos no futuro é ignorada pelos outros. Quando a hora do PC é confirmada (pelo
  teste do relógio ou, sem ele, pela hora de um amigo), as mudanças dela passam a
  valer como feitas naquele momento.
- Se alguém fica offline enquanto mais de 64 canais são apagados e volta com um
  deles, ele reaparece, e basta apagar de novo. Foi tentado lembrar os apagados pra
  sempre com uma marca de data, mas um relógio errado podia sumir com canal vivo de
  todo mundo, o que é pior.
- Qualquer um do grupo pode mudar tudo. Não existe dono.
