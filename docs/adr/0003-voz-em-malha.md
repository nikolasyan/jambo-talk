# ADR 0003 — Voz em malha pelo WebRTC

**Estado:** substituída pela 0018 na v0.2.0 · Sprint 1. A malha continua; o WebRTC, não.

## Contexto

Grupo de até 6 pessoas, sem servidor de mídia.

## Decisão

- Cada pessoa no canal abre uma conexão WebRTC com cada outra (malha).
- A negociação usa o padrão de **negociação perfeita**: os dois lados podem
  oferecer ao mesmo tempo, e o lado "educado" (o de id maior) cede.
- Ceder só vale antes da primeira resposta. Com a conexão de pé, desfazer a
  própria oferta faz o Chromium parar de entregar o som ou a imagem que já
  chegava, embora os contadores do WebRTC sigam normais (visto em 19/12/2026 com
  duas pontas no mesmo PC). Nesse caso os dois lados recomeçam a conexão, com um
  corte de cerca de meio segundo.
- Candidatos que chegam antes da descrição ficam guardados até ela chegar,
  porque o gossip não garante ordem.
- A presença decide quem entra na chamada, mas não derruba voz que está de pé. Os
  anúncios vão pelo gossip, que pode falhar com a conexão direta funcionando. Quem
  aparece offline fica no canal até a voz passar 5 s fora do ar; quem anuncia que
  saiu ou trocou de canal sai na hora.
- Só a lista do canal abre conexão. Sinal de quem ainda não está nela espera até
  15 s, porque ele pode chegar antes da presença.
- Oferta que vem de outra conexão da mesma pessoa (ela saiu e voltou) abre uma nova
  aqui também, na hora. As mensagens levam `to`, a conexão de que falam, e o que fala
  de uma conexão morta é ignorado: o gossip não garante ordem. A v0.1.1 ignora o campo.
- STUN públicos (Google e Cloudflare) pra descobrir o endereço público. Sem
  TURN na v1.

## Consequências

- Nenhum servidor de mídia, e a voz vai pelo caminho mais curto.
- Cada PC envia o próprio áudio pra todos os outros: com 6 pessoas, 5 envios.
  Pra voz é pouco; com vídeo, a resolução vai precisar cair (Sprint 3).
- Em rede muito fechada a conexão pode falhar. Plano B: passar a mídia por
  dentro do iroh, que tem servidores de reserva.
