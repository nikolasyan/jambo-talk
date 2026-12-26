# ADR 0023 — A imagem sobe rápido enquanto nada reclamou

**Estado:** aceita · v0.2.4.

## Contexto

Quem abria uma tela via 480p por uns 11 s e só chegava na qualidade escolhida em uns 22 s, mesmo com internet de
sobra. O app começava na taxa mais baixa e subia 13% por segundo, sempre.

Quando mais alguém abria a mesma tela, piorava pra todos: a versão boa é uma só, e ela descia até a taxa de quem
estava chegando, que é a mais baixa. De 4 Mbps ia pra 1 Mbps, e voltava aos 13%.

## Decisão

- **Sem fila, perda nem queda nos últimos 10 minutos, sobe 50% por segundo.** Depois de um engasgo, volta aos 13%
  de antes: aí o limite já é conhecido, e passar dele de novo atrasa a voz.
- **Quem segura a voz na subida é o `jambo-core`**, que só solta o vídeo no ritmo da banda medida. A conta do
  `jambo-app` é feita uma vez por segundo, e sozinha não daria conta de uma subida dessas.
- **Quem chega entra na boa com o que já saía pra todos dividido por igual.** A soma não aumenta nessa hora, então a
  internet de quem manda não sente. Daí sobem juntos. Só vale pra quem não teve engasgo há pouco: os outros seguem
  a regra de antes.

## Consequências

- Nada muda nas mensagens. Vale pra quem manda a imagem.
- Numa internet curta, o começo passa do limite uma vez, e a voz espera um pouco mais nessa hora.
- Quem já via ainda perde um pouco quando chega outro: no máximo metade da taxa, por até 3 s, sem mudar de tamanho.

## Medição

Internet simulada, tela em 1080p a 30 quadros, contando de quando a imagem aparece:

| | Antes | Depois |
|---|---|---|
| Sai do 480p | 11 s | 4 s |
| Qualidade inteira | 22 s | 8 s |

Com o núcleo de verdade e só a internet simulada (`bancada_da_tela_que_comeca`), na pior das duas rodadas:

| Internet | Voz, 95 em 100, antes | Depois | Voz acima de 100 ms, depois |
|---|---|---|---|
| 1 Mbps | 42 ms | 70 ms | 0,06 s |
| 2 Mbps | 36 ms | 61 ms | 0,16 s |
| 3 Mbps | 34 ms | 56 ms | 0,04 s |
| 5 Mbps | 34 ms | 50 ms | nada |
| 100 Mbps | 33 ms | 33 ms | nada |

Falta medir com internet de verdade.
