# ADR 0013 — Os avisos do canal tocam pelo Rust

**Estado:** aceita · v0.1.2

## Contexto

O som de saída nunca era ouvido, e o de entrada sumia de vez em quando, com o log
dizendo "aviso tocado".

Medido no alto-falante em 19/12/2026, num notebook com saída Realtek, dentro do app
instalável:

- quando o microfone abre ou fecha, com cancelamento de eco, o som do WebView2 fica mudo
  por cerca de 1 s, começando de 0 a 2 s depois;
- com o microfone aberto, o som do WebView2 passa por um filtro de conversa: a fala sai
  no volume normal e uma nota contínua sai umas 75 vezes mais fraca. Os avisos são notas;
- o som de outro programa não sofre nenhum dos dois.

Nada disso chega na página: nem erro, nem o relógio do áudio para.

## Decisão

- Os avisos e o "Testar som" são desenhados e tocados pelo Rust (`src-tauri/src/sound.rs`),
  direto na saída escolhida. Medindo 11 entradas e 11 saídas, com 0,9 a 5 s entre uma e
  outra, as 22 saíram inteiras.
- Esse som fica fora do cancelamento de eco. Por isso, ao entrar, o aviso toca e só
  depois o microfone abre. Ao sair, o microfone é calado na hora e fecha depois do aviso.
- O Rust olha o medidor do Windows enquanto toca. Se o som não saiu, toca mais uma vez, e
  o log só diz "ouvido na saída" quando ele saiu.
- Trocar de canal, ou voltar logo depois de sair, aproveita o microfone aberto, calado até
  o aviso acabar.
- Microfone que falhou ou foi desconectado só volta a transmitir com um clique:
  ninguém pode voltar a ser ouvido sem saber.

## Alternativas recusadas, depois de testadas

- **Tocar pela página antes de mexer no microfone:** falha ao sair logo depois de entrar.
- **Esperar um tempo fixo:** o começo do silêncio varia demais com a carga do PC.
- **Conferir com uma sondagem inaudível na página:** o filtro de conversa apaga a sondagem.
- **Manter a saída aberta ou mudar a latência dela:** não evita o silêncio.
- **Desligar o `ChromeWideEchoCancellation`:** evita, mas a voz dos amigos sai pelo Web
  Audio e só esse recurso a tira do eco. Quem usa alto-falante devolveria a voz de todos.

## Consequências

- Quem entra leva cerca de 1 s até ser ouvido.
- Com alto-falante, o aviso de quando **outra** pessoa entra ou sai pode ser captado pelo
  seu microfone. Os outros ouvem o próprio aviso no mesmo instante, e o RNNoise ajuda a
  abafar. Falta ouvir numa chamada real.
- A voz dos amigos também some por cerca de 1 s quando o microfone abre. É anterior a
  esta versão, e não achamos como evitar sem perder o cancelamento de eco.
- Desde a v0.1.3, os sons de interação (ligar, desligar, abrir uma tela, plateia) vêm pelo
  mesmo caminho, com uma opção separada. Eles não seguram o microfone nem insistem: um que
  não saiu fica pra trás.
- **O som das telas compartilhadas passa pelo mesmo filtro, e isto está em aberto.** Ele
  toca pela página: com o microfone de quem assiste aberto, música e efeitos podem sair bem
  mais fracos que a voz. Bate com a queixa de 20/12 ("a tela do jogo estava muito baixa"),
  mas não foi medido com som de jogo. A v0.1.3 deixa o volume da tela à vista e até 400%, o
  que ajuda mas não desfaz o filtro. Tocar esse som pelo Rust desfaria; antes, conferir o eco
  e duas pessoas compartilhando a tela inteira ao mesmo tempo.
- O navegador sozinho (Edge) se comporta diferente do app: teste de som vale dentro dele.
