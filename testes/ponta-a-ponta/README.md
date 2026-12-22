# Chamada de ponta a ponta

Abre o app de verdade em duas abas do Edge ou do Chrome e faz uma ligar pra
outra, com WebRTC de verdade. Só o Rust é simulado (`simulacao.js`): presença e
sinais passam de uma aba pra outra, e o teste atrasa, embaralha ou corta a rede.

```sh
pnpm test:ponta                  # todos, uns 5 minutos
pnpm test:ponta volta microfone  # só alguns; dá pra rodar grupos ao mesmo tempo
```

| Cenário | O que prova |
| --- | --- |
| `presenca` | a voz e a pessoa continuam quando só o gossip cai |
| `canal` | quem não está no canal não abre voz |
| `antes` | sinal que chega antes da presença liga |
| `volta` | quem sai e volta sem ser visto religa, com a rede fora de ordem (`VEZES=12` repete mais) |
| `morre` | app fechado à força some do canal |
| `microfone` | ordem com o aviso do canal, reaproveitamento e mudo |
| `semmicrofone` | entrar só ouvindo, ligar depois, desconectar no meio |
| `trava` | microfone que nunca responde |
| `tecla` | apertar pra falar ao entrar e sair rápido |
| `borda` | a borda acende nos dois lados com a tecla, mesmo em silêncio |
| `plateia` | quem assiste aparece pra todos, e tela sem som diz o motivo; o volume da tela vai a 400% |
| `somdatela` | o som capturado pelo Rust chega no outro, e para junto com a tela; sem ele, vai o do navegador |
| `avisos` | o que falha aparece na tela com motivo e ajuda, inclusive por cima dos Ajustes |
| `numeros` | os números ao vivo em Conexões, com o volume em que o som da tela chega |
| `registro` | as linhas do registro de desempenho, sem IP nem nome |
| `aparelhos` | trocar microfone e saída no meio, com o cancelamento de eco junto |

- Sempre mudo, sem janela e com microfone falso: não toca nem grava nada.
- O navegador é achado nos lugares de costume. Pra usar outro, ponha o caminho
  do executável na variável `NAVEGADOR`.
- `FOTOS=pasta` guarda imagens das telas nos cenários novos, e `JANELA=1200x720` muda o
  tamanho da janela (o normal é o mínimo do app, 960x560).
- A tela compartilhada é um desenho e o som dela é um tom: o seletor e as capturas do Windows não são testados aqui.
- Fica fora do CI: depende do navegador instalado e dos tempos da máquina.
- Os avisos do canal tocam pelo Rust, que aqui é simulado: não prova que um deles foi
  ouvido no alto-falante (ADR 0013).
