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
- [x] Tela e câmera juntas
- [x] Sair do canal desliga microfone e tela (a câmera, falta conferir)
- [x] Fechar no X e voltar pelo ícone
- [x] Trocar de rede no meio da chamada, compartilhando: do 4G pro Wi-Fi (11h18, passou a falar pela
  rede de casa, 2 ms) e de volta pro 4G (11h19). Deu uma travadinha e seguiu estável

**Números no notebook, vendo a tela do computador pelo 4G:** 30 quadros por segundo e, com o jogo, 60 em
1920x810 (5,8 Mbps). Nenhuma perda nem trava nas medidas, 3 a 9% de processador e 200 a 255 MB de
memória. O primeiro minuto passou pelo servidor de reserva (283 ms de ida e volta); depois virou
direto (38 ms).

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

### 4 e 5. O app de teste se passava pelo instalado
- **Agora:** mostra uma versão própria (`0.2.0-teste.data.commit`), não procura atualização e usa sempre
  a pasta `dados` ao lado dele, mesmo aberto direto. Cada pasta tem a sua trava: a nova não abre a antiga.
- **Cuidado ao publicar:** `JAMBO_TESTE` nunca pode estar definida no instalador de verdade.
- **Teste:** `testes/primeira-chamada/conferir-dados.ps1`, que o `montar.sh` roda sozinho.

### 6. O registro vinha cheio de código da placa de vídeo
- `wgpu_hal` e `naga` só registram avisos e erros. Cada linha de `desempenho` diz o pico da voz
  (`voicePeakDb`) e quantos segundos cada um falou (`speechSecs`) desde a linha anterior.

### 11. O aviso "menos qualidade" repetia demais
- **Causa:** qualquer corte de taxa por 5 s disparava, mesmo com a imagem inteira.
- **Agora:** só com perda que se nota, somando 20 s, e se está ruim naquele momento. A ligação que cai e
  volta congela a conta em vez de zerar. Todo 480p de mais de 30 s que ninguém escolheu tem motivo.

### 16. Som quando acaba a tela que a pessoa estava vendo
- Três notas curtas descendo, 1 s depois de a tela acabar. O som de saída do canal ganha dele: nunca tocam
  juntos. Com o Jambo escondido há mais de 30 s, não toca. **Falta ouvir:** ninguém ouviu ainda.

### 10. A memória crescia na chamada, e compartilhar a tela pesava
- **Crescia:** o driver DirectX 12 da Intel perde uns 100 bytes a cada gravação na placa, e o app regravava
  a tela inteira 10 vezes por segundo. Agora só grava o que mudou: em um minuto ligado e sem vídeo,
  81,0 → 80,8 MB (antes, 79,6 → 85,9).
- **Pesava:** cada versão da imagem montava um conversor de uns 40 MB no driver. Agora todas dividem um:
  uns 70 MB a menos com as duas versões no ar, com a imagem idêntica.
- **Sobra:** cada quadro de vídeo recebido ainda faz 2 gravações, uns 0,35 a 0,6 MB por minuto.
- **Achado no caminho:** abrir o D3D11 no mesmo instante em que a janela abre o D3D12 derruba o app dentro
  do driver da Intel (7 vezes em 8, num programa de prova). Agora a placa do vídeo espera a janela.
- **Falta conferir:** uma chamada longa no notebook, e placas NVIDIA e AMD.
- **Teste:** `redesenhar_igual_nao_grava_nada_na_placa`, `todos_dividem_o_mesmo_conversor_da_placa` e
  `a_placa_so_abre_depois_da_janela`.

### 3. Conexões recusadas por "authentication failed"
- **Causa:** não era ninguém tentando entrar. Eram respostas atrasadas dos servidores de reserva, que o iroh
  tomava por ligações novas. Não atrapalhavam a voz; agora são descartadas na entrada e só contadas.

### 15. O começo da chamada podia ficar preso no servidor de reserva
- **Causa:** se o caminho direto falha, o iroh só tenta de novo de minuto em minuto. Agora o app procura
  sozinho, sem parar, e cada vez espera mais (ADR 0027). Uma pessoa por vez: todas juntas atrasavam a voz em meio
  segundo com 8 PCs na reserva; assim fica em cerca de 0,1 s.
- **Não sabemos:** por que as primeiras tentativas falham no 4G. Na próxima chamada, olhar "por onde passa
  a conversa" e "procurei o caminho direto" no registro **dos dois PCs**.

### 17. Tela quase parada presa em 480p, com internet sobrando
- **Causa:** a medida da banda só sobe com uso. Uma tela parada usa pouco, e a medida baixa virava teto.
  Trocar de endereço também apagava a medida.
- **Agora:** a medida diz quando é só um piso (`upFloor` no registro), e o app experimenta subir até aparecer
  fila, perda ou atraso.
- **Teste:** `tela_quase_parada_com_internet_boa_fica_inteira_e_sem_aviso` e
  `internet_ruim_de_verdade_segue_avisando_uma_vez`.

### 18. A voz atrasava numa queda brusca de internet
- **Causa:** pra tela parada acordar depressa, a medida da banda crescia 4 vezes por segundo e enchia o
  caminho. Numa queda de 10 pra 1 Mbps, a voz chegava a atrasar 1,1 s. De volta a 1,6 por segundo, o pior
  ficou entre 0,3 e 0,5 s. A tela parada leva uns 3 s pra ficar nítida, e não 1.
- **Junto:** quadros largados com pouca coisa chegando não são mais perdoados por mais de 1,5 s. Num Wi-Fi que
  perde pacotes, o app insistia na qualidade cheia e a imagem engasgava. Só provado em simulação.
- **Junto:** trocar de rede mede a fila do zero, mesmo com o amigo no mesmo endereço.
- **Teste:** `a_internet_piora_muito_e_a_voz_continua` e `caminho_que_perde_pacotes_nao_e_chamado_de_livre`.

### 9. Tecla de falar no mouse podia ficar muda
- O Windows pode soltar o gancho do mouse sem avisar se o PC engasgar.
- Agora o app confere o botão 10 vezes por segundo. Se o gancho perdeu um aperto, ele abre o microfone em até uns
  200 ms e põe outro gancho no lugar. Trocar a tecla também não falha mais depois disso.
- Provado só com testes: ninguém viu o Windows soltar o gancho num uso de verdade.
- O outro risco, um programa aberto como administrador na frente, foi testado em 24/12 e funcionou.
- **Onde:** `crates/jambo-pc/src/keys.rs`.

### 19. O app caiu e não conseguiu se abrir de novo
- Em 24/12, às 15h39, o Windows ficou sem recursos (erro 1450). O app caiu, tentou abrir outro no mesmo segundo, foi
  recusado e desistiu, com um texto que não dizia o motivo.
- Agora ele tenta 4 vezes, em 7 segundos, depois de soltar microfone, câmera e tela. Se nem assim der, a caixa conta o
  motivo do Windows e o que fazer.
- **Onde:** `crates/jambo-talk/src/comeback.rs`.

## Captura presa uma vez, no teste (25/12/2026)

- **O quê:** `jambo-video/tests/janela.rs` travou 1 vez em cerca de 190, com o processador lotado de propósito, depois
  de a janela mudar de tamanho. Não se repetiu em 90 rodadas marcadas nem em 150 reaberturas seguidas com miniaturas.
- **O que se sabe:** parou esperando o Windows, sem gastar processador. A etapa exata não foi vista.
- **No app:** a captura roda numa thread só dela, então a voz e as telas seguem; a transmissão ficaria congelada até a
  pessoa parar e compartilhar de novo.
- **Falta:** se acontecer numa chamada, o "Exportar diagnóstico" de quem compartilhava.
