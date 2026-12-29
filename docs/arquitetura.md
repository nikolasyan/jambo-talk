# Arquitetura

O Jambo Talk é um programa só, em Rust. Os PCs se acham e conversam direto, e nenhum servidor nosso entra no
caminho. O porquê está no ADR 0018.

## As partes

| Crate | Faz | Não conhece |
| --- | --- | --- |
| `jambo-core` | Identidade, grupo, canais, presença e o transporte da voz e do vídeo, pelo iroh | Aparelhos, telas |
| `jambo-media` | Aparelhos de som, tratamento da voz, mistura e som da tela | Rede, telas |
| `jambo-video` | Captura da tela e da câmera, compressão e descompressão | Rede, telas |
| `jambo-app` | Regras da chamada e da interface: quem está aqui, quem assiste, mudo, avisos, ajustes | Desenho, aparelhos |
| `jambo-ui` | Desenha o que o `jambo-app` diz e repassa os cliques | Rede, aparelhos |
| `jambo-pc` | O que é do Windows: tecla de falar, bandeja, atualização, registros, diagnóstico | Regras |
| `jambo-talk` | O programa final: junta as partes | Regras |

O `jambo-app` recebe ações (cliques) e eventos (o que aconteceu) e responde com efeitos (o que fazer). Ele não
faz nada sozinho, e por isso é testado inteiro sem rede nem som. Quem cumpre os efeitos é o `jambo-talk`.

## Como uma chamada começa

1. O app liga um endpoint do iroh com a chave do PC.
2. Entra no tópico do grupo e procura os outros na DHT do BitTorrent, usando o código do grupo. Ninguém precisa
   estar online antes.
3. A cada 5 segundos, cada PC anuncia canal, microfone, câmera, tela e uma marca do nome e da foto: quem tem
   outra pede o perfil (ADR 0020). A cada 30 segundos, e sempre que chega alguém novo, manda também a sua cópia
   do nome do grupo e dos canais, que cada PC funde com a dele.
4. Ao entrar num canal, o app abre uma conexão com cada pessoa que está nele. Se a direta não fecha, ela passa
   pelo servidor de reserva do iroh, e os dois lados se revezam procurando o caminho direto (ADR 0027),
   inclusive por uma porta nova só pra aquela pessoa (ADR 0029).
   O registro diz que rede cada PC tem e se as batidas chegaram (ADR 0028).
5. A voz vai primeiro; o vídeo usa a banda que sobra, medida o tempo todo.
6. Banner, GIF e sons do grupo vão em pedaços, devagar, só pra quem ainda não tem (ADR 0017).

## Núcleo (`crates/jambo-core`)

| Módulo | Responsabilidade |
| --- | --- |
| `config` | Código e nome inicial do grupo, limites e tempos |
| `channels` | Nome do grupo e canais, com "última escrita vence" por campo |
| `identity` | Cria a chave do iroh na primeira vez e guarda em `identity.key` |
| `store` | `profile.json`, `members.json`, `group.json`, `groups.json` e `sounds.json` |
| `neighbors` | Quem está conectado direto e o que fazer com cada evento da rede |
| `error` | Os erros do núcleo, já com o texto que a tela mostra |
| `files` | Leitura e gravação que insistem, gravam de forma atômica e guardam o arquivo estragado |
| `flood` | Ignora quem manda mensagens demais, até parar |
| `names` | Limite e limpeza dos nomes que vêm da pessoa ou da rede |
| `wire` | Formato das mensagens (postcard) e assinatura de cada uma |
| `parts` | O que é grande, em pedaços: banner, GIF e sons |
| `sounds`, `motion` | Os sons do grupo e a foto que se mexe |
| `presence` | Lógica pura de quem está online, testada sem rede |
| `clock` | Confere a hora do PC por SNTP e percebe quando ela é acertada |
| `node` | Liga tudo à rede e emite `CoreEvent` |
| `media` | Voz, câmera e tela direto entre os PCs do mesmo canal |
| `privacy` | Esconde IPs, o nome do usuário e o código do grupo no que sai do PC |

As mensagens entre os PCs usam postcard, que não tem nome de campo: mudar um campo de uma mensagem que já existe
quebra a conversa com quem ainda não atualizou. Coisa nova vai numa mensagem nova.

## Erros

Nada falha em silêncio (ADR 0016). O texto de cada problema, com o motivo e o que fazer, fica em
`crates/jambo-app/src/problems.rs`.

## Segurança e IP

- Na conexão direta, cada amigo enxerga o IP público dos outros. Entre amigos é aceitável; o app não serve pra
  conversar com desconhecidos.
- Os registros na DHT são cifrados com o código do grupo: sem o código, ninguém acha o grupo.
- Toda mensagem vai assinada com a chave de quem mandou; assinatura errada é descartada.
- O iroh cifra tudo de ponta a ponta. Os servidores de reserva veem o IP, mas não o conteúdo.
- Se o código vazar: crie um grupo novo em Ajustes › Grupo e passe o código novo pra galera (ADR 0010).

## Riscos conhecidos

- Na malha, cada PC envia o próprio áudio e vídeo pra todos os outros. Com mais de 3 câmeras, a qualidade delas
  cai (ADR 0004).
- Pelo servidor de reserva a conversa funciona com mais atraso.
