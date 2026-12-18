# Arquitetura

O front cuida das telas e de todo o áudio, com o WebRTC da webview. O Rust
cuida da identidade, de achar os amigos e de apresentar um PC ao outro.
Nenhum servidor nosso entra no caminho.

```
┌────────────── Front · webview ──────────────┐      ┌──────────── Rust ────────────┐
│ screens/      Entrar, Canais                │      │ src-tauri   comandos/eventos │
│ stores/       perfil, grupo, chamada        │◄────►│ jambo-core                   │
│ rtc/          malha WebRTC, microfone       │      │   identity  chave do iroh    │
│ api/          única ponte com o Rust        │      │   presence  quem está onde   │
└──────────────────────┬──────────────────────┘      │   wire      msgs assinadas   │
                       │ voz direta (WebRTC)         │   node      iroh + gossip    │
                       ▼                             └──────────────┬───────────────┘
                 PCs dos amigos ◄──────── iroh-gossip + DHT ────────┘
```

## Como uma chamada começa

1. O app abre e o Rust liga um endpoint do iroh com a chave do PC.
2. O Rust entra no tópico do grupo e procura os outros na DHT do BitTorrent,
   usando o código do grupo. Ninguém precisa estar online antes.
3. A cada 5 segundos, cada PC anuncia canal e microfone; a cada 30 segundos,
   e sempre que chega alguém novo, manda também nome e foto.
4. O front recebe a lista pelo evento `presence_updated` e desenha os canais.
5. Ao entrar num canal, o front abre uma conexão WebRTC com cada pessoa que
   está nele (malha), usando a negociação perfeita.
6. Oferta, resposta e candidatos do WebRTC vão pelo comando `signal_send` e
   chegam do outro lado pelo evento `signal_received`, passando pelo gossip.
7. Conectado, o áudio vai direto entre os PCs, sem passar pelo Rust.

## Núcleo em Rust (`crates/jambo-core`)

| Módulo | Responsabilidade |
| --- | --- |
| `config` | Código e nome do grupo, canais, tempos e servidores STUN |
| `identity` | Cria a chave do iroh na primeira vez e guarda em `identity.key` |
| `store` | `profile.json` e `members.json`, com gravação atômica |
| `wire` | Formato das mensagens (postcard) e assinatura de cada uma |
| `presence` | Lógica pura de quem está online, testada sem rede |
| `node` | Liga tudo à rede e emite `CoreEvent` |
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
| `channel_join` | Comando | Canal |
| `channel_leave` | Comando | Nada |
| `media_state_set` | Comando | Microfone, câmera, tela |
| `signal_send` | Comando | Para quem e a mensagem do WebRTC |
| `presence_updated` | Evento | Lista de membros, você primeiro |
| `signal_received` | Evento | De quem e a mensagem do WebRTC |
| `net_status` | Evento | `starting`, `searching` ou `connected` |

## Segurança e IP

- Na conexão direta, cada amigo enxerga o IP público dos outros. Entre amigos
  é aceitável; o app não serve pra conversar com desconhecidos.
- Os registros na DHT são cifrados com o código do grupo: sem o código,
  ninguém acha o grupo.
- Toda mensagem vai assinada com a chave de quem mandou; assinatura errada é
  descartada.
- O iroh cifra tudo de ponta a ponta e o WebRTC cifra a voz. Os servidores de
  reserva do iroh e o STUN veem o IP, mas não o conteúdo.
- Se o código vazar: troque o secret e lance uma versão nova.

## Riscos conhecidos

- Sem TURN, a voz pode não conectar em rede muito fechada (internet de
  celular, CGNAT). A saída futura é passar a mídia pelo iroh.
- Na malha, cada PC envia o próprio áudio pra todos os outros. Com 6 pessoas
  é tranquilo; com vídeo, a resolução vai precisar cair.
