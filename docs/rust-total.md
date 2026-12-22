# Tudo em Rust: divisão do trabalho

Decisão de 22/12/2026: os amigos só recebem o app quando ele estiver **inteiro** em Rust. As versões
no meio do caminho são só nossas. Até lá, a v0.1.3 é a estável.

O que isso muda no plano por fases:

- **Não há mais "jeito por dupla" nem volta pro WebRTC.** A versão nova só faz chamada com a versão nova.
  Quem estiver na antiga continua aparecendo na lista, com um aviso de que precisa atualizar.
- **A voz da galera passa a sair do nosso próprio processo.** Tirar ela do som da tela fica direto:
  o alvo da captura é o próprio app (ver a medida no ADR 0015).
- Interface e mídia andam juntas, em vez de uma depois da outra.

## As partes

| Crate | Faz | Não conhece |
| --- | --- | --- |
| `jambo-core` | Identidade, grupo, canais, presença e **transporte da mídia** (voz e vídeo pelo iroh) | Aparelhos, telas |
| `jambo-media` | Aparelhos de som, tratamento da voz, fila, mistura, som da tela | Rede, telas |
| `jambo-video` | Captura da tela e da câmera, compressão e descompressão | Rede, telas |
| `jambo-app` | Regras da chamada e da interface: quem está aqui, quem assiste, mudo, avisos, ajustes | Desenho, aparelhos |
| interface | Só desenha o que o `jambo-app` diz e repassa cliques | Rede, aparelhos |

Só o programa final junta as partes.

## O que passa de uma pra outra

- **Voz:** 48 kHz, mono, `f32` de −1 a 1, 10 ms (480 quadros) por vez dentro do `jambo-media`. Na rede,
  um pacote Opus de 20 ms.
- **Som da tela:** 48 kHz, estéreo, 20 ms; Opus de 20 ms na rede.
- **Imagem:** quadros em textura da placa de vídeo (D3D11, NV12) sempre que der; H.264 em Annex B na
  rede, com a marca de quadro-chave e a hora da captura em microssegundos.
- **Transporte:** recebe e entrega bytes já comprimidos (`Bytes`) com quem, que trilha (voz, câmera, tela,
  som da tela), sequência, hora e quadro-chave. Voz e som em datagramas; vídeo em um stream por quadro ou
  grupo, que pode ser abandonado se atrasar.

## Regras pra todo mundo

- Textos e comentários em português do Brasil, curtos e simples.
- **Nenhum erro sem aviso** (ADR 0016): erro volta tipado pra quem chama, sem `unwrap` no caminho da chamada.
  O programa final roda com `panic = "abort"`.
- Relógio, aparelhos e rede atrás de traits, pra testar sem placa de som, câmera nem internet.
- Testes não tocam som, não abrem microfone nem câmera e não gravam imagem da tela.
