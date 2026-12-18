# ADR 0008 — Segundo plano na bandeja e um app por PC

**Estado:** aceita · pedido do teste de 18/12

## Contexto

Fechar a janela derrubava a chamada e tirava a pessoa do grupo. No Discord,
fechar só esconde.

## Decisão

- O "X" da janela esconde o app. Ele continua online e na chamada, com um
  ícone na bandeja do Windows, perto do relógio.
- Um clique no ícone abre a janela. O menu do ícone tem "Abrir o Jambo Talk"
  e "Sair", que é o único jeito de fechar de verdade.
- Só um app por PC (`tauri-plugin-single-instance`): abrir de novo pelo
  atalho traz a janela que já está aberta, em vez de ligar outro nó com a
  mesma chave. Com `JAMBO_DATA_DIR` (testes com dois apps no mesmo PC), a
  trava fica desligada.

## Consequências

- Quem não conhece a bandeja pode achar que fechou e continuar com o
  microfone aberto. O anel e o ícone de microfone continuam valendo pros
  outros, e mudo e "Sair" resolvem.
- Com a janela escondida, o WebView2 diminui o ritmo dos timers; a voz não é
  afetada, mas o anel de quem fala pode atrasar até a janela voltar.
