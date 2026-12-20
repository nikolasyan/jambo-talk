# Arquitetura

O front cuida das telas e de todo o áudio e vídeo, com o WebRTC da webview. O Rust
cuida da identidade, de achar os amigos e de apresentar um PC ao outro.
Nenhum servidor nosso entra no caminho.

```
┌────────────── Front · webview ──────────────┐      ┌──────────── Rust ────────────┐
│ screens/      Entrar, Diagnóstico, Canais   │      │ src-tauri   comandos/eventos │
│ stores/       perfil, grupo, chamada, ajuste│◄────►│ jambo-core                   │
│ rtc/          malha, mic+RNNoise, cam, tela │      │   identity  chave do iroh    │
│ api/          única ponte com o Rust        │      │   presence  quem está onde   │
└──────────────────────┬──────────────────────┘      │   channels  canais da galera │
                       │ voz, câmera e tela          │   wire      msgs assinadas   │
                       │ direto (WebRTC)             │   node      iroh + gossip    │
                       ▼                             └──────────────┬───────────────┘
                 PCs dos amigos ◄──────── iroh-gossip + DHT ────────┘
```

## Como uma chamada começa

1. O app abre e o Rust liga um endpoint do iroh com a chave do PC.
2. O Rust entra no tópico do grupo e procura os outros na DHT do BitTorrent,
   usando o código do grupo. Ninguém precisa estar online antes.
3. A cada 5 segundos, cada PC anuncia canal, microfone, câmera e tela; a cada
   30 segundos, e sempre que chega alguém novo, manda também nome e foto e a
   sua cópia do nome do grupo e dos canais, que cada PC funde com a dele.
   Se a conexão com o grupo cair, o Rust entra de novo sozinho.
4. O front recebe a lista pelo evento `presence_updated` e desenha os canais.
5. Ao entrar num canal, o front abre uma conexão WebRTC com cada pessoa que
   está nele (malha), usando a negociação perfeita.
6. Oferta, resposta e candidatos do WebRTC vão pelo comando `signal_send` e
   chegam do outro lado pelo evento `signal_received`, passando pelo gossip.
7. Conectado, áudio e vídeo vão direto entre os PCs, sem passar pelo Rust.
   Câmera e tela entram e saem dessas mesmas conexões, e um aviso
   `media` na sinalização diz qual stream é a câmera e qual é a tela.

## Núcleo em Rust (`crates/jambo-core`)

| Módulo | Responsabilidade |
| --- | --- |
| `config` | Código e nome inicial do grupo, tempos e servidores STUN |
| `channels` | Nome do grupo e canais, com "última escrita vence" por campo |
| `identity` | Cria a chave do iroh na primeira vez e guarda em `identity.key` |
| `store` | `profile.json`, `members.json` e `group.json` |
| `files` | Leitura e gravação que insistem, gravam de forma atômica e guardam o arquivo estragado |
| `names` | Limite e limpeza dos nomes que vêm da pessoa ou da rede |
| `wire` | Formato das mensagens (postcard) e assinatura de cada uma |
| `presence` | Lógica pura de quem está online, testada sem rede |
| `clock` | Confere a hora do PC por SNTP e percebe quando ela é acertada |
| `node` | Liga tudo à rede e emite `CoreEvent`. Em `node/`: `inner` (estado), `loops` (conexão e anúncios) e `checks` (testes do diagnóstico) |
| `views` | Tipos que atravessam a ponte; o ts-rs gera o TypeScript |

## Contrato entre front e back

Comandos vão do front pro back; eventos vêm do back pro front.

| Nome | Tipo | Dados |
| --- | --- | --- |
| `profile_get` | Comando | Devolve id, nome e foto |
| `profile_save` | Comando | Nome e foto (data URL até 48 KB) |
| `group_get` | Comando | Devolve nome do grupo, canais e STUN |
| `presence_get` | Comando | Devolve a lista de membros |
| `net_status_get` | Comando | Devolve o estado da conexão |
| `net_report_get` | Comando | Devolve o diagnóstico da conexão |
| `net_recheck` | Comando | Refaz os testes e recomeça a busca do grupo agora |
| `windows_settings_open` | Comando | Abre Data e hora ou a privacidade do microfone no Windows |
| `channel_create` | Comando | Nome; devolve o id do canal |
| `channel_rename` | Comando | Id e nome |
| `channel_delete` | Comando | Id (o Geral não pode) |
| `group_rename` | Comando | Nome |
| `channel_join` | Comando | Id do canal |
| `channel_leave` | Comando | Nada |
| `media_state_set` | Comando | Microfone, câmera, tela |
| `signal_send` | Comando | Para quem e a mensagem do WebRTC |
| `sound_play` | Comando | `entrou`, `saiu` ou `teste`, e o nome da saída de som; devolve se o som saiu |
| `presence_updated` | Evento | Lista de membros, você primeiro |
| `signal_received` | Evento | De quem e a mensagem do WebRTC |
| `net_status` | Evento | `starting`, `searching`, `connected` ou `offline` |
| `net_report` | Evento | Relay, DHT, relógio, vizinhos, próxima tentativa, último erro |
| `group_updated` | Evento | Nome do grupo e canais vivos |

As mensagens entre os PCs usam postcard, que não tem nome de campo: mudar um campo de
uma mensagem que já existe quebra a conversa com quem ainda não atualizou. Coisa nova
vai numa mensagem nova.

## Segurança e IP

- Na conexão direta, cada amigo enxerga o IP público dos outros. Entre amigos
  é aceitável; o app não serve pra conversar com desconhecidos.
- Os registros na DHT são cifrados com o código do grupo: sem o código,
  ninguém acha o grupo.
- Toda mensagem vai assinada com a chave de quem mandou; assinatura errada é
  descartada.
- O iroh cifra tudo de ponta a ponta e o WebRTC cifra a voz. Os servidores de
  reserva do iroh e o STUN veem o IP, mas não o conteúdo.
- Se o código vazar: crie um grupo novo em Ajustes › Grupo e passe o código novo
  pra galera (ADR 0010).

## Riscos conhecidos

- Sem TURN, a voz pode não conectar em rede muito fechada (internet de
  celular, CGNAT). A saída futura é passar a mídia pelo iroh.
- Na malha, cada PC envia o próprio áudio e vídeo pra todos os outros. Com
  mais de 3 câmeras, cada uma cai pra 640×360 (ADR 0004).
