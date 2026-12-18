# ADR 0002 — Achar os amigos sem servidor

**Estado:** aceita · Sprint 1

## Contexto

O app precisa mostrar quem está online e em qual canal, mesmo quando o dono
do grupo está com o PC desligado, sem ninguém hospedar nada e sem instalar
outro programa.

## Decisão

- Cada PC tem uma chave do **iroh**, que é a identidade dele.
- Todos entram no mesmo tópico do **iroh-gossip**, derivado do código do grupo.
- Pra se acharem pela primeira vez, usam o **distributed-topic-tracker**, que
  publica e lê registros cifrados na DHT pública do BitTorrent. Só quem tem o
  código do grupo decifra os registros.
- Presença, perfil e sinalização do WebRTC viajam pelo gossip, em mensagens
  assinadas com a chave de quem mandou.
- Quando a conexão direta falha, o iroh usa os servidores de reserva públicos
  da n0, que só repassam pacotes cifrados.

## Consequências

- Nenhum servidor nosso, nenhum custo, e ninguém precisa ficar ligado.
- Achar o grupo leva alguns segundos depois de abrir o app, por causa da DHT.
- A sinalização passa por todos do grupo (só o destinatário usa). Num grupo de
  6 isso custa pouco; se crescer, vale abrir uma conexão direta do iroh só pra
  ela.
- Dependemos de duas peças novas (iroh 1.x e o tracker 0.3). Se o tracker der
  problema, a saída é trocar o código do grupo por um convite com o endereço
  de um membro.

## Alternativas descartadas

- **Servidor no PC de alguém + Tailscale:** se esse PC desligar, ninguém conversa.
- **Supabase:** serviço externo a mais, e o plano grátis pausa sem uso.
- **Tailscale ou Hamachi à parte:** exige instalar outro programa.
- **Hyperswarm:** é de Node; o iroh faz o mesmo em Rust.
