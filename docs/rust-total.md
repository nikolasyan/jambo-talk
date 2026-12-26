# Tudo em Rust: divisão do trabalho

Decisão de 22/12/2026: os amigos só recebem o app quando ele estiver **inteiro** em Rust. As versões
no meio do caminho são só nossas. Até lá, a v0.1.3 é a estável.

O que isso muda no plano por fases:

- **Não há mais "jeito por dupla" nem volta pro WebRTC.** A versão nova só faz chamada com a versão nova.
  Quem estiver na antiga continua aparecendo na lista, com um aviso de que precisa atualizar.
- **A voz da galera passa a sair do nosso próprio processo.** Tirar ela do som da tela fica direto:
  o alvo da captura é o próprio app **(supor)**. O ADR 0015 mediu o WebView2 tocando, e só no Windows 11.
- As peças de som, imagem e conexão andam juntas. As telas novas esperaram a prova do eco,
  que passou (ver "Portas").

## As partes

| Crate | Faz | Não conhece |
| --- | --- | --- |
| `jambo-core` | Identidade, grupo, canais, presença e **transporte da mídia** (voz e vídeo pelo iroh) | Aparelhos, telas |
| `jambo-media` | Aparelhos de som, tratamento da voz, fila, mistura, som da tela | Rede, telas |
| `jambo-video` | Captura da tela e da câmera, compressão e descompressão | Rede, telas |
| `jambo-app` | Regras da chamada e da interface: quem está aqui, quem assiste, mudo, avisos, ajustes | Desenho, aparelhos |
| `jambo-ui` (interface) | Só desenha o que o `jambo-app` diz e repassa cliques | Rede, aparelhos |
| `jambo-talk` (programa final) | Junta as partes e faz o que o Tauri fazia (lista abaixo) | Regras |

`Cargo.toml` da raiz, `Cargo.lock`, CI e `docs/` são de quem coordena.

## O que passa de uma pra outra

- **Voz:** 48 kHz, mono, `f32` de −1 a 1, 10 ms (480 quadros) por vez dentro do `jambo-media`. Na rede,
  um pacote Opus de 20 ms.
- **Som da tela:** 48 kHz, estéreo, 20 ms; Opus de 20 ms na rede.
- **Imagem:** quadros em textura da placa de vídeo (D3D11, NV12) sempre que der; H.264 em Annex B na
  rede, com a marca de quadro-chave e a hora da captura em microssegundos.
- **Transporte:** recebe e entrega bytes já comprimidos (`Bytes`) com quem, que trilha (voz, câmera, tela,
  som da tela), sequência, hora e quadro-chave. Voz e som em datagramas; vídeo em um stream por quadro ou
  grupo, que pode ser abandonado se atrasar.

### Conversa entre os PCs (`jambo-core`)

- **Trilha de controle:** um stream confiável e em ordem por conexão. Leva: versão e o que o PC sabe fazer,
  quais vídeos quero receber, preciso de um quadro-chave (de qual trilha), como estou recebendo (perda, atraso),
  quais telas estou vendo, tecla de falar apertada, acertei um jambo.
- **Quem disca:** o id menor. Se nascerem duas conexões, fica a dele. Conexão que chega antes da presença
  espera até 15 s; sem presença, fecha.
- **Avisa o `jambo-app`:** de pé, caiu (com motivo), caminho direto ou intermediário, banda, atraso e perda. Mídia
  de pé segura a pessoa no canal mesmo se a presença falhar, como hoje.
- **Versão antiga:** a versão vai numa mensagem nova no **fim** de `Message`. Só chama alguém de antigo depois de
  alguns segundos sem ela.

### Vídeo perdido

Quadro abandonado ou faltando: quem recebe para no último bom, pede um quadro-chave e só volta nele. Quem
entra no meio também começa por um quadro-chave. Pedidos repetidos são juntados (no máximo 1 por segundo).

### Quanto mandar

- **Quem decide é o `jambo-app`:** recebe banda, atraso e caminho por pessoa do `jambo-core` e manda o
  `jambo-video` trocar taxa, tamanho e quadros por segundo sem reabrir.
- **No máximo duas compressões por fonte:** uma boa, na qualidade escolhida, e uma leve (480p). Cada pessoa
  recebe uma das duas. Uma internet fraca não piora a imagem dos outros.
- **Teto:** a soma do que sai fica em até 80% da banda estimada. Se não couber, nesta ordem: tela na leve,
  câmera na leve, câmera parada, tela parada. A voz nunca é cortada.
- **O começo é rápido:** a imagem começa na leve, na taxa mais baixa, e sobe 50% por segundo enquanto nada
  reclamou daquela internet nos últimos 10 minutos. Depois de um engasgo, 13% (ADR 0023).
- **Quem chega depois** entra na boa com o que já saía pra todos dividido por igual, e daí sobem juntos.
- **Pelo intermediário:** só a voz e a versão leve, com aviso do motivo. O gratuito segura a conexão inteira ao
  passar do limite, e a voz atrasaria junto.
- Contas pra 6 pessoas (5 envios), que é o tamanho do grupo; 8 tem que funcionar, com qualidade menor.

### Relógio

Som e imagem usam o contador do Windows (QPC), em microssegundos, e o som usa a hora que o próprio Windows dá
na captura. Só se comparam horas do mesmo remetente. A diferença entre as placas de som é corrigida aos poucos
na fila de quem recebe.

### Quadro de vídeo

Um tipo com dois casos: textura D3D11 (NV12) ou memória comum (NV12). O `jambo-video` cria a placa (dispositivo
D3D11) e avisa quando ela se perde; todos os quadros dizem de qual dispositivo são. Quem desenha aceita os dois
casos, e em outra placa pede memória comum.

### Limites do que vem da rede

Um par com defeito não pode derrubar o app, que roda com `panic = "abort"`. O que passar é descartado, e quem
insiste perde a conexão, com aviso.

| O quê | Limite |
| --- | --- |
| Pacote de voz ou som | 1.000 bytes, pra caber num datagrama com o cabeçalho |
| Quadro de vídeo | 2 MiB |
| Imagem | 3840 × 2160, 60 quadros por segundo |
| Mensagem de controle | 4 KiB, 50 por segundo |
| Streams de vídeo abertos por pessoa | 8 |
| Conexões esperando presença | 16 no total |
| Foto | 48 KB, e 1024 × 1024 conferido **antes** de abrir a imagem |

### Som da tela

O `jambo-media` é dono de tudo: de quem é o som de uma janela (hoje em `src-tauri/src/processes.rs`), nunca levar
a janela do próprio app nem a do programa que o abriu, e o **vigia**: compara o que foi capturado com a voz
recebida e, se bater, corta o som da tela e avisa. Ele pega mixer virtual (Voicemeeter, Sonar), outra cópia do app
aberta e Windows que não separa. Sem separação confirmada, a tela vai muda, com aviso.

## Telas: iced

Escolha do dono em 22/12/2026: **iced**, em vez do Slint. É Rust puro, não pede crédito no app e não depende de
nada pago. O preço é mais trabalho pra deixar bonito, e ele muda bastante de uma versão pra outra: a versão fica
presa, e só sobe de propósito. O vídeo é desenhado num pedaço nosso da tela (`shader`), direto na placa.

Medido em 23/12/2026 num i3-1215U com vídeo Intel (`testes/prova-iced`), com imagem gerada, em NV12 vindo da
memória comum:

| Situação | Processador do PC | Memória privada | Memória em uso |
| --- | --- | --- | --- |
| iced parado, sem vídeo | 0% | 137 MB | 208 MB |
| iced com 1 tela 1080p60 e 5 câmeras 720p30 | 2,4% | 230 MB (uns 60 são quadros de teste) | 294 MB |
| App atual parado, sem grupo (8 processos) | – | 185 MB | 415 MB |

Não conta a descompressão. A porta 3 está aberta. Parado, o iced ainda pode emagrecer: falta comparar os modos de
falar com a placa (DX12, Vulkan) e o desenho pelo processador.

### O combinado do `jambo-ui`

- Recebe `&jambo_app::App` e devolve mensagens: `Message::Act(Action)` vai pro `App::act`; o resto é só da tela
  (texto sendo digitado, menu aberto, animação). Nenhuma regra mora aqui: se faltar uma, ela entra no `jambo-app`.
- As fotos chegam prontas em pixels: quem abre e reduz é o programa final, pelo Windows. Sem biblioteca nova.
- Não abre rede, aparelho nem arquivo. O que precisa do Windows (escolher a foto, copiar) sai como pedido
  (`Ask`) pro programa final, que responde com uma mensagem.
- O vídeo entra por uma caixa por quadro na tela (`VideoSlot`), que guarda só o último quadro. Chegar um quadro não
  refaz a tela inteira.
- Parado ou escondido, não redesenha nada.
- Cores, letras e medidas ficam num lugar só (`theme`), com os valores da v0.1.3. A letra vai dentro do programa.
- Ícone e foto passam por uma função cada (`icon`, `avatar`), pra trocar o jeito de desenhar sem mexer nas telas.
- Cada tela tem um retrato em `examples/vitrine`, com estados de mentira, comparável com a v0.1.3.

## O programa final

O que hoje é do Tauri e precisa de dono antes de sair: atualização e instalador, instância única, bandeja, tecla
global e botões do mouse, sons curtos, nome no mixer, registros, diagnóstico e registro de queda.

Não podem mudar: o identificador e a pasta `com.nikolasyan.jambotalk`, a chave de assinatura, a trava de instância
única e os argumentos que a v0.1.3 passa ao instalador (`/P`, `/UPDATE`, `/R`, `/ARGS`). A troca é ensaiada a partir
de uma versão antiga instalada de verdade. **Nenhuma versão intermediária vai pro GitHub como release:** o app
dos amigos a instalaria.

## Contrato da junção

Saiu da comparação do segundo crítico entre o que o `jambo-app` pede e o que os outros crates oferecem. Cada regra
tem **um dono só**. O programa final traduz tipos e liga os fios; não decide nada.

### Dono de cada coisa

| Assunto | Dono | Os outros |
| --- | --- | --- |
| Conectar, reconectar, contar tentativas, "precisa atualizar", segurar quem ficou mudo na presença | `jambo-core` | O app mostra. `Connect`, `Event::Version` e as contas repetidas saem do `jambo-app` |
| Medir banda, fila, perda e ida e volta | `jambo-core` | O app não adivinha a fila pelo tempo de ida e volta |
| Quanto mandar e pra quem, inclusive experimentar mais | `jambo-app` | O core e a imagem só obedecem |
| Quadro-chave, `restart()`, `epoch`, numeração | `jambo-core` ↔ `jambo-video`, ligados direto no programa final | O app nem fica sabendo |
| Abrir, perder e recuperar aparelho de som | `jambo-media` | O app ouve |
| Tecla de falar | `jambo-app` | O `set_push_to_talk` do `jambo-media` fica desligado |
| Vazamento da voz no som da tela | `jambo-media` | O app avisa |

### O que muda no `jambo-core`

- `LinkView::bandwidth_bps` vira `Option`: vazio até haver medida de verdade. `queue_ms` vale mesmo só com voz.
- `retry(who)` com a ligação de pé fecha e disca de novo: é o "Tentar de novo" de uma ligação ruim.
- Som da tela por pessoa, separado do vídeo: `serve_sound(who, bool)`.
- `report_bad(who)`: o programa conta os quadros que o `jambo-video` recusou e o core corta quem insiste.
- `MediaEvent::Link` só quando o estado muda. Os números vêm de `links()`, por pergunta.
- Quem sai e volta recebe o mesmo que recebia (`serve`), até o app dizer outra coisa.

### O que muda no `jambo-app` (feito)

- **Só voz até medir.** O que libera a imagem é a fila (`queue_ms`), que a voz já mede: a banda só nasce com vídeo
  passando. Com 1,5 s de fila boa, a versão leve na taxa mais baixa; daí o limite de cada pessoa cresce 13% por segundo, enquanto a fila e a perda deixarem. A experiência passa pelo teto da soma: senão a banda nunca cresce.
- `Effect::Silence(bool)` pro ensurdecer, que cala tudo de uma vez, inclusive quem ainda não está na lista.
- `Event::Link` leva o estado do core, com motivo e tentativas. Uma vez por segundo, `Event::Measure` traz banda (ou
  nada), fila, perda, ida e volta e os números de "Ver números".
- "Está mandando" (o par avisou) e "está chegando" (veio o primeiro quadro) são acontecimentos diferentes.
- Comando do núcleo e resposta levam número. Todo pedido tem prazo, com aviso.
- Capturas falham e caem com motivo próprio (`CaptureError`), nunca só texto.
- Novos acontecimentos: captura pausada (janela minimizada, jogo em tela cheia), compressão na placa ou no processador, e
  quantos quadros por segundo saem de verdade. Sem placa, 720p a 30; se nem isso sair, baixa, sempre com aviso.
- `SetCapture` sai: a qualidade vai toda em `Encode`.
- O que chega de quem ainda não está na lista do canal fica guardado: ligação, vídeo, som e medidas.

### O que muda no `jambo-media` (feito)

- Microfone à parte pro teste de Ajustes, com o mesmo tratamento da voz e o nível. Se o escolhido não existe, falha: não
  cai no padrão.
- Sons curtos entram na mistura, pra irem pra referência do eco, e avisam o fim. Fora da chamada, abrem a saída só
  enquanto tocam.
- Os avisos do som da tela dizem de qual compartilhamento são.
- Aviso de "resolvido" pra compressão e pro eco parcial.
- Na prática: `apart::MicTest`, `apart::OneShot`, `Sound::play` e o número em `Sound::share`.
- `Sound::cut(number)` para um som curto que ainda toca, sem estalar.

### O que é só do Windows (`jambo-pc`, novo)

- `keys::Keys`: a tecla de falar, do teclado ou dos botões laterais do mouse, com os nomes que a v0.1.3 gravou. `check()`
  pergunta ao Windows se ela segue apertada.
- `only_one::claim`: um app só por PC, com os mesmos nomes da v0.1.3: a antiga e a nova não abrem juntas.
- `photo`: escolher, abrir, virar, cortar e reduzir a foto pelo próprio Windows. Uma foto da rede que não abre vira a
  inicial do nome.
- `tray::Tray`: o ícone perto do relógio. `update::Updater`: procura, baixa, confere a assinatura e a versão assinada, e
  chama o instalador com os argumentos da v0.1.3.
- `logs`, `crash`, `diagnostics`, `usage` e `shell`: registros, motivo de queda, arquivo de diagnóstico, gasto do app e
  abrir pastas e Configurações. Mesmos nomes de arquivo da v0.1.3.
- O nome no mixer do Windows não precisa mais de nada: o som agora sai do próprio programa.

### No programa final

- `LinkGone` sai quando a pessoa some de `links()`: o core não avisa se ela já estava sem ligação.
- `Peer` junta `Wants` e `Activity` do core. `Retried` vira `Connecting` ou `Reconnecting`. `OpenTwice` precisa de aviso.
- `Quit` só fecha depois de gravar.
- O ganho de cada pessoa é guardado e aplicado antes do primeiro pacote dela. Cada `epoch` novo recomeça a fila.
- Soltar som, câmera, tela e quem assiste acontece fora da thread das telas. Reabrir a mesma câmera espera a de antes
  soltar.
- Cada tela ou janela da escolha vira uma linha numa tabela com o `Target` dela. Número velho falha.
- Imagem que não descomprime vira aviso.

## Portas: o que se mede antes de seguir

1. **Eco** contra a v0.1.3, com caixa de som, notebook e Bluetooth. Primeiro com gravações, mudo; depois com som,
   combinado antes. Reprovou o `sonora`: tenta o cancelador do Windows e depois a peça de chamada do Chrome. Se
   nenhum servir, a v1.0 não sai com voz pior: o lançamento espera.
2. **Voz com tela pesada ao lado**, com envio de 5 a 10 Mbps e perda.
3. **Desenho:** 5 vídeos e uma tela 1080p, medindo memória e processador do iced, antes de refazer as telas.
4. **Som da tela** com o próprio app tocando e se excluindo, no Windows 11 (toca som). O 10, no PC de um amigo.
5. **Só pelo intermediário:** quanto passa e quanto atrasa.
6. **Compressão:** quantas ao mesmo tempo, na placa e no processador.
7. **Troca real** a partir da versão antiga.

## Riscos aceitos e perguntas abertas

- Quem ficar na versão antiga vê "Conectando" e um texto que põe a culpa no outro lado. Não dá pra mudar o que já
  está instalado.
- Os ajustes (aparelhos, tecla, volumes, qualidade) ficam hoje no navegador. Como trazer está em aberto.
- Expulsar uma pessoa continua exigindo trocar de grupo.

## Regras pra todo mundo

- Textos e comentários em português do Brasil, curtos e simples.
- **Nenhum erro sem aviso** (ADR 0016): erro volta tipado pra quem chama, sem `unwrap` no caminho da chamada.
  O programa final roda com `panic = "abort"`.
- Relógio, aparelhos e rede atrás de traits, pra testar sem placa de som, câmera nem internet.
- Testes não tocam som, não abrem microfone nem câmera e não gravam imagem da tela.

## Como as frentes ficam alinhadas

- **Este arquivo é o combinado.** Quem coordena é o único que muda ele. Uma frente que precise de outra
  coisa não improvisa: diz o que falta e por quê, e segue com o que não depende disso.
- **Cada frente mexe só na sua pasta.** Nada de mudar o crate do vizinho pra encaixar.
- **O encaixe é provado, não suposto.** Cada frente entrega a lista do que expõe e um teste que usa a peça
  como o programa final vai usar.
- **Um crítico sem viés em cada etapa.** É um agente que não fez a peça e recebe só o objetivo e o código,
  sem a justificativa de quem fez. O trabalho dele é achar onde quebra. Nada entra sem passar por ele, e
  cada falha vira correção com teste ou fica escrita aqui como risco aceito.
- **O que só dá pra saber medindo fica marcado "(supor)"** até ser medido. Foi assim que o vazamento da voz
  no som da tela passou pelos testes mudos e pela leitura do código, e só apareceu com som de verdade.

`docs/voz-em-rust.md` vale no que não contradiz este arquivo: a escolha do jeito por dupla e a volta pro
WebRTC saíram.

## Estado das frentes (23/12/2026)

**Som (`jambo-media`): escrito, com eco, ruído, ganho e Opus, e corrigido depois de dois críticos.** Só testes
mudos; nenhum aparelho real foi aberto.
Uso de exemplo: `crates/jambo-media/tests/chamada.rs`.

**Regras do app (`jambo-app`): escritas, com 237 testes contra um mundo de mentira.** As falhas dos dois críticos foram
corrigidas. Na simulação com 20 Mbps, a imagem chega na boa em 20 a 31 s e volta de um engasgo de 5 s em 12 a 34 s. Risco
aberto: com 3 ou 4 vendo a tela em até 1,3 Mbps, a fila passa de 100 ms por até 1,1 s.

**Telas (`jambo-ui`): escritas em iced, com 52 testes e 47 retratos.** Com o crítico. Paradas, usam 0,3% de um núcleo
e uns 200 MB (o app de hoje usa 415). Exemplo de uso: `crates/jambo-ui/examples/vitrine`.

**Windows (`jambo-pc`): escrito, com 19 testes.** Falta ver a tecla apertada de verdade e o ícone na bandeja.

**Imagem (`jambo-video`): escrita, com 75 testes.** As 11 falhas do crítico foram corrigidas,
e mais uma: abrir um compressor congelava a imagem de todos por até 0,5 s. Agora ele abre ao lado (no máximo 90 ms). Câmera, monitor inteiro, NVIDIA, AMD e Windows 10 não
foram testados.

**Conexão (`jambo-core`): escrita, com 134 testes entre nós de verdade neste PC, inclusive contra a v0.1.3.** Com o
crítico. Internet de verdade e o intermediário gratuito não foram testados.

### Conexão: medida neste PC, com rede simulada

| Envio e perda | Voz sem tela, 95% chegam em | Com tela pesada, controle atual (CUBIC) | Com BBR3 |
| --- | --- | --- | --- |
| 5 Mbps, 0% | 26 ms | 87 ms, tela a 4,0 Mbps | 73 ms, tela a 3,9 |
| 5 Mbps, 2% | 24 ms | 40 ms, tela a 1,9 | 57 ms, tela a 3,7 |
| 10 Mbps, 0% | 24 ms | 72 ms, tela a 7,6 | 68 ms, tela a 7,3 |
| 10 Mbps, 2% | 25 ms | 71 ms, tela a 1,0 | 58 ms, tela a 6,5 |

- **O atraso de 2 a 7 s que apareceu numa rodada era do simulador de rede**, que se enrolava com o PC ocupado. O crítico
  repetiu e provou.
- **Mas o app tinha um parecido:** quando a banda cai de repente (10 pra 2 Mbps), a voz atrasava de 1 a 3 s por uns 16 s,
  porque o vídeo enche a fila. Em correção.
- Cortado o caminho direto, a volta pelo intermediário leva 8 s sem voz. Meta: menos de 2,5 s. Em correção.
- Com 1 Mbps, até o vídeo leve atrasa a voz (600 ms). O `jambo-app` tem que começar só com voz.
- **Fica o CUBIC.** O BBR3 é melhor com vídeo já correndo, mas depois de 60 s só de voz não deixou o vídeo passar de
  0,1 Mbps em 3 de 3 rodadas, que é o caso mais comum aqui. Reavaliar quando os defeitos #852, #873 e #939 do `noq`
  fecharem.
- Pacote de som de até 1.000 bytes, pra caber num datagrama com o cabeçalho.

### Imagem: medida neste PC (i3-1215U, vídeo Intel), com imagem gerada e outras frentes compilando

| Em 1080p | Placa | Processador |
| --- | --- | --- |
| Comprimir um quadro | 4 a 5 ms | 14 a 20 ms |
| Trazer pra memória | 5 a 6 ms | — |
| 2 enviando e 5 recebendo, a 30 fps | Coube nas 3 rodadas, com 10 a 17% do PC | Falhou em 2 de 3 |

Decidido:

- **Sem compressão na placa, o teto é 720p a 30 fps**, com aviso do motivo. O `jambo-video` diz pelo `Engine` se está na
  placa. Medido com 2 enviando e 5 recebendo: 30 por segundo em 7 de 10 vezes, com 25 a 37% do PC; nas outras 3, 25 a
  26. Serve sem folga: se o PC não acompanhar, o `jambo-app` baixa os quadros por segundo ou larga a versão leve.
- Na Intel, cada troca de taxa custa um quadro-chave: o `jambo-app` só troca quando a mudança é grande.
- Quando muda o `epoch` ou a versão, quem junta as partes chama `Watch::restart()`: sem isso a imagem trava.
- `Broadcast::start` volta já, e o resultado vem em `Sent::Opened` ou `Sent::Ended`. Soltar leva até 1,5 s: fora da thread
  das telas.
- Uma janela é guardada com o programa e a hora de início dele (`WindowId`): se o Windows reaproveitar o número, a
  captura para em vez de mostrar outra janela.
- Windows "N", sem o pacote de mídia: carregar o `mfplat.dll` só na hora de usar, com aviso.

### Bibliotecas do som

| Pra quê | Escolha | Por quê |
| --- | --- | --- |
| Eco e ganho | `sonora` 0.3.0 | A cadeia do Chrome (WebRTC) refeita em Rust |
| Ruído | `nnnoiseless` 0.5.2 | O RNNoise, o mesmo da v0.1.3. Com os mesmos sons, a voz sai com a mesma força, com até 1,6 dB de diferença |
| Compressão | `ropus` 0.12.18 | O Opus oficial refeito em Rust. A `opus` é em C e exigiria instalar o CMake |
| Falhas da rede | a nossa fila | A `neteq` traz um servidor web junto, e a nossa fila já faz o trabalho |

### Eco: medido com sala e vozes geradas (mudo)

| Situação | Resultado |
| --- | --- |
| Só o outro fala | Tira de 39 a 63 dB do eco, também com 300 ms de atraso, caixa que distorce e relógios diferentes |
| Jogo na caixa | Tira 35 dB |
| Os dois falam, eco 10 dB abaixo do som da caixa | 38% dos pedaços da fala de quem está aqui somem |
| O mesmo, com eco 20 dB e 30 dB abaixo | 10% e 1% |
| De fone, nos primeiros 8 a 12 s com os dois falando | Come a fala até perceber que não há eco |

**Contra a v0.1.3** (o cancelador do navegador), com os mesmos sons e sem tocar nada (`testes/eco-comparado`):

| Situação | Navegador | Nosso |
| --- | --- | --- |
| Eco 10 dB abaixo, eco alto que distorce, sala com muita reverberação | tira 59, 64 e 41 dB | tira 53, 58 e 39 dB |
| Os dois falam, eco 20 dB abaixo: média do que some, em 3 conversas | 26% | 19% |
| De fone, em 3 conversas: quando a voz firma | 2 s, mais de 14 s e 8 s | 10 s, 10 s e 8 s |

O que sobra nos dois primeiros casos fica abaixo de -79 dB, que não se ouve. **A porta 1 passou na parte muda.** A parte
com som, no PC do dono, fica pra primeira chamada completa do app novo, combinada antes: não segura mais as telas.

Decidido:

- **O jeito de perceber o fone é o do navegador** (`TransparentModeType::Legacy`). O `Hmm` às vezes é mais rápido, mas
  numa conversa de 30 s calou a pessoa de vez aos 15 s.
- **De fone, o eco não entra em ação.** O Windows diz se a saída é um fone. Como ele erra com fone de plugue comum, há
  três modos (`EchoMode`): sozinho, sempre e nunca. Ajustes precisa mostrar isso.
- O cancelador só funciona se ouvir a caixa antes do microfone: com a referência 40 ms atrasada, quase nada sai. A voz
  espera por ela até 40 ms, e nada se a saída estiver fechada.
- Um aparelho que abre e cai, ou não abre, entra em pausa sozinho. Os outros continuam valendo na hora.
- `MicControl::resume` só vale com o microfone aberto. Um que abre depois de uma queda espera outro pedido, e o
  `jambo-app` precisa mostrar o mudo nesse caso.
- Cada pedido de aparelho tem um número, e `Opened`, `Refused`, `Lost` e `Missing` dizem a que pedido respondem.
- O microfone nasce mudo: a voz só sai depois de um `set_muted(false)`.
- Quem abre, perde e recupera aparelho é o `jambo-media`. O `jambo-app` ouve os eventos dele e não repete a regra.
- No mudo, o som para de sair. O pacote leva 1 bit de "último antes da pausa".
- Níveis em dB entre os crates; só a tela converte.

A resolver:

- Um amigo na caixa de som, com eco de mais de 0,4 s e música que se repete, ainda pode enganar o vigia.
- O vigia leva de 4 a 11 s pra cortar um vazamento, e esses segundos vão pros amigos. Uma live com a voz do amigo
  daria alarme.
- O cancelador do Windows não serve de reserva boa: o antigo sai abafado (22 kHz) e o novo é só do Windows 11 e
  depende do driver. A reserva real é a peça de chamada do Chrome.

## Instalador e publicação

O Tauri sai também daqui, menos numa coisa: a ferramenta dele que assina (`tauri signer sign --app-version`) continua só
na publicação, porque é ela que grava a versão junto da assinatura, e a v0.1.3 e a versão nova exigem isso.

- **`instalador/jambo-talk.nsi` (feito):** roteiro nosso, em português, montado direto pelo NSIS. Usa a pasta, as chaves
  do registro e os parâmetros da v0.1.3, então passa por cima dela, e ela consegue chamá-lo. A versão nova entra ao lado e
  só troca de lugar quando está inteira no disco; se algo falha, avisa e abre de novo a que já estava lá.
- **`instalador/testar.ps1` (feito):** instala a v0.1.3, atualiza com o app aberto, provoca uma falha e
  desinstala, conferindo cada passo. Roda no GitHub com o app de verdade, e só lá com o nome de verdade.
  Passou inteiro no PC do dono com um programa vazio e outro nome; falta com o app e por cima da v0.1.3.
- **`instalador/montar.ps1` e `aviso.ps1` (feitos):** conferem o executável, chamam o NSIS e escrevem o `latest.json`.
- **`+crt-static` (ligado em `.cargo/config.toml`):** a biblioteca do C vai dentro do app. O `montar.ps1` confere que o
  executável não pede `VCRUNTIME140.dll`.
- **`release.yml` e `ci.yml` (escritos, nunca rodaram):** já no formato final, sem Tauri nem Svelte; só servem depois da
  troca. A máquina é a `windows-2022`, porque a `windows-latest` não traz mais o NSIS. A ferramenta que assina fica em
  `instalador/assinatura`, travada na versão de hoje, e só a etapa de assinar recebe a chave.

## Perdas aceitas

- **Leitor de tela:** na 0.1.3 ele vinha do navegador. O iced 0.14 não tem isso, e nenhuma das bibliotecas que já usamos
  resolve. Volta a ser visto quando o iced tiver. O dono foi avisado em 24/12.
- **Falar com quem está na 0.1.3:** a versão antiga fica em "Conectando" com a nova. Todos atualizam juntos.

## A troca (na ordem)

Os passos 1 a 4 e o 6 foram feitos em 25/12/2026, só no PC do dono. Nada foi enviado nem publicado.

**O passo 5, em 25/12/2026:** instalador de 6,4 MB, montado com o NSIS 3.13. O `testar.ps1` passou nos 25 passos com o
programa de verdade, instalado com outro nome (`montar.ps1 -Nome -Id`), porque o PC já tinha uma 0.1.3 em uso. Falta
passar por cima da 0.1.3 publicada: quem testa isso é o `release.yml`, numa máquina limpa, antes do rascunho. Ele nunca
rodou.

**A volta pra 0.1.3, testada em 25/12/2026** com o programa da 0.1.3 e uma pasta à parte: ela criou os dados, a 0.2
abriu e mudou (nome, banner, GIF, canal, som do grupo), e a 0.1.3 reabriu. Id, nome, foto, código, nome do grupo e
canais continuaram, sem nenhum aviso. De volta à 0.2, banner, GIF e som ainda estavam lá. Não cobre o instalador nem os
ajustes de aparelho, que cada versão guarda no seu lugar.

1. Tirar `src-tauri`, `src`, `package.json` e o que é do Svelte; `ts-rs` sai junto.
2. O antigo `jambo-desktop` vira `jambo-talk`, no pacote e no executável.
3. `.cargo/config.toml`: `+crt-static` no Windows.
4. Versão nova no `Cargo.toml`: sem ela, ninguém recebe a atualização.
5. `instalador/montar.ps1` e `testar.ps1` com o executável de verdade.
6. README, ADRs e CHANGELOG.
