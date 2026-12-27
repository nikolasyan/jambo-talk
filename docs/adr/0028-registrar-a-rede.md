# ADR 0028 — O registro diz que rede cada PC tem

**Estado:** aceita · ainda não lançada.

## Contexto

Dois amigos ficam no servidor de reserva, e o conserto da 0.2.6 não resolveu (ADR 0027). Aquela causa foi suposta: os
registros só diziam que a procura não achou. Não dava pra saber de quem é o problema nem se algum pacote passou.

## Decisão

- **A rede deste PC**, no resumo do diagnóstico (`surroundings`) e no registro ("a rede deste PC") sempre que muda: o
  que o roteador faz com a porta, IPv6, VPN, e se ele abriu porta a pedido. Vem do `net_report` do iroh, que ele já
  mede.
- **As placas de rede ligadas**, no resumo: modelo, tipo e se têm IPv4 e IPv6 de internet. A VPN aparece aí.
- **O resultado de cada batida** ("bati direto"), nas procuras combinadas. Cada lado bate no endereço do outro por 6 s e
  registra se ele atendeu, em IPv4 e em IPv6, e se algo chegou dele, pela porta combinada ou por outra.
- **O que o iroh ofereceu em cada procura** (`iroh::_events::qnt`), pra contar os candidatos.
- **Nenhum endereço sai do PC.** O que é nosso só registra tipos e contagens. O do iroh traz os endereços, que o
  `redact` troca por `•••` ao exportar.

## Como ler

| No registro | O que quer dizer |
|---|---|
| `roteador=ChangesPort` | Uma porta pra cada destino. Se o outro roteador é fechado, não vão direto por IPv4. |
| `roteador=KeepsPort` dos dois lados | Deviam conseguir. Se ninguém atende, algo barra: firewall, provedor ou roteador. |
| `endereco_do_pc=Shared` | O provedor divide o endereço entre clientes, ou é o Tailscale. |
| `ipv6=0` num lado só | O IPv6 não ajuda. Ligar no roteador desse lado pode resolver. |
| `ipv4_atendeu=Some(true)` e segue na reserva | O caminho existe: o defeito é do app ou do iroh. |
| `chegou_dela=OtherPort` | O roteador dela mudou de porta ao falar com este PC. |
| `chegou_dela=Nothing` dos dois lados | Nada passou, em nenhum sentido. |

## Consequências

- O `net_report` é marcado como instável no iroh: a versão fica presa em `~1.7.0`.
- A batida a pedido passou de 3 para 6 s, porque a de 3 s não tinha tempo de voltar. Quem procura também bate.
- Quem procura só sabe os endereços do outro depois do primeiro pedido dele. A primeira prova dos dois lados sai em uns
  3 minutos de conversa pelo servidor de reserva.
- Não dá pra ver daqui se o provedor divide o endereço quando há um roteador de casa no meio.
- Um roteador que só deixa entrar a porta combinada esconde o `OtherPort`: aparece `Nothing`.
- A prova completa precisa dos dois lados com esta versão. Com a 0.2.6 do outro, ele só bate por 3 s e não registra.
