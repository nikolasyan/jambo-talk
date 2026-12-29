# ADR 0027 — Combinar quem bate primeiro no roteador

**Estado:** aceita · v0.2.6. **Não resolveu o caso que a motivou:** ver o fim. Completada pelo ADR 0029.

## Contexto

Em 26 e 27/12/2026, dois amigos ficaram presos no servidor de reserva (uns 235 ms, tela em 480p e parada boa parte
do tempo), e outras vezes foram direto em segundos (uns 11 ms). Nos registros dos dois, o que muda é quem abriu o
app por último: se foi um, vão direto; se foi o outro, nunca, nem com 18 procuras.

A explicação que cabe em todos os casos é a do relato n0-computer/iroh#4783. Alguns roteadores, quando chega
alguém que a casa ainda não chamou, passam a mandar as respostas por outra porta, e o roteador do outro lado não as
reconhece. Isso dura até 35 s depois da última batida, e cada batida nova renova. Quem abria o app ligava antes de
saber o próprio endereço público: o outro não tinha onde bater, e quem chegava batia primeiro. Depois, só um dos
lados procurava, sempre o mesmo, e renovava o problema.

Isso foi reproduzido no simulador, com um roteador que age assim. No roteador deles, não foi medido.

## Decisão

- **Ao abrir, o app espera saber o endereço público deste PC**, por até 3 s, antes de procurar o grupo.
- **As procuras passam a ser combinadas.** Depois de duas rápidas, quem vai procurar fica 42 s sem bater, manda os
  seus endereços pela conversa que já existe (`Control::Knock`) e pede pra o outro bater primeiro. Só então procura.
- **Os dois lados se revezam**, porque não dá pra saber qual roteador é o estranho.
- **Não desiste mais.** A espera dobra até 10 minutos e fica nisso. Antes parava na sexta.
- Bater primeiro é ligar, no endereço do outro, pra alguém que não existe: pra quem já está no servidor de reserva,
  o iroh só manda por ele.

## Consequências

- A mensagem é nova e vai no fim do `Control`: quem é mais antigo pula e segue como antes. O pedido só funciona com
  os dois atualizados; esperar o endereço ao abrir já vale pra quem atualizou.
- Os endereços só vão pra quem está no canal, que já os recebia do iroh. O app só bate em endereço público, em até 8
  por pedido, e no máximo uma vez a cada 10 s por pessoa.
- Com muita gente no canal o iroh bate mais vezes, e a calma de 42 s pode não chegar. Aí a procura vai assim mesmo,
  105 s depois.
- Abrir o app sem internet demora até 3 s a mais pra começar a procurar o grupo.

## Medição

Dois PCs simulados, um com um roteador que estranha por 35 s:

| Situação | Antes | Agora |
|---|---|---|
| Quem chega sabe o próprio endereço, servidor a 235 ms | não medido | 18 de 18 em menos de 2 s |
| Preso, o roteador é de quem atende | 0 de 4 em 7 min | 4 de 4, em 2 min 44 s |
| Preso, o roteador é de quem liga | 3 de 4, entre 3 e 6 min | 4 de 4, em 1 min 46 s |

## O que aconteceu na prática

Em 27/12/2026, às 17h, os dois amigos já na 0.2.6 continuaram no servidor de reserva. Em 20 minutos, um dos lados
procurou 5 vezes (3 combinadas) e bateu 3 vezes a pedido, sem achar o caminho.

A explicação do contexto também caiu: às 17h o outro abriu o app por último, já esperando o próprio endereço, e foi
pro servidor de reserva. O roteador que estranha existe no simulador e no relato do iroh, mas nada prova que seja o
deles. A combinação fica, porque resolve esse roteador e não atrapalha. A causa verdadeira depende do ADR 0028.

## Corrigido em 28/12/2026

Numa bancada com roteadores de verdade, a causa apareceu **ao contrário** do que está no contexto: quem bate primeiro é
quem **atende**, e o roteador que estranha é o de quem acabou de abrir o app. As procuras combinadas também não
funcionam lá: a calma só vale pra este PC, e o iroh do outro lado bate a cada minuto e renova o problema. O simulador
não imitava isso. O que resolveu na bancada foi o ADR 0029.
