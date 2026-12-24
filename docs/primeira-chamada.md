# O que a primeira chamada de verdade mostrou

24/12/2026, computador em casa e notebook no 4G, com o pacote de `testes/primeira-chamada`. Lista viva: o
que aparecer na chamada entra aqui e só sai quando for consertado e testado.

## Já conferido

- [x] Um ouve o outro, sem atraso e sem eco
- [x] Mudo cala na hora, e volta
- [x] A tela aparece, com o som dela (janela e tela inteira)
- [x] O volume da tela sobe e desce
- [ ] A câmera aparece no outro PC (falhou nos dois; ver o item 7)
- [x] Sem ouvir a própria voz no som da tela, em dois testes. Ressalva: nos registros do notebook, o
  microfone dele nunca ficou ligado mais de 20 s seguidos com a tela no ar
- [x] O notebook compartilhando a tela (5 minutos, até 1920x1080 a 30 quadros por segundo)
- [x] Tecla de falar com um jogo aberto, por um botão do mouse, com a tela no ar
- [ ] Tela e câmera juntas
- [x] Sair do canal desliga microfone e tela (a câmera, só com o pacote novo)
- [x] Fechar no X e voltar pelo ícone
- [x] Trocar de rede no meio da chamada, compartilhando: do 4G pro Wi-Fi (11h18, passou a falar pela
  rede de casa, 2 ms) e de volta pro 4G (11h19). Deu uma travadinha e seguiu estável

**Números no notebook, vendo a tela do computador pelo 4G:** 30 quadros por segundo e, com o jogo, 60 em
1920x810 (5,8 Mbps). Nenhuma perda nem trava nas medidas, 3 a 9% de processador e 200 a 255 MB de
memória. O primeiro minuto passou pelo servidor de reserva (283 ms de ida e volta); depois virou
direto (38 ms).

## Pra consertar

### 1. O erro vermelho da lista telefônica (DHT) assusta à toa
- **O que houve:** no notebook, "Lista telefônica (DHT)" apareceu em vermelho logo ao abrir, e
  pareceu que não daria pra conectar. Os dois PCs se conectaram normalmente.
- **Pedido:** virar um aviso amarelo, não um erro.
- **Como deve ficar:** amarelo enquanto houver outro caminho (servidor de reserva respondendo),
  dizendo que ainda dá pra conectar. Com o grupo já conectado, não pede atenção nenhuma. Vermelho só
  quando nada de fora responde. O resumo do diagnóstico ("Uma coisa precisa de atenção") e o aviso
  "Esta rede está barrando a busca do grupo" seguem a mesma regra.
- **Onde:** `StepState`, `steps`, `summary` e `active` em `crates/jambo-app/src/net.rs`; as cores em
  `crates/jambo-ui/src/screens/start.rs`.

### 2. O teste da DHT parece dar alarme falso
- **O que houve:** no notebook (4G) deu falha com 0 computadores, às 10h37 e 10h43. Mesmo assim ele e o
  computador, que nunca tinham se visto, se acharam em 13 s, e a DHT é o único caminho pra isso.
- **Falta saber:** se no computador, fora do 4G, também falha. A operadora pode atrapalhar.
- **Causa:** ainda não confirmada. O registro mostra `Could not bootstrap the routing table`, da
  biblioteca `mainline` 8.0.1, nas três vezes; em duas, logo depois de ela trocar o próprio id.
- **Onde:** `check_dht` em `crates/jambo-core/src/node/checks.rs`.

### 3. Conexões recusadas por "authentication failed"
- **O que houve:** 16 recusas no notebook entre 10h38 e 10h43, com o computador conectado.
- **Causa e efeito:** desconhecidos. Descobrir quem está tentando e se isso atrapalha a voz.

### 4. O app de teste se apresenta como 0.1.3
- Não dá pra diferenciar do app instalado. A versão nova precisa de outro número.

### 5. Abrir o `jambo-teste.exe` direto usa os dados do app de verdade
- **O que houve:** no notebook, ele abriu com o perfil antigo; só pelo "Abrir o teste" começou do
  zero. O pacote precisa se proteger disso sozinho.

### 6. O registro vem cheio de código da placa de vídeo
- Mais de mil linhas de `wgpu_hal`/`naga` só pra abrir, e o que importa some no meio.
- A altura da voz é de meio segundo a cada 10 s: não serve pra dizer se alguém falou.

### 9. Tecla de falar no mouse: dois riscos ainda sem teste
- O Windows pode soltar o gancho do mouse sem avisar se o PC engasgar, e a tecla ficaria muda.
- Com um jogo aberto como administrador, a tecla pode não chegar ao app.
- **Onde:** `crates/jambo-pc/src/keys.rs`.

### 10. Compartilhar a tela usa bastante memória
- De uns 250 MB, o notebook foi pra 420 a 495 MB enquanto compartilhava. Procurar o que dá pra reduzir.

### 11. O aviso "Seu vídeo está indo com menos qualidade" repete demais
- Cinco vezes em 4 minutos, inclusive no Wi-Fi, com a tela seguindo a 30 quadros por segundo. Rever
  quando ele aparece: só se a pessoa notaria a diferença, e sem repetir a cada oscilação.

## Sugestões

### 12. Lista de grupos salvos
- **Pedido:** em Ajustes › Grupo, guardar os códigos dos grupos e trocar entre eles sem digitar de novo.
- **Cuidados:** os códigos ficam só no PC da pessoa (ADR 0010) e fora do diagnóstico exportado; cada um
  com um nome, com o código escondido até pedir pra ver; confirmar antes de apagar; avisar se trocar
  de grupo no meio de uma chamada.

## Consertado, esperando nova chamada

### 7. A câmera caía logo depois de abrir, em qualquer PC
- **Causa:** `if let (Some(a), Some(b)) = (x.take(), y.take())` em `CameraSource::next` soltava a câmera
  a cada pedido de quadro, mesmo sem nada pra reabrir. Os testes liam o vídeo por baixo dessa função.
- **Teste:** `a_camera_continua_aberta_entre_um_quadro_e_outro`, que falha com o código antigo.

### 8. O volume da transmissão só no botão direito
- **Pedido:** nada de controle de volume em cima do vídeo. Fica só a marca quando a tela está sem som
  ou silenciada.

### 13. "Parar de ver" só existia com "Ver tela e câmera só quando eu clicar" ligado
- Agora aparece sempre, com o mouse no quadro. Um clique no quadro traz de volta; se a pessoa parar e
  compartilhar de novo, abre sozinho outra vez.

### 14. Expandir uma tela que já estava sendo vista tocava som
- O som agora é só de começar a ver.
