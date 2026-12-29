# ADR 0029 — Uma porta nova pra quem fica preso no servidor de reserva

**Estado:** aceita · ainda sem versão.

## Contexto

Dois amigos ficam no servidor de reserva (uns 235 ms, tela em 480p e parada boa parte do tempo) quase sempre que um
deles abre o app por último. A 0.2.6 não resolveu (ADR 0027).

Uma bancada com roteadores de verdade do Linux, dois PCs e um servidor de reserva a 235 ms repetiu o padrão, com a
0.2.5, a 0.2.6 e a 0.2.7. Bastou o roteador de um lado aceitar o que chega de fora sem ter sido chamado:

1. No iroh, **quem atende bate primeiro**, uns 100 ms antes de quem liga.
2. A batida chega no roteador de quem acabou de abrir o app antes de ele ter saído. O roteador aceita e guarda.
3. Quando esse PC sai pela mesma porta, o roteador acha que ela está ocupada e **troca por outra**. O outro lado
   nunca reconhece.

Esperar o roteador esquecer não funciona: o iroh do outro lado bate de novo a cada minuto e renova.

## Decisão

- **Quem está preso abre uma porta nova, só pra aquela pessoa**: outro endpoint do iroh, com chave temporária. Ele conta
  a chave pela conversa que já existe (`Control::Side`), e **a outra pessoa liga nele**. Quem abriu atende, então bate
  primeiro, e o roteador dele não tem nada guardado sobre aquela porta.
- **Os dois lados se revezam.** Só funciona quando abre quem tem o roteador que estranha, e não dá pra saber qual é. A
  primeira tentativa de quem decide sai em 5 s, e a do outro, em 12,5 s. A espera dobra até 10 minutos.
- **A conversa só muda se o caminho for direto.** Até lá segue pelo servidor de reserva, sem interrupção.
- **Uma em cada três procuras** continua sendo a combinada do ADR 0027, que registra se algo de um chega no outro.

## Segurança

- A porta nova só fica com quem tem a chave da pessoa com quem se conversa: o iroh confere, e os outros são recusados.
- Quem liga usa o servidor de reserva por onde a conversa já passa. Ninguém consegue mandar este PC ligar num endereço
  qualquer, e só liga numa porta nova da mesma pessoa a cada 4 s.
- A porta não é anunciada em lugar nenhum, só atende este protocolo e fecha quando a conversa muda, acaba ou em até
  10 s sem ninguém.

## Consequências

- Precisa dos dois com a versão nova. Com uma antiga, tudo segue como na 0.2.7 (`ABILITY_SIDE`).
- **Não resolve** quando os dois roteadores aceitam o que chega sem chamar, nem quando um troca de porta a cada destino
  e o outro é fechado.
- Cada tentativa abre mais uma conexão com o servidor de reserva, por poucos segundos.
- Quem fica direto pela porta nova não refaz a ligação só pra ter caminho de reserva: voltaria pra porta de sempre.

## Medição

Na bancada, chamadas de 45 s a 4 min:

| Roteador que aceita sem chamar | Quem abre por último | 0.2.5 a 0.2.7 | Agora |
|---|---|---|---|
| O de quem decide | ele | reserva até o fim | 7 de 7 no direto, em 9 s |
| O do outro | ele | reserva até o fim | 5 de 5 no direto, em 17 s |
| Nenhum | tanto faz | direto em 1 s | direto em 1 s |
| Os dois | tanto faz | reserva | reserva |

O maior silêncio na voz, com a troca no meio, foi de 102 ms, com o PC compilando outra coisa. Sem isso, 43 ms.

O roteador dos dois amigos não foi medido. O padrão é o mesmo, menos numa vez: em 27/12, às 17h, eles ficaram na reserva
com o outro abrindo por último, e a bancada não repetiu isso.
