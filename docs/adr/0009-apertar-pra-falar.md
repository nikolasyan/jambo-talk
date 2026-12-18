# ADR 0009 — Apertar pra falar com atalho global

**Estado:** aceita · pedido do teste de 18/12

## Contexto

Jogando, a galera quer falar só quando aperta uma tecla, sem precisar trazer
o Jambo Talk pra frente.

## Decisão

- Modo de voz em Ajustes: microfone aberto (padrão) ou apertar pra falar.
- A tecla é um atalho global do Windows (`tauri-plugin-global-shortcut`), que
  avisa quando aperta e quando solta, mesmo com o jogo na frente. O padrão é
  F8, e dá pra gravar outra em Ajustes, com Ctrl, Alt ou Shift junto.
- Também vale um botão lateral do mouse (Mouse 4 ou 5). O atalho global não
  aceita mouse, então o Rust instala um gancho de mouse de baixo nível do
  Windows (`WH_MOUSE_LL`, em `src-tauri/src/mouse.rs`) numa thread própria. O
  gancho só observa e repassa todo clique, e avisa o front pelo evento
  `ptt_mouse`.
- No apertar pra falar, a trilha do microfone só liga enquanto a tecla está
  apertada. Não renegocia nada: é a mesma trilha do mudo.
- O atalho só é registrado enquanto a pessoa está num canal com esse modo
  ligado, e é solto ao sair.

## Consequências

- O Windows entrega a tecla registrada só pro Jambo Talk: enquanto você está
  no canal, ela não chega no jogo nem em outro app. Por isso o padrão é F8 e o
  texto em Ajustes sugere uma tecla que ninguém usa.
- Se outro app já tiver a tecla, o registro falha e a chamada mostra o aviso
  pra escolher outra.
- Com o botão do mouse, o clique continua chegando no jogo: se o jogo usa o
  mesmo botão pra outra coisa, as duas acontecem.
- O gancho de mouse fica instalado do primeiro uso até o app fechar, mas sem
  botão escolhido ele ignora tudo. Antivírus e anti-cheat às vezes desconfiam
  de ganchos assim; o Discord usa o mesmo recurso.
