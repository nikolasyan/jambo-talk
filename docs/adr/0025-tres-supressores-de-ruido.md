# ADR 0025 — Três supressores de ruído, e limpar a voz de quem você ouve

**Estado:** aceita · v0.2.5 · completa o ADR 0005.

## Contexto

O RNNoise só limpa a voz de quem fala, e só se a pessoa deixar ligado. Um amigo com ventilador e o supressor
desligado incomoda todo mundo, e ninguém mais pode fazer nada além de abaixar ele. E o RNNoise tira pouco de
alguns barulhos.

## Decisão

- Em Ajustes, com o supressor ligado, a pessoa escolhe qual:

| | Biblioteca | Pra quê |
|---|---|---|
| Suave | o do Chrome (WebRTC), pela `sonora`, no nível mais baixo | mexer pouco na voz |
| Padrão | RNNoise, pela `nnnoiseless` | quase todo mundo |
| Forte | DeepFilterNet 3, do repositório do autor, num commit fixo | mais barulho, num PC com folga |

- O Forte roda com a conta sempre inteira (`with_thresholds`). De fábrica ele pula partes quando há pouco
  ruído, perde o passo e come a fala.
- O modelo do Forte mora numa thread só dele, porque não pode trocar de thread. Enquanto abre, vai o Padrão. Se
  a média passar de 6 ms a cada 10 ms de som, volta o Padrão e a pessoa é avisada.
- Se ele travar (150 ms sem responder), vai o Padrão e ele abre de novo 10 s depois, sem aviso. Na terceira
  travada, desiste e avisa; 5 min de trabalho sem travar zeram a conta. *(Depois da 0.2.5; antes, uma travada só
  já fazia desistir.)*
- No menu de volume de cada pessoa há "Tirar o ruído desta pessoa": o RNNoise na voz que chega, só neste PC.
  Fica o RNNoise porque roda na thread do som, que não pode esperar nem mexer na memória.
- O do WebRTC não traz navegador nenhum (ADR 0018): é só a conta do som, refeita em Rust, da mesma `sonora` que
  já tira o eco e ajusta o ganho.
- O Krisp ficou de fora: é fechado e depende de contrato.

## Medidas

Sem tocar nada: uma voz gerada pelo Windows em português e uma gravada, com um ventilador simulado e dois
barulhos gravados, a 5 e 15 dB. "Fala comida" é a parte da fala que caiu mais de 8 dB.

| | Ventilador nas pausas | Fala comida (todos os casos) | Atraso | Conta por 10 ms |
|---|---|---|---|---|
| Suave | −7 dB | até 0,5% | 10 ms | 0,01 ms |
| Padrão | −25 a −32 dB | até 6% | 10 ms | 0,06 ms |
| Forte | −32 a −43 dB | até 6% | 30 ms | 0,9 ms |
| Forte, como vem de fábrica | −44 dB ou mais | até 43% | 30 ms | 0,6 ms |

No nível alto do Chrome, a fala comida ia a 40%: por isso o Suave usa o mais baixo. Num dos barulhos
gravados, o Forte tirou menos que o Padrão.

## Consequências

- O programa vai de 12,7 para 36 MB, pelo modelo (8 MB) e pela biblioteca que faz as contas. Comprimido, que é
  mais ou menos o que cada um baixa, fica em uns 17 MB.
- Compilar do zero baixa o repositório do DeepFilterNet e leva mais tempo. As `tract-*` ficam presas na 0.21.4,
  no `Cargo.toml` da `jambo-media`: com uma mais nova, ele não compila.
- Nada muda nas mensagens entre os PCs.
