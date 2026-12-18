# ADR 0007 — Reconexão sozinha e diagnóstico de conexão

**Estado:** aceita · ajustes do primeiro teste

## Contexto

No primeiro teste o app ficou procurando a galera sem dizer por quê. Não dava
pra saber se era a rede, a DHT ou só que ninguém mais estava online.

## Decisão

- O nó tem um laço que entra no tópico do grupo e, se o tópico cair, entra
  de novo, esperando de 5 s a 60 s entre as tentativas. O front recebe a
  contagem regressiva e o estado `offline`.
- Enquanto ninguém responde, o nó também tenta, a cada 20 s, falar direto com
  quem já apareceu antes, pelo id salvo no disco. O iroh acha o endereço pelo
  próprio sistema de descoberta, sem a DHT.
- O núcleo testa o servidor de reserva do iroh (`Endpoint::online`) e a DHT,
  com um cliente `mainline` à parte, e manda tudo no `NetReport`.
- O front testa o STUN do WebRTC e o microfone.
- A tela de diagnóstico junta os seis testes, abre depois da tela de entrada
  e pelo status na barra de canais, e diz o que fazer em cada falha.

## Consequências

- Mais um cliente da DHT abre por alguns segundos a cada teste.
- "Procurando a galera" sem erro deixa claro que pode ser só ninguém online.
