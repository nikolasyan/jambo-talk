# Chamada de ponta a ponta

Abre o app de verdade em duas abas do Edge ou do Chrome e faz uma ligar pra
outra, com WebRTC de verdade. Só o Rust é simulado (`simulacao.js`): presença e
sinais passam de uma aba pra outra, e o teste atrasa, embaralha ou corta a rede.

```sh
pnpm test:ponta                  # todos, uns 4 minutos
pnpm test:ponta volta microfone  # só alguns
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

- Sempre mudo, sem janela e com microfone falso: não toca nem grava nada.
- O navegador é achado nos lugares de costume. Pra usar outro, ponha o caminho
  do executável na variável `NAVEGADOR`.
- Fica fora do CI: depende do navegador instalado e dos tempos da máquina.
- Os avisos do canal tocam pelo Rust, que aqui é simulado: não prova que um deles foi
  ouvido no alto-falante (ADR 0013).
