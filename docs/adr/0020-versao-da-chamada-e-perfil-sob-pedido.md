# ADR 0020 — Quem está atrasado, e o perfil só pra quem não tem

**Estado:** aceita · sai na próxima versão.

## Contexto

Um exame da 0.2.2, pensando em grupos maiores e em versões futuras, achou três coisas:

- **O número da versão da chamada era anunciado e não era comparado.** No dia em que uma versão nova não
  conversasse com a antiga, quem ficou pra trás leria que os amigos é que precisavam atualizar. E o aviso
  sumia e voltava a cada anúncio. Esse conserto só ajuda se chegar aos PCs **antes** dessa versão.
- **A foto ia pra todos a cada 30 s**, e de novo a cada amigo que se conectava, mesmo sem mudar e mesmo com
  todos já tendo ela no disco. É de longe o que mais pesa num grupo parado, e usa a mesma internet da voz.
- **Nada segurava quem mandasse mensagens sem parar**, por defeito ou de propósito.

## Decisão

- **Quando a ligação é recusada por causa da versão, o número menor é o atrasado.** Se for o deste PC, o aviso
  é "Você precisa atualizar". Só a recusa conta: um número diferente que ainda conecta não avisa nada. Quando o
  nome do protocolo da chamada (`ALPN`) mudar, o número (`VERSION`) sobe junto.
- **Cada PC anuncia uma marca de 32 bits do nome e da foto**, na mensagem de marcas que já existe. Quem tem outra
  pede, um perfil por vez, e quem manda serve a todos que pediram num envio só.
- **O perfil vai sozinho em dois casos:** quando a pessoa muda ele, e quando há alguém online que não anuncia a
  marca (até a 0.2.2). Pra esses, continua a cada 30 s.
- O perfil vem inteiro, e não em pedaços: assim o mesmo envio serve aos apps antigos.
- **Cada pessoa pode mandar 200 mensagens ou 1 MB de uma vez, e 20 mensagens ou 64 KB por segundo daí em diante.**
  O que passa disso é ignorado até ela parar, e só pra ela. Fica no registro, sem aviso na tela: ninguém perde
  nada, porque tudo o que importa é anunciado de novo.
- As bibliotecas do grupo (`iroh-gossip` e `distributed-topic-tracker`) ficam presas numa versão exata, e os bytes de
  cada mensagem, do grupo e da chamada, ficam presos em testes.

## Consequências

- Conversa com a 0.2.0, a 0.2.1 e a 0.2.2. O ganho de tráfego só vem quando todos os que estão online atualizam.
- Quem ainda não conhece um amigo vê o nome e a foto dele 1 a 2 s depois de ele aparecer, e não junto. Quem já
  conhece vê na hora, porque eles estão no disco.
- O limite poupa a tela e o disco, e não a internet: o gossip repassa a mensagem antes de o app ver.

## Medição

Seis PCs simulados no mesmo computador, parados, cada um com uma foto de 8 KB, por 60 s. Uma rodada de
cada versão:

| | Média por PC | Pior segundo |
| --- | --- | --- |
| 0.2.2 | 31 kbps | 1.163 kbps |
| Com esta mudança | 14 kbps | 86 kbps |

O núcleo publicado na 0.2.2 e o novo também conversaram no mesmo grupo: chegar, trocar de foto, sair e voltar na
versão antiga. Nome e foto ficaram certos nos dois lados. Falta medir com internet de verdade.
