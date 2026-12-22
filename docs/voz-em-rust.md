# Voz em Rust: desenho da v0.3

Proposta do arquiteto pra fase 2 da migração, escrita antes do código. Vira ADR quando for
aceita. O que está marcado com **(supor)** ainda não foi conferido.

## Decisões

- **O jeito é escolhido por dupla, e não pelo canal inteiro.** Duas pessoas na versão nova usam
  a voz em Rust; com quem está na antiga, continua o WebRTC. "Todos ou ninguém" faria a chamada
  inteira trocar de jeito cada vez que alguém entrasse ou saísse.
- **Um microfone só, aberto pelo Rust.** Pra quem está na versão antiga, o som já tratado vai pra
  página pelo mesmo caminho do som da tela, e dali pro WebRTC.
- **O cancelador de eco escuta a saída de som inteira,** e não só o que o app toca. Senão, quem
  usa caixa de som devolveria o som do próprio jogo.
- **O som das telas dos outros passa pro Rust depois,** numa versão separada da voz.
- **O jeito antigo não sai na v0.3.** Se a voz em Rust cair por 5 s com alguém, volta pro WebRTC.

## Quem faz o quê

| Parte | Trabalho |
| --- | --- |
| `jambo-core` | Protocolo da voz (`jambo/voice/1`), sessões, quem pode falar com quem, o que cada PC sabe fazer |
| `jambo-media` | Aparelhos e tratamento do som; não conhece a rede |
| `src-tauri` | Liga um no outro |

| Thread | Trabalho |
| --- | --- |
| Microfone | 10 ms por vez, mono, 48 kHz |
| Referência | O que sai na caixa de som, pro cancelador |
| Tratamento | Eco, ganho, ruído, corte, volume, mudo e tecla de falar, compressão em Opus de 20 ms |
| Saída | Por pessoa: fila que disfarça falhas e volume; depois soma, limita e toca |

Meta de atraso sem contar a internet: perto de 100 ms. Aparelhos, relógio, cancelador, fila e rede
ficam atrás de traits: o tratamento roda com arquivos de som, sem placa e sem barulho.

## Mensagens

- **Voz:** datagramas do iroh com 12 bytes de cabeçalho (versão e tipo, avisos, época, sequência,
  hora, volume) e o Opus depois. Quem fala é a própria conexão, que já tem a chave da pessoa.
- **O que cada PC sabe fazer:** uma variante nova no **fim** de `Message`, com pares de número e
  valor. Versões antigas não entendem e descartam (`wire.rs`, `inner.rs`). `Presence` não muda.
- **Só entra quem está no canal:** a conexão é aceita se a presença confirmar.
- **Fila de envio curta:** a do iroh guarda 1 MiB, que seriam minutos de voz velha.

## Etapas

1. Medir a v0.1.3: falhas disfarçadas e atraso da fila, que o registro ainda não guarda.
2. Tratamento do som com arquivos. *Mudo.*
3. Bancada de eco com gravações e sala simulada. *Mudo.*
4. Conexão com voz de mentira, perdas e só pelo intermediário. *Mudo.*
5. Aparelhos de verdade, com troca no meio.
6. **Prova do eco,** com caixa de som e combinada antes: notebook, microfone USB e Bluetooth.
7. Ligar por dupla: primeiro desligado de fábrica, depois ligado.

**Passa** se o eco que sobra ficar a até 3 dB do da v0.1.3, nenhuma palavra for cortada quando dois
falam juntos e os amigos não souberem dizer qual é qual. **Não passou:** a voz em Rust fica só pra
quem usa fone, ou se tenta outro cancelador.

## Riscos

1. **Eco.** O `sonora` é novo.
2. **Voz disputando a internet com o nosso próprio vídeo (supor).** Hoje os dois dividem a mesma
   conta de banda; separados, uma tela a 6 Mbps pode atrasar a voz numa internet fraca.
3. Voz e câmera fora de sincronia.
4. Intermediários gratuitos do iroh não prometem aguentar voz o tempo todo.
5. Fone Bluetooth muda de modo quando o microfone abre.
6. `panic = "abort"`: um erro na thread do som fecharia o app inteiro.
