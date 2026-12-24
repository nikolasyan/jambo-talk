# O que a primeira chamada de verdade mostrou

24/12/2026, computador em casa e notebook no 4G, com o pacote de `testes/primeira-chamada`. Lista viva: o
que aparecer na chamada entra aqui e só sai quando for consertado e testado.

## Já conferido

- [x] Um ouve o outro, sem atraso e sem eco
- [x] Mudo cala na hora, e volta
- [x] A tela aparece, com o som dela (janela e tela inteira)
- [x] O volume da tela sobe e desce
- [x] A câmera aparece no outro PC (11h36, com o conserto do item 7; o notebook mandou e recebeu ao mesmo
  tempo, ainda pelo servidor de reserva)
- [x] Sem ouvir a própria voz no som da tela, em dois testes. Ressalva: nos registros do notebook, o
  microfone dele nunca ficou ligado mais de 20 s seguidos com a tela no ar
- [x] O notebook compartilhando a tela (5 minutos, até 1920x1080 a 30 quadros por segundo)
- [x] Tecla de falar com um jogo aberto, por um botão do mouse, com a tela no ar
- [x] Tecla de falar com um programa aberto como administrador
- [ ] Tela e câmera juntas
- [x] Sair do canal desliga microfone e tela (a câmera, falta conferir)
- [x] Fechar no X e voltar pelo ícone
- [x] Trocar de rede no meio da chamada, compartilhando: do 4G pro Wi-Fi (11h18, passou a falar pela
  rede de casa, 2 ms) e de volta pro 4G (11h19). Deu uma travadinha e seguiu estável

**Números no notebook, vendo a tela do computador pelo 4G:** 30 quadros por segundo e, com o jogo, 60 em
1920x810 (5,8 Mbps). Nenhuma perda nem trava nas medidas, 3 a 9% de processador e 200 a 255 MB de
memória. O primeiro minuto passou pelo servidor de reserva (283 ms de ida e volta); depois virou
direto (38 ms).

## Pra consertar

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

### 9. Tecla de falar no mouse: um risco ainda sem teste
- O Windows pode soltar o gancho do mouse sem avisar se o PC engasgar, e a tecla ficaria muda.
- O outro risco, um programa aberto como administrador na frente, foi testado em 24/12 e funcionou.
- **Onde:** `crates/jambo-pc/src/keys.rs`.

### 10. Compartilhar a tela usa bastante memória
- De uns 250 MB, o notebook foi pra 420 a 495 MB enquanto compartilhava. Procurar o que dá pra reduzir.
- **Também cresce aos poucos com alguém conectado:** 202 → 223 MB em 7 minutos (10h48) e 197 → 219 MB em 5
  minutos (11h38). Sozinho, compartilhando, ficou parado por 11 minutos (340 → 342 MB). Pode ser um
  vazamento: medir numa chamada longa e achar o que acumula.

### 11. O aviso "Seu vídeo está indo com menos qualidade" repete demais
- Cinco vezes em 4 minutos, inclusive no Wi-Fi, com a tela seguindo a 30 quadros por segundo. Rever
  quando ele aparece: só se a pessoa notaria a diferença, e sem repetir a cada oscilação.

### 15. O começo da chamada pode ficar preso no servidor de reserva
- **O que houve:** às 11h35 a conversa passou uns 2 minutos pelo servidor de reserva (cerca de 300 ms de ida
  e volta) até virar direta (56 ms). O registro diz que esse servidor, público, estava limitando o nosso
  envio, e a câmera recebida travou 1,3 s nesse trecho.
- **Falta saber:** por que a ligação direta demora tanto, e se dá pra segurar o vídeo até ela sair.

### 16. Som ao desligar a transmissão
- **Pedido:** tocar um som quando uma transmissão é desligada.
- **Hoje:** quem compartilha já ouve um toque curto ao desligar a própria tela (volume 0,09, igual ao do
  microfone). Quem está assistindo não ouve nada quando a tela do outro acaba.
- **Falta saber:** se é pra quem assiste, pra quem compartilha (outro som, ou mais alto) ou pros dois.
- **Onde:** `toggle_screen` e a lista de quem parou o vídeo em `crates/jambo-app/src/call.rs`; o som em
  `crates/jambo-desktop/src/tones.rs`. Segue o ajuste "Sons de interação".

## Consertado

O item 7 já foi conferido na chamada; os outros esperam a próxima.

### 1. O erro vermelho da lista telefônica (DHT) assustava à toa
- Amarelo enquanto houver outro caminho, dizendo que dá pra conectar. Com alguém do grupo conectado, a
  lista telefônica nem pede atenção. Vermelho só quando nada de fora responde. Vale também pro servidor
  de reserva, pro resumo e pro aviso no topo.
- **Teste:** `vermelho_so_quando_nada_de_fora_responde`.

### 2. Os testes de rede davam falha e nunca olhavam de novo
- **DHT:** o app olhava a lista uma vez só, e ela esvazia por um instante quando a `mainline` troca o
  próprio id. Agora ele olha até haver alguém. No mesmo 4G, respondeu nas 4 tentativas, em 2 a 24 s.
- **Servidor de reserva:** falhou às 11h34min53 e conectou 17 s depois, mas a tela seguiu acusando a
  falha. Agora os dois testes se repetem sozinhos até passar.
- **Teste:** `a_lista_vazia_por_um_instante_nao_e_falha` e, com internet, `a_dht_de_verdade_responde_nesta_rede`.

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

### 12. Lista de grupos salvos
- **Pedido:** guardar os códigos dos grupos e trocar entre eles sem digitar de novo.
- Em Ajustes › Grupo, "Seus outros grupos" se enche sozinha: ao trocar, o grupo de antes fica guardado com
  os canais e os membros, e voltar pra ele traz tudo de volta. Antes os canais eram esquecidos.
- O código fica escondido até pedir pra ver, só neste PC, e todos os guardados saem do diagnóstico
  exportado. Apagar pede confirmação; entrar no meio de uma chamada também.
- **Teste:** `voltar_pra_um_grupo_guardado_traz_os_canais_dele` e
  `na_lista_de_grupos_apagar_e_sair_da_chamada_pedem_confirmacao`.
