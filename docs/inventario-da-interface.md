# Inventário da interface

Tudo o que o Jambo Talk 0.1.3 faz do ponto de vista de quem usa, pra conferir item a item que nada se perde
na troca pra Rust (`docs/rust-total.md`). As regras novas ficam em `crates/jambo-app`.

A última coluna diz como cada item está:

- **nome de um teste**: a regra existe no `jambo-app` e esse teste passa.
- **regra**: existe no `jambo-app`, sem teste próprio.
- **interface**: é desenho, teclado ou mouse. Falta fazer nas telas novas.
- **mídia**: é do `jambo-media`, do `jambo-video` ou do `jambo-core`.
- **programa**: é do programa final (lista em "O programa final").
- **sai**: deixa de fazer sentido sem navegador.

O código antigo saiu do projeto na v0.2.0 e continua na tag `v0.1.3`. Lá, os caminhos começam em `src/` (telas) ou `src-tauri/src/`. `comp/` é `src/lib/components/`, `stores/` é
`src/lib/stores/` e `rtc/` é `src/lib/rtc/`.

## Abrir o app

| O quê | Origem | Como está |
| --- | --- | --- |
| Abrindo: marca e a Terra girando, "Conectando…" | `App.svelte` | interface |
| Qual tela abre: erro, entrada, diagnóstico ou canais | `App.svelte` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |
| A rede do app para no meio da chamada: cala, fecha tudo e sai, com "Tentar de novo" e "Fechar" | novo | `nucleo_que_para_na_chamada_cala_fecha_tudo_e_deixa_tentar_de_novo` |
| Comando que o núcleo não responde em 20 s vira aviso | novo | `nucleo_que_nao_responde_a_entrada_avisa_e_da_pra_tentar_de_novo` |
| "O Jambo Talk não conseguiu abrir", com o motivo, o que fazer e Exportar diagnóstico | `App.svelte`, `state.rs` | `o_nucleo_que_nao_liga_mostra_o_motivo_e_ainda_procura_atualizacao` |
| Rede que não liga em 15 s vira erro com o que fazer | `state.rs` | `nucleo_que_demora_vira_erro_com_o_que_fazer_e_se_ligar_depois_segue` |
| Até 3 tentativas de ligar a rede, com 3 s entre elas | `lib.rs` | programa |
| Problemas de antes de a tela existir aparecem quando ela abre (arquivo estragado, queda, sem log) | `problems.rs`, `App.svelte` | regra |
| Faixa "A versão X do Jambo Talk chegou.", com "Reiniciar agora" | `comp/UpdateBanner.svelte` | `clicar_no_meio_da_procura_nao_baixa_duas_vezes_e_responde_a_quem_clicou` |

## Tela de entrada

| O quê | Origem | Como está |
| --- | --- | --- |
| Foto: clicar e escolher uma imagem, com prévia | `screens/Entrar.svelte` | interface |
| Foto recortada no centro, 128 × 128, JPEG 82% | `lib/image.ts` | interface (precisa de biblioteca de imagem) |
| "Não consegui abrir essa imagem. Tenta outra?" | `screens/Entrar.svelte` | interface |
| Nome, até 32 letras, sem espaços nas pontas | `screens/Entrar.svelte` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |
| Código do grupo, no mínimo 12 letras: antes disso o botão não funciona | `screens/Entrar.svelte`, `lib/groupCode.ts` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |
| "Criar um grupo novo" sorteia um código | `lib/groupCode.ts` | `codigo_novo_serve_pro_nucleo` |
| "Copiar" o código novo, e "Copiado!"; se falhar, diz pra usar Ctrl+C | `screens/Entrar.svelte` | interface |
| Mexer no código criado esconde o botão de copiar | `screens/Entrar.svelte` | interface |
| Quem já tinha nome mas não código encontra o nome preenchido | `screens/Entrar.svelte` | interface |
| Quem já está num grupo vê "Voltar" e o botão "Salvar" | `screens/Entrar.svelte` | interface |
| Trocar o código avisa que você sai do grupo atual | `screens/Entrar.svelte` | interface |
| Trocar de grupo sai do canal antes | `screens/Entrar.svelte` | `trocar_de_grupo_sai_do_canal_e_o_mesmo_codigo_nao` |
| Primeira vez ou grupo novo: abre o diagnóstico; senão, os canais | `screens/Entrar.svelte` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |
| "Entrando…" enquanto salva, e o motivo se falhar | `screens/Entrar.svelte` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |

## Diagnóstico de conexão

| O quê | Origem | Como está |
| --- | --- | --- |
| Título com o resumo ("Tudo certo pra conversar", "2 coisas precisam de atenção"…) | `screens/Diagnostico.svelte` | `diagnostico_diz_o_que_falhou_e_o_resumo_conta` |
| Internet, Relógio do Windows, Servidor de reserva, Lista telefônica (DHT) e Grupo, com detalhe e dica | `lib/netText.ts` | `diagnostico_diz_o_que_falhou_e_o_resumo_conta` |
| Botão "Abrir Data e hora" se o relógio está errado | `lib/netText.ts` | `diagnostico_diz_o_que_falhou_e_o_resumo_conta` |
| Etapa "Voz (STUN)" | `rtc/checks.ts` | sai: a voz usa a mesma conexão do grupo |
| Etapa Microfone: abre, diz o nome e fecha | `rtc/checks.ts` | `o_diagnostico_confere_o_microfone_e_fecha_ele` |
| Microfone bloqueado: botão "Abrir a privacidade do microfone" | `screens/Diagnostico.svelte` | `o_diagnostico_confere_o_microfone_e_fecha_ele` |
| "Testar de novo" refaz tudo; se a rede não responder, avisa | `screens/Diagnostico.svelte` | regra |
| "Ir pros canais" | `screens/Diagnostico.svelte` | `primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais` |

## Avisos de conexão com o grupo

Um por vez, o que mais explica o resto. Fechado, só volta se sumir e aparecer de novo.

| O quê | Origem | Como está |
| --- | --- | --- |
| Este PC está sem internet | `lib/netText.ts` | `um_aviso_por_vez_o_que_mais_explica_o_resto` |
| O relógio deste PC está adiantado ou atrasado | `lib/netText.ts` | `um_aviso_por_vez_o_que_mais_explica_o_resto` |
| Nada de fora respondeu | `lib/netText.ts` | `um_aviso_por_vez_o_que_mais_explica_o_resto` |
| A conexão com o grupo caiu, com a contagem pra tentar de novo | `lib/netText.ts` | `um_aviso_por_vez_o_que_mais_explica_o_resto` |
| Pode demorar mais pra achar a galera (era "Esta rede está barrando a busca do grupo"; amarelo desde 24/12/2026) | `lib/netText.ts` | `vermelho_so_quando_nada_de_fora_responde` |
| Ainda não achei ninguém, depois de 60 s | `stores/group.svelte.ts` | `procurar_muito_tempo_sem_achar_ninguem_avisa_com_calma` |
| Botões: Abrir Data e hora, Tentar de novo, Ver detalhes | `comp/Notices.svelte` | regra |
| A internet do PC voltou: procura na hora | `stores/group.svelte.ts` | `a_internet_voltou_procura_na_hora` |

## Barra da esquerda

| O quê | Origem | Como está |
| --- | --- | --- |
| Marca. Num canal, com jambos ligados, a fruta abre a cesta | `comp/Sidebar.svelte` | regra |
| Nome do grupo; clicar renomeia pra todos | `comp/Sidebar.svelte` | regra |
| Estado da rede com bolinha de cor e "N de M online"; clicar abre o diagnóstico | `comp/Sidebar.svelte` | regra |
| "Sem conexão · tentando em Xs" | `comp/Sidebar.svelte` | regra |
| Canais com quantas pessoas; o escolhido fica marcado | `comp/Sidebar.svelte` | `canal_criado_fica_escolhido_e_clicar_no_nome_entra_se_a_pessoa_quiser` |
| Clicar no canal mostra ele e, com a opção ligada, já entra | `comp/Sidebar.svelte` | `canal_criado_fica_escolhido_e_clicar_no_nome_entra_se_a_pessoa_quiser` |
| Clique duplo no canal sempre entra | `comp/Sidebar.svelte` | interface (manda `Action::Join`) |
| Quem está em cada canal: foto, borda de quem fala, AO VIVO, câmera, microfone desligado | `comp/Sidebar.svelte` | interface |
| Botão direito numa pessoa: volume dela (em você, nada) | `comp/Sidebar.svelte` | interface |
| Criar canal, que fica escolhido em seguida | `comp/Sidebar.svelte` | `canal_criado_fica_escolhido_e_clicar_no_nome_entra_se_a_pessoa_quiser` |
| Renomear e apagar canal. Apagar pede "Apagar mesmo"; o Geral não tem o botão | `comp/Sidebar.svelte`, `comp/NameDialog.svelte` | interface |
| Nome até 32 letras, "Muda pra todo mundo do grupo.", erro na janelinha | `comp/NameDialog.svelte` | regra |
| "Voz conectada", com o canal e o grupo | `comp/Sidebar.svelte` | interface |
| Seu painel: foto, nome e estado (Online, Áudio desligado, Abrindo o microfone…, Sem microfone) | `comp/Sidebar.svelte`, `lib/micButton.ts` | regra |
| Botões de microfone, áudio e Ajustes | `comp/Sidebar.svelte` | `mudo_cala_na_hora_e_tirar_o_mudo_solta` |
| Clicar em você: trocar nome e foto, ou tirar a foto | `comp/PerfilDialog.svelte` | regra |
| Clicar em alguém: perfil com banner, foto, nome e onde está. No seu, "Editar perfil" | novo (ADR 0017) | `clicar_em_alguem_abre_o_perfil_e_esc_fecha` |
| Banner no perfil: trocar ou tirar | novo (ADR 0017) | `banner_chega_nos_amigos_fica_no_disco_e_some_quando_tirado` |
| Foto em GIF, que só se mexe enquanto a pessoa fala | novo (ADR 0017) | `a_foto_so_se_mexe_enquanto_a_pessoa_fala` |

## Coluna da direita

| O quê | Origem | Como está |
| --- | --- | --- |
| Online e Offline, com contagem, "em Geral", AO VIVO e "(você)" | `comp/MemberList.svelte` | interface |
| Canal que não existe mais aparece como "canal apagado" | `stores/group.svelte.ts` | `canal_criado_fica_escolhido_e_clicar_no_nome_entra_se_a_pessoa_quiser` |
| Esconder e mostrar a coluna; fica salvo | `stores/ui.svelte.ts` | regra |
| Botão direito: volume da pessoa | `comp/MemberList.svelte` | interface |
| Cesta de jambos no pé, só num canal | `comp/MemberList.svelte` | interface |

## Canal antes de entrar

| O quê | Origem | Como está |
| --- | --- | --- |
| Até 6 fotos e "Ana e Bia estão no Geral", ou "Ninguém no Geral ainda" | `comp/ChannelPreview.svelte`, `lib/names.ts` | `nomes_e_pessoas` |
| "Entrar no canal", "Trocar pra este canal" ou "Entrando…" | `comp/ChannelPreview.svelte` | interface |
| O erro da entrada aparece aqui | `comp/ChannelPreview.svelte` | `troca_que_falha_no_nucleo_fora_de_tudo_com_o_motivo_e_da_pra_entrar_de_novo` |
| Cabeçalho com o nome e "3 pessoas no canal" ou "Canal vazio" | `screens/Canais.svelte` | `nomes_e_pessoas` |

## Entrar e sair

| O quê | Origem | Como está |
| --- | --- | --- |
| Entrando: aparece no canal, toca o aviso e só depois te ouvem | `stores/call.svelte.ts` | `entrando_ja_no_canal_toca_e_so_entao_abre` |
| Saindo: tudo desliga na hora; o microfone fecha no fim do aviso | `stores/call.svelte.ts` | `saindo_desfaz_tudo_ja_e_fecha_o_microfone_so_no_fim_do_aviso` |
| O aviso inteiro toca, mesmo devagar | `stores/mic.svelte.ts` | `aviso_que_usa_quase_o_prazo_inteiro_nao_e_atropelado` |
| Aviso que não acaba ou falha não segura o microfone (até 3,1 s) | `stores/mic.svelte.ts` | `aviso_que_nao_acaba_ou_que_da_erro_nao_segura_o_microfone` |
| Sem aviso, fecha na hora | `stores/call.svelte.ts` | `aviso_desligado_nao_toca_e_fecha_na_hora` |
| Trocar de canal ou voltar logo aproveita o microfone aberto | `stores/mic.svelte.ts` | `voltar_antes_do_fim_do_aviso_ou_trocar_de_canal_nao_fecha_nem_reabre` |
| Trocar de canal só solta a voz depois do aviso | `stores/mic.svelte.ts` | `trocar_de_canal_ou_voltar_logo_so_solta_a_voz_depois_do_aviso` |
| Trocar enquanto o microfone abre aproveita o pedido | `stores/mic.svelte.ts` | `trocar_de_canal_com_ele_por_abrir_ou_abrindo_aproveita_o_mesmo_pedido` |
| Entrar e sair rápido nunca deixa o microfone aberto | `stores/call.svelte.ts` | `entrar_e_sair_logo_nao_deixa_microfone_aberto` |
| Sair no meio da entrada termina fora, sem tocar | `stores/call.svelte.ts` | `sair_enquanto_o_nucleo_ainda_entra_termina_fora_sem_tocar` |
| Sair, entrar e sair seguidos: vale o último | `stores/call.svelte.ts` | `sair_entrar_e_sair_seguidos_o_ultimo_vale` |
| "Esse canal não existe mais.", sem sair do de agora | `stores/call.svelte.ts` | `trocar_pra_um_canal_que_nao_existe_mais_fica_onde_estava` |
| Canal apagado por alguém: sai dele | `stores/call.svelte.ts` | `canal_apagado_por_alguem_sai_dele` |
| Um som quando alguém entra ou sai, um só mesmo com várias pessoas | `stores/call.svelte.ts` | `alguem_entra_no_canal_no_meio_da_queda_dos_outros` |
| Sair fecha câmera e tela | `stores/call.svelte.ts` | `sair_fecha_a_camera_e_a_tela` |
| Fechar o app avisa o grupo que você saiu | `lib.rs` | programa |

## Quem está no canal

| O quê | Origem | Como está |
| --- | --- | --- |
| Presença que falha não tira quem você ainda ouve | `rtc/whoIsHere.ts` | `todos_offline_de_uma_vez_e_de_volta_ninguem_some_cai_ou_apita` |
| A voz também caiu: some quando o `jambo-core` solta a pessoa (`Event::LinkGone`), com o som de saída | `rtc/whoIsHere.ts` | `a_voz_do_segurado_cai_some_da_tela_e_da_malha_juntos_com_um_aviso` |
| Foi pra outro canal: sai na hora | `rtc/whoIsHere.ts` | `foi_pra_outro_canal_sai_na_hora_mesmo_com_a_voz_de_pe` |
| De quem está segurado, câmera e tela valem pelo que a ligação dele conta | `stores/call.svelte.ts` | `do_segurado_a_camera_vale_pelo_que_ele_conta_e_o_microfone_nao_se_sabe` |
| Quem se liga antes de a lista do canal chegar: voz, vídeo, som e medidas ficam guardados | novo | `tudo_de_quem_chega_antes_da_lista_fica_guardado` |
| Sair do canal larga os segurados | `stores/group.svelte.ts` | `sair_do_canal_larga_os_segurados` |

## Microfone, áudio e tecla

Quem abre, perde, troca e recupera o microfone e a saída é o `jambo-media`: seguir o padrão do Windows, voltar pro
escolhido, insistir e desistir em 8 s são regras de lá. O `jambo-app` diz qual aparelho a pessoa quer e reage ao que
aconteceu: avisos, mudo até o clique, resultado em Ajustes. Os testes abaixo conferem essa parte, com um `jambo-media`
de mentira. O encaixe com o `jambo-media` de verdade, sobre aparelhos de mentira, está em `tests/encaixe.rs`.

Cada pedido de abrir ou fechar leva um número (`ask`), e só o aviso com o número do último pedido responde a ele.

| O quê | Origem | Como está |
| --- | --- | --- |
| No mudo não sai pacote nenhum (hoje sai silêncio), e isso não aparece como problema em Conexões | novo | `quem_esta_no_mudo_nao_manda_nada_e_isso_nao_e_problema` |
| Mudo cala na hora e conta pros outros | `stores/call.svelte.ts` | `mudo_cala_na_hora_e_tirar_o_mudo_solta` |
| Entrar já no mudo não solta nada | `stores/mic.svelte.ts` | `entrar_ja_no_mudo_nao_solta_nem_por_um_instante` |
| Entrando no mudo ou no apertar pra falar, nenhum pacote sai | novo | `entrar_no_mudo_nao_manda_voz_e_desligar_o_mudo_manda` |
| Antes de abrir o microfone, diz sempre se a voz pode sair | novo | `antes_de_abrir_diz_se_a_voz_pode_sair` |
| Desligar o áudio também cala você; ligar volta como estava | `stores/call.svelte.ts` | `desligar_o_audio_cala_e_ligar_de_novo_volta_pra_escolha_de_antes` |
| Botão do microfone com o áudio desligado liga o áudio | `stores/call.svelte.ts` | regra |
| Sem microfone, entra só ouvindo, e o botão tenta de novo | `stores/mic.svelte.ts` | `sem_microfone_entra_ouvindo_e_pelo_botao_liga_depois` |
| Microfone que não responde: avisa; se vier depois, vem no mudo | `stores/mic.svelte.ts` | `microfone_que_nunca_responde_avisa_e_se_responder_depois_vem_no_mudo` |
| Só ouvindo e trocando de canal: o microfone vem no mudo | `stores/mic.svelte.ts` | `so_ouvindo_e_trocando_de_canal_se_o_microfone_abrir_vem_no_mudo` |
| Sair e entrar de novo é pedir pra falar | `stores/mic.svelte.ts` | `sair_e_entrar_de_novo_e_pedir_pra_falar` |
| Ligar o áudio não finge que há microfone | `stores/mic.svelte.ts` | `desligar_e_ligar_o_audio_nao_finge_que_ha_microfone` |
| Desconectado no meio: abre o padrão no mudo, e só um clique solta | `stores/mic.svelte.ts` | `desconectado_na_chamada_abre_o_padrao_no_mudo_e_so_um_clique_solta` |
| Desconectado e sem outro: fica ouvindo | `stores/mic.svelte.ts` | `desconectado_e_sem_nenhum_outro_fica_ouvindo` |
| O escolhido voltou: volta pra ele, no mudo | `stores/mic.svelte.ts` | `o_escolhido_sumiu_e_voltou_volta_pra_ele_no_mudo_ate_clicar` |
| Ninguém vai ao ar por um microfone que não escolheu, nem por uma resposta atrasada | novo | `ninguem_vai_ao_ar_por_um_microfone_que_nao_escolheu` |
| Sair do canal sempre fecha o microfone, mesmo com uma recusa atrasada no meio | novo | `recusa_velha_nao_responde_a_entrada_nova_nem_deixa_o_microfone_aberto` |
| O padrão do Windows mudou: vai atrás, sem mexer no mudo | `stores/mic.svelte.ts`, `devices.rs` | `no_padrao_do_windows_vai_atras_do_novo_sem_mexer_no_mudo` |
| Com outro escolhido, a troca do padrão não muda nada | `stores/mic.svelte.ts` | `com_outro_escolhido_o_padrao_pode_mudar_a_vontade` |
| O novo não abre: segue pelo de antes, com aviso | `stores/mic.svelte.ts` | `o_padrao_novo_nao_abre_segue_falando_pelo_de_antes_e_avisa` |
| Saída desconectada: usa a padrão, avisa e volta sozinha | `stores/settings.svelte.ts` | `saida_desconectada_usa_a_padrao_avisa_e_volta_sozinha` |
| Nenhuma saída de som: avisa que não ouve ninguém, por quê e o que fazer | novo | `sem_nenhuma_saida_avisa_que_nao_ouve_ninguem` |
| Apertar pra falar: só com a tecla, nunca no mudo | `stores/call.svelte.ts` | `apertar_pra_falar_so_com_a_tecla_e_nunca_no_mudo` |
| Desligar o áudio cala todos de uma vez, até quem ainda não está na lista | novo | `ensurdecido_ninguem_toca_nem_quem_chega_antes_da_lista` |
| A tecla que soltou sem o app saber cala em até 1 s | novo | `tecla_que_soltou_sem_avisar_cala_em_ate_um_segundo` |
| O Windows não responde sobre a tecla: avisa em 5 s | novo | `tecla_sem_resposta_avisa_solta_os_ajustes_e_devolve_a_tecla` |
| O aparelho de som nunca responde: avisa em 20 s | novo | `aparelho_de_som_que_nunca_responde_tem_prazo` |
| Sair com a tecla apertada cala | `stores/call.svelte.ts` | `sair_com_a_tecla_apertada_cala_e_ela_nao_solta_o_proximo` |
| A tecla só fica com o app num canal, e nunca duas vezes | `stores/call.svelte.ts` | `sair_com_a_tecla_sendo_registrada_solta_ela_e_entrar_registra_uma_vez` |
| Tecla que outro app usa, ou que não solta: diz qual e o que fazer | `stores/call.svelte.ts` | `a_tecla_que_nao_solta_avisa_e_a_que_nao_da_diz_qual` |
| "Segure F8 pra falar" e "Falando…" no pé da chamada | `comp/CallView.svelte`, `lib/keys.ts` | `atalhos_com_nome_de_teclado_brasileiro` |
| O canal não soube do mudo, da câmera ou da tela: avisa até conseguir | `stores/call.svelte.ts` | `o_canal_nao_soube_do_mudo_avisa_e_tenta_ate_conseguir` |
| Borda de quem fala: som acima de −34 dB (o 0,02 de hoje), por 350 ms | `rtc/speaking.ts` | `com_microfone_aberto_silencio_nao_acende_e_som_acende_por_um_instante` |
| A sua borda só acende com o que sai de verdade: não no mudo, nem no que o corte tira | `stores/call.svelte.ts` | `a_minha_borda_so_acende_com_o_que_sai_de_verdade` |
| No apertar pra falar, a sua borda acende com a tecla | `stores/call.svelte.ts` | `a_minha_borda_acende_com_a_tecla_mesmo_em_silencio_e_conta_pros_outros` |
| A borda do outro segue a tecla dele | `stores/call.svelte.ts` | `a_borda_do_outro_acende_e_apaga_pelo_aviso_dele` |

## Câmera e tela

| O quê | Origem | Como está |
| --- | --- | --- |
| Ligar e desligar a câmera; o erro some quando ela abre | `stores/call.svelte.ts` | `o_aviso_da_camera_some_quando_ela_abre` |
| Câmera desconectada: desliga e avisa | `stores/call.svelte.ts` | `a_camera_desconectada_desliga_e_avisa_e_o_botao_nao_avisa` |
| A câmera não abriu ou parou: o motivo certo (cabo, outro programa, Windows, formato) e o que fazer | novo | `a_camera_que_para_ou_nao_abre_diz_o_motivo_de_cada_um` |
| Clicar de novo com a câmera ou a tela abrindo desiste (na 0.1.3 não fazia nada) | novo | `clicar_de_novo_com_a_camera_ou_a_tela_abrindo_desiste` |
| Compartilhar a tela: escolher tela ou janela, com o som ligado de fábrica | `rtc/media.ts`, `tauri.conf.json` | `a_tela_nao_abriu_avisa_menos_quando_a_pessoa_cancelou` |
| A janela de escolha, com miniaturas | navegador | interface: era do navegador, agora é nossa |
| Fecharam a janela compartilhada: a tela para, com uma linha que some em 12 s | `stores/call.svelte.ts` | `a_tela_que_para_diz_o_motivo_de_cada_um` |
| A tela não abriu: a janela fechou, está minimizada ou não respondeu | novo | `tela_que_nao_da_pra_comecar_diz_por_que` |
| Qualidade pela setinha, antes ou durante, sem cortar o vídeo | `comp/QualityMenu.svelte` | `qualidade_pelo_menu_vale_na_hora_e_fica_salva` |
| Trocar a qualidade no menu com Ajustes abertos não volta ao aplicar (na 0.1.3 voltava) | novo | `qualidade_trocada_pelo_menu_nao_volta_ao_aplicar` |
| Só voz até medir; depois a leve na taxa mais baixa, e sobe aos poucos | novo | `comeca_so_com_voz_e_sobe_um_degrau_por_vez` |
| Mais de 3 câmeras: a alta e a fluida viram média, e o menu diz | `stores/call.svelte.ts` | `mais_de_3_cameras_a_alta_vira_media_e_volta` |
| Tela sem som: o motivo aparece até fechar ou parar | `stores/call.svelte.ts` | `tela_sem_som_diz_o_motivo_ate_fechar_ou_parar` |
| Som não pedido: uma dica que some em 12 s | `stores/call.svelte.ts` | `opcao_de_som_nao_marcada_so_uma_dica_que_some` |
| O som da tela caiu no meio: a imagem segue, com aviso | `stores/call.svelte.ts` | `o_som_da_tela_caiu_no_meio_a_tela_continua_com_o_aviso` |
| Motivos "protegido", "sem suporte no WebView2" e "Windows 10" | `rtc/media.ts` | sai: viram "este Windows não separa os sons" |
| Tela com som não leva a voz da galera | `processes.rs`, `screen_sound.rs` | mídia |
| Ver só ao clicar: o vídeo dos outros só vem depois do clique | `stores/call.svelte.ts` | `com_ver_so_ao_clicar_so_depois_do_clique` |
| "Parar de ver" cala o som da tela na hora | `App.svelte` | regra |
| "Parar de ver" aparece sempre, com o mouse no quadro, mesmo no que abriu sozinho (pedido de 24/12/2026) | novo | `da_pra_parar_de_ver_o_que_abriu_sozinho` |
| Expandir um quadro não toca som; o som é só de começar a ver (pedido de 24/12/2026) | novo | `com_ver_so_ao_clicar_o_primeiro_clique_so_liga_o_video` |
| A sua câmera aparece espelhada só pra você | `comp/Quadro.svelte` | interface |

## Quem está assistindo

| O quê | Origem | Como está |
| --- | --- | --- |
| Olho com a contagem e, no quadro grande, até 5 fotos; os nomes ao passar o mouse | `comp/Quadro.svelte` | interface |
| Conta quem recebe a tela com a janela à vista, com 30 s de tolerância | `stores/audience.svelte.ts` | `conta_a_tela_que_eu_recebo_e_para_30_s_depois_de_esconder_a_janela` |
| Som quando alguém começa ou para de ver a sua, juntando em 0,5 s | `stores/audience.svelte.ts` | `na_minha_tela_som_quando_entra_e_sai_menos_quem_ja_estava_ou_saiu_do_canal` |
| Quem já estava no canal quando você começou não toca (3 s) | `stores/audience.svelte.ts` | `na_minha_tela_som_quando_entra_e_sai_menos_quem_ja_estava_ou_saiu_do_canal` |

## Quadros

| O quê | Origem | Como está |
| --- | --- | --- |
| Um quadro por tela, primeiro, e um por pessoa | `comp/CallView.svelte` | `abrir_trocar_e_fechar_um_quadro` |
| Clicar abre em destaque; clicar no destaque fecha | `comp/CallView.svelte` | `abrir_trocar_e_fechar_um_quadro` |
| Com "ver só ao clicar", o primeiro clique só liga o vídeo | `comp/CallView.svelte` | `com_ver_so_ao_clicar_o_primeiro_clique_so_liga_o_video` |
| Dividir telas, do maior tamanho que cabe | `comp/CallView.svelte` | `telas_divididas_ficam_do_maior_tamanho_que_cabe` |
| O botão de expandir já divide se há 2 telas ou mais | `comp/CallView.svelte` | `duas_telas_dividem_o_espaco_e_uma_so_volta_ao_destaque` |
| Só quem compartilha: esconde quem está sem câmera e sem tela; fica salvo | `comp/CallView.svelte` | `so_quem_compartilha_esconde_os_outros_se_houver_os_dois` |
| Minimizar a faixa deixa só as fotos; fica salvo | `comp/CallView.svelte` | `abrir_trocar_e_fechar_um_quadro` |
| Clicar numa foto abre a tela da pessoa ou o quadro dela | `comp/CallView.svelte` | `abrir_trocar_e_fechar_um_quadro` |
| Esc fecha o modo expandido | `comp/CallView.svelte` | interface (manda `Action::Collapse`) |
| Quadro sem vídeo mostra a foto ou a inicial, com cor pelo id | `comp/Avatar.svelte` | interface |
| "Clique pra ver", "Carregando a tela…", "Conectando…", "Tentando de novo (2)…", "Não conectou" | `comp/Quadro.svelte` | interface |
| "Tela de você · com som" ou "sem som"; "Sem som" na tela dos outros | `comp/Quadro.svelte` | interface |
| "Só você por aqui." quando não há mais ninguém | `comp/CallView.svelte` | interface |
| Erro da chamada numa linha, que não some com outro clique | `stores/call.svelte.ts` | `clicar_num_canal_que_sumiu_nao_apaga_o_aviso_do_microfone` |

## Volumes

| O quê | Origem | Como está |
| --- | --- | --- |
| Voz de cada um e som de cada tela, de 0 a 400%, de 5 em 5, só pra você; fica salvo | `comp/VolumeMenu.svelte` | `volumes_vao_de_0_a_400_e_silenciar_a_tela_lembra_o_de_antes` |
| Silenciar e "Voltar pra 100%" | `comp/VolumeMenu.svelte` | `volumes_vao_de_0_a_400_e_silenciar_a_tela_lembra_o_de_antes` |
| Botão direito na tela: volume dela. Silenciar e ligar volta ao volume de antes; fica salvo | `comp/LiveVolume.svelte`, `lib/liveMute.ts` | `volumes_vao_de_0_a_400_e_silenciar_a_tela_lembra_o_de_antes` |
| No quadro não fica controle de volume (pedido de 24/12/2026): só a marca de "Sem som" ou "Silenciada" | novo | `o_volume_da_tela_fica_so_no_botao_direito` |
| O menu não sai da janela; fecha com Esc, clique fora ou ao perder o foco | `comp/VolumeMenu.svelte` | interface |
| Volume alto não distorce (limitador) | `rtc/playback.ts` | mídia |

## Conexões

| O quê | Origem | Como está |
| --- | --- | --- |
| Botão com a cor da pior ligação | `screens/Canais.svelte` | regra |
| Uma linha por pessoa: boa, razoável ou ruim, com atraso, perda e motivo | `rtc/linkStatus.ts` | `a_perda_pesa_mesmo_com_atraso_baixo_e_o_atraso_mesmo_sem_perda` |
| "Conectado, mas o som não está chegando" | `rtc/linkStatus.ts` | `conectado_sem_receber_som_e_problema` |
| "Conectando há 12 s", com o motivo depois de tentar | `rtc/linkStatus.ts` | `cada_falha_tem_o_motivo_e_o_que_fazer` |
| "Tentar de novo" só com aquela pessoa | `comp/Conexoes.svelte` | regra |
| "Ver números": conexão, voz, vídeos e som da tela, a cada 2 s | `rtc/numbersText.ts` | `so_voz_mostra_conexao_e_volume` |
| Processador e memória do app | `metrics.rs` | programa |
| Fecha se a chamada acabar | `comp/Conexoes.svelte` | interface |

## Jambos

| O quê | Origem | Como está |
| --- | --- | --- |
| Pegar um jambo na cesta e arremessar; Esc ou perder o foco solta | `comp/Cesta.svelte`, `stores/jambos.svelte.ts` | interface |
| No modo expandido, um botão com a fruta nos controles abre a cesta no canto de baixo (pedido de 25/12/2026) | novo | `com_a_tela_de_alguem_expandida_da_pra_abrir_a_cesta_e_acertar_ela` |
| Voo com gravidade; o que erra cai no fundo | `comp/JamboVoo.svelte` | interface |
| Estouro que escorre por 5 s, até 8 por quadro | `comp/Respingos.svelte` | interface |
| Todos do canal veem o acerto; mais de 10 em 4 s de uma pessoa são ignorados | `stores/jambos.svelte.ts` | `jambo_so_de_quem_esta_no_canal_com_ponto_valido_e_sem_enxurrada` |
| Com a janela escondida ou jambos desligados, nada aparece | `stores/jambos.svelte.ts` | `jambo_so_de_quem_esta_no_canal_com_ponto_valido_e_sem_enxurrada` |

## Ajustes

Áudio, Vídeo e Interface mudam uma cópia, que só vale no "Aplicar". A cópia é da interface; o resultado é do
`jambo-app`.

| Ajuste | De fábrica | Origem | Como está |
| --- | --- | --- | --- |
| Microfone | padrão do Windows | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Volume do seu microfone, 0 a 200% | 100% | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Supressor de ruído | ligado | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Qual supressor: Suave, Padrão ou Forte, cada um com pra que serve (`Denoise::hint`) | Padrão | novo (ADR 0025) | `o_teste_aberto_acompanha_a_copia` |
| No volume de cada pessoa: tirar o ruído dela, só aqui | desligado | novo (ADR 0025) | `da_pra_tirar_o_ruido_de_alguem_pelo_menu_do_volume` |
| Tirar o eco: Automático, Sempre ou Nunca, cada um com pra que serve (`Echo::hint`) | Automático | novo (no navegador era sempre) | `tirar_o_eco_vale_na_chamada_na_hora_e_cada_chamada_diz_tudo_de_novo` |
| Cortar sons baixos | desligado | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Cortar o que ficar abaixo de, −60 a −20 dB | −40 dB | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Saída de som | padrão do Windows | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Som de entrada e saída | ligado | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Usar os sons do grupo (desligado, os do app) | ligado | novo (ADR 0017) | `o_som_do_grupo_toca_nos_avisos_so_com_eles_ligados` |
| Na aba Grupo: trocar, ouvir ou voltar ao do app os sons de entrada e saída, pra todos | os do app | novo (ADR 0017) | `os_sons_do_grupo_se_trocam_e_voltam_em_ajustes` |
| Na aba Grupo: escolher, ouvir ou tirar um som de entrada e saída só seu, no lugar do do grupo | nenhum | novo (ADR 0024) | `o_som_so_seu_se_escolhe_e_se_tira_sem_mexer_no_do_grupo` |
| Sons de interação | ligado | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Modo de voz | microfone aberto | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Tecla de falar (teclado ou Mouse 4 e 5) | F8 | `comp/AjustesAudio.svelte` | `aplicar_grava_todos_os_campos` |
| Câmera | padrão do Windows | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Qualidade da câmera | Alta (720p, 30) | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Qualidade da tela | Média (720p, 30) | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Ver tela e câmera só quando eu clicar | desligado | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Entrar no canal com um clique | ligado | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Fundo animado | ligado | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Cesta de jambos | ligada | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |
| Animação de carregamento | ligada | `comp/Ajustes.svelte` | `aplicar_grava_todos_os_campos` |

Qualidades: câmera Fluida 720p60, Alta 720p30, Média 360p30, Leve 180p15; tela Fluida 1080p60, Alta 1080p30,
Média 720p30, Leve 480p10. Os tetos de banda estão em `crates/jambo-app/src/settings.rs`.

| O quê | Origem | Como está |
| --- | --- | --- |
| Aplicar diz o que deu certo; o que falhou fica como estava, com o motivo em vermelho | `stores/call.svelte.ts` | `o_que_falha_em_ajustes_continua_como_estava_com_o_motivo` |
| Fechar com mudança pergunta: Descartar ou Aplicar e fechar | `comp/Ajustes.svelte` | interface |
| Trocar de câmera na chamada só fecha a de antes quando a nova abre | `stores/call.svelte.ts` | `trocar_de_camera_so_fecha_a_de_antes_quando_a_nova_abre` |
| Na chamada, a saída escolhida só vale depois de abrir; recusada, volta a de antes com o motivo | `stores/call.svelte.ts` | `saida_escolhida_so_vale_depois_de_abrir` |
| Escolher o microfone e entrar logo em seguida já entra com ele | `stores/mic.svelte.ts` | `escolher_e_entrar_logo_ja_entra_com_o_escolhido` |
| Escolher outro microfone depois de perder o de antes volta a falar | `stores/mic.svelte.ts` | `escolher_outro_em_ajustes_depois_de_perder_o_de_antes_volta_a_falar` |
| "Usando agora", e o escolhido que não está conectado continua na lista | `comp/Ajustes.svelte` | interface |
| "Os nomes dos aparelhos aparecem depois que você testa o microfone" | `comp/Ajustes.svelte` | sai: o Windows sempre dá os nomes |
| Testar microfone: barra de nível, com o risco do corte | `comp/MicTest.svelte` | `teste_do_microfone_mostra_o_nivel_e_fecha_com_a_janela` |
| O teste do microfone abre um à parte, na chamada ou fora dela, sem mexer no da chamada | `comp/MicTest.svelte` | `testar_o_microfone_nao_mexe_no_da_chamada` |
| Mexer no ruído, no corte ou no eco com o teste aberto vale na hora | `comp/MicTest.svelte` | `mexer_no_tratamento_vale_na_hora_no_teste` |
| Microfone em teste que não responde em 8 s vira erro, e não "Aplicando…" pra sempre | `stores/mic.svelte.ts` | `microfone_a_parte_que_nunca_responde_tem_prazo` |
| Testar som na saída escolhida, antes de aplicar | `comp/AjustesAudio.svelte` | `teste_de_som_que_falha_diz_na_janela_e_nao_vira_aviso` |
| Gravar a tecla: a próxima apertada; Esc cancela | `comp/AjustesAudio.svelte` | interface |
| Grupo: mostrar, esconder e copiar o código | `comp/AjustesGrupo.svelte` | interface |
| Grupo: entrar em outro ou criar um, com o resultado | `comp/AjustesGrupo.svelte` | `trocar_de_grupo_sai_do_canal_e_o_mesmo_codigo_nao` |
| Grupo: lista dos outros grupos, com entrar, ver o código e apagar | novo, pedido em 24/12/2026 | `na_lista_de_grupos_apagar_e_sair_da_chamada_pedem_confirmacao` |
| Grupo: voltar pra tela inicial | `comp/AjustesGrupo.svelte` | regra |
| Sobre: versão e procurar atualizações, com o andamento | `comp/AjustesSobre.svelte` | `download_que_cai_avisa_quem_clicou_e_da_pra_tentar_de_novo` |
| Sobre: testar conexão e abrir a pasta dos logs | `comp/AjustesSobre.svelte` | regra |
| Arrastar um volume grava uma vez só, 0,5 s depois de parar, ou ao fechar o app | novo | `arrastar_o_volume_grava_uma_vez_quando_para` |
| Exportar diagnóstico, com o nome do arquivo ou o motivo | `comp/ExportButton.svelte`, `lib/diagnostics.ts` | `exportar_conta_os_aparelhos_mas_nao_os_ids_nem_o_codigo` |

## Janelinhas, fundo e animações

| O quê | Origem | Como está |
| --- | --- | --- |
| Janelinha trava a tela de trás; fecha com X, Esc ou clique fora | `comp/Dialog.svelte` | interface |
| Selecionar um texto e soltar fora não fecha | `comp/Dialog.svelte` | interface |
| Os avisos aparecem também por cima da janelinha | `comp/Dialog.svelte` | interface |
| Fundo que se mexe e segue o mouse, parado com a janela escondida | `comp/NoiseCanvas.svelte` | interface |
| Terra com o jambo em órbita; clicar nela chama um meteoro | `comp/Loader.svelte` | interface |
| "Reduzir animações" do Windows para tudo | `comp/Loader.svelte`, `comp/NoiseCanvas.svelte` | interface |
| Nomes pra leitor de tela em todo botão | todos | interface |
| "Voltar" e "avançar" do mouse não saem da página | `main.ts` | sai |

## Avisos de erro

No alto à direita, dois por vez, o mais novo primeiro ("E mais 3: feche um pra ver."). Não repete o que já está na
tela, e some quando o problema acaba. Os que se repetem sozinhos esperam 10 minutos depois de fechados. O catálogo
inteiro está em `crates/jambo-app/src/problems.rs`.

| O quê | Origem | Como está |
| --- | --- | --- |
| Cada aviso diz o que houve, por quê e o que fazer, com Exportar quando pede | `lib/problems.ts` | `cada_um_diz_o_que_houve_por_que_e_o_que_fazer` |
| Não repete, e o mais novo vem primeiro | `lib/alerts.svelte.ts` | `nao_repete_o_que_esta_na_tela_e_o_mais_novo_vem_primeiro` |
| Fechado, o que se repete espera; o que foi um clique volta na hora | `lib/alerts.svelte.ts` | `fechado_o_que_se_repete_da_um_tempo_e_o_que_foi_um_clique_volta_na_hora` |
| Resolveu e falhou de novo: avisa de novo | `lib/alerts.svelte.ts` | `resolveu_e_falhou_de_novo_avisa_de_novo` |
| Dois por vez na tela | `comp/Alerts.svelte` | `so_dois_por_vez_na_tela` |
| O app fechou sozinho da última vez | `problems.rs` | `cada_queda_e_contada_uma_vez` |
| Os 29 avisos da 0.1.3 | `lib/problems.ts` | `cada_um_diz_o_que_houve_por_que_e_o_que_fazer` |

Novos, que a 0.1.3 não tinha:

| O quê | Como está |
| --- | --- |
| Alguém do canal precisa atualizar (quem diz é o `jambo-core`) | `quem_precisa_atualizar_aparece_com_o_aviso_ate_atualizar` |
| A tela ou a câmera parou por outro motivo que não o cabo | `a_tela_que_para_diz_o_motivo_de_cada_um` |
| Imagem em 720p a 30 porque este PC comprime no processador | `sem_placa_a_imagem_vai_em_720p_a_30_com_aviso` |
| Baixei a qualidade porque este PC não dá conta | `pc_que_nao_da_conta_baixa_aos_poucos_e_so_volta_abrindo_de_novo` |
| Janela minimizada, ou jogo em tela cheia: a imagem está parada | `janela_minimizada_ou_jogo_em_tela_cheia_avisa_ate_voltar` |
| Este PC não consegue abrir a imagem de alguém | `imagem_que_nao_abre_avisa_ate_abrir_ou_a_pessoa_sair` |
| Parte dos ajustes não deu pra ler, ou o arquivo está ocupado | `um_volume_ruim_nao_zera_os_outros` |
| O Windows não contou quais aparelhos existem | `gravacao_lista_de_aparelhos_e_exportacao_sem_resposta_avisam` |
| Cortei o som da sua tela (a voz estava vazando) | `tela_sem_som_diz_o_motivo_ate_fechar_ou_parar` |
| Sua tela está indo sem som (este Windows não separa) | `tela_sem_som_diz_o_motivo_ate_fechar_ou_parar` |
| Vídeo com menos qualidade pra alguém, pela internet | `internet_fraca_de_um_so_liga_a_leve_so_pra_ele_e_avisa_se_durar` |
| Câmera ou tela parou de ir pra alguém | `video_parado_e_o_pior_aviso` |
| Câmera ou tela segurada pelo próprio app, sem culpar a internet | `camera_parada_pra_alguem_avisa_em_5_segundos_e_ver_numeros_diz_por_que` |
| Só a versão leve, por estar no intermediário | `pelo_intermediario_vai_a_leve_com_o_motivo_e_o_aviso_some_quando_melhora` |
| Desliguei a conexão com alguém que mandava dado estragado | `dado_estragado_avisa_uma_vez` |
| Sua tela está indo sem som (o som dela não abriu neste PC) | `tela_sem_som_diz_o_motivo_ate_fechar_ou_parar` |
| O ícone perto do relógio não apareceu | programa |
| A placa de vídeo reiniciou | regra |
| Sua voz não está saindo (a compressão falhou) | regra |
| A galera pode ouvir o som do seu PC (o eco só tira a voz da galera) | regra |
| O app não vai perceber se a saída de som mudar | regra |
| Você não está ouvindo ninguém (nenhuma saída de som abriu) | `sem_nenhuma_saida_avisa_que_nao_ouve_ninguem` |
| Escolha de novo o microfone, a câmera e a saída (primeira abertura) | `aparelho_que_nao_deu_pra_reconhecer_volta_ao_padrao_com_aviso` |
| Alguém do canal está com o app aberto em dois PCs | `perfil_de_alguem_em_dois_pcs_avisa_enquanto_durar` |
| O meu perfil está aberto em outro PC | `o_meu_perfil_em_outro_pc_avisa_pela_ligacao_ou_pelo_programa` |
| O app se reabriu sozinho, no canal ou fora dele | `quem_se_reabriu_sozinho_conta_o_que_houve_mesmo_antes_de_a_rede_ligar` |
| A tela de erro diz se falhou ao abrir ou no meio do uso | `a_tela_de_erro_diz_se_foi_ao_abrir_ou_no_meio_do_uso_sem_o_detalhe_tecnico` |

## Sons

As notas e os tempos estão em `src-tauri/src/sound.rs`.

| O quê | Origem | Como está |
| --- | --- | --- |
| Entrou (três notas subindo) e saiu (duas descendo) | `sound.rs` | `alguem_entra_no_canal_no_meio_da_queda_dos_outros` |
| Ligou, desligou e assistir | `sound.rs` | `ligar_e_desligar_tocam_menos_desligados_ou_com_o_audio_desligado` |
| Alguém começou ou parou de ver a sua tela | `sound.rs` | `na_minha_tela_som_quando_entra_e_sai_menos_quem_ja_estava_ou_saiu_do_canal` |
| Som de teste | `sound.rs` | `teste_de_som_que_falha_diz_na_janela_e_nao_vira_aviso` |
| Um som corta o anterior do mesmo tipo; um clique não corta um aviso | `sound.rs` | programa |

## O que fica salvo, e onde

| O quê | Hoje | Depois |
| --- | --- | --- |
| Identidade, nome, foto, código do grupo, canais | arquivos em `%APPDATA%\com.nikolasyan.jambotalk` | igual: é do `jambo-core` |
| Registros e desempenho, 7 dias | `logs\` na mesma pasta | igual |
| Queda | `logs\queda.log` | igual, lida por `crash.rs` |
| Ajustes e volumes | navegador, `jambo.settings` | `settings.json` na mesma pasta, com os mesmos nomes de campo |
| Coluna da direita | navegador, `jambo.membros` (`aberta`, `fechada`) | `membersOpen` |
| Faixa de quadros | navegador, `jambo.faixa` (`aberta`, `fechada`) | `stripOpen` |
| Só quem compartilha | navegador, `jambo.soQuemCompartilha` (`sim`, `nao`) | `onlySharing` |
| Volume da tela antes de silenciar | navegador, `jambo.volumeAntesDoSilencio` | `liveBeforeMute` |

### Como trazer os ajustes

O navegador guarda tudo num banco LevelDB em
`%LOCALAPPDATA%\com.nikolasyan.jambotalk\EBWebView\Default\Local Storage\leveldb` **(supor o caminho)**. Na primeira
abertura, sem `settings.json`, o `jambo-app` lê os arquivos direto, sem mudar nada lá (`legacy.rs`, `storage.rs`). Não
precisa de biblioteca de banco: o leitor só entende o que o app gravava.

| O quê | Dá? | Como está |
| --- | --- | --- |
| Ajustes, volumes e o que estava aberto na tela | sim | `primeira_abertura_traz_tudo_o_que_a_versao_antiga_salvou` |
| Campo estragado não leva os outros | sim | `campo_estragado_ou_desconhecido_nao_leva_os_outros` |
| Arquivo cortado ou estragado não derruba o app | sim | `arquivo_cortado_ou_estragado_nao_derruba_nem_inventa` |
| O que se perdeu por estrago sempre vira aviso, e o resto vem | sim | `byte_estragado_na_versao_antiga_avisa_e_traz_o_resto` |
| Arquivo estragado não gasta memória nem tempo sem fim | sim | `arquivo_pequeno_nao_pede_memoria_nem_trabalho_sem_fim` |
| Microfone, câmera e saída escolhidos | em parte | `reconhece_o_aparelho_pelo_sal` |
| O nome do aparelho escolhido | não | nunca foi salvo, em lugar nenhum |

Depois da troca, um `settings.json` ocupado (antivírus, backup) é tentado de novo por 1 segundo. Se não abrir, o app
avisa e segue com o padrão, e só grava por cima depois de guardar uma cópia, `settings.json.nao-lido`. O que abre mas
não dá pra entender vira `settings.json.estragado`. Se só uma parte não serve, o resto vale, com aviso e a mesma
cópia. Campo que esta versão não conhece fica guardado e volta pro arquivo. O teste é `arquivo_ocupado_espera_e_nunca_e_perdido`.

Os aparelhos ficam com um id do navegador, que é um embaralhado (HMAC-SHA256) do id do Windows com um segredo do
navegador. O app acha esse segredo no disco, embaralha os aparelhos conectados do mesmo jeito e vê qual bate. Isso só
funciona se os ids de `Event::Devices` forem os do Windows: o do ponto de som (`{0.0.1.00000000}.{…}`) e o caminho da
câmera (`\\?\usb#…`). Não reconheceu, ou o aparelho estava desconectado nessa hora: fica o padrão do Windows, com o
aviso "Escolha de novo o microfone, a câmera e a saída de som".

**Conferido em 24/12/2026 com uma pasta gravada pelo Edge 159**, que usa o mesmo motor do WebView2, na origem
`http://tauri.localhost`: vieram todos os ajustes, dos `.log` e dos `.ldb`, e o microfone, a câmera e a saída foram
reconhecidos pelo segredo em `MediaDeviceSalts`. Falta uma pasta da própria v0.1.3, pra conferir o caminho. O Chromium tem
um formato novo, em SQLite, desligado de fábrica: se um WebView2 passar a usar, os ajustes voltam ao padrão.

## O programa final

O que hoje é do Tauri, e precisa de dono antes de ele sair.

| O quê | Origem |
| --- | --- |
| Janela 1200 × 720, mínima 960 × 560, no centro, "Jambo Talk" | `tauri.conf.json` |
| Um app só por PC: abrir de novo traz a janela. Com `JAMBO_DATA_DIR`, a trava fica desligada | `lib.rs` |
| Pasta de dados `com.nikolasyan.jambotalk`, ou a de `JAMBO_DATA_DIR` | `lib.rs` |
| Bandeja: clique abre a janela; menu "Abrir o Jambo Talk" e "Sair" | `tray.rs` |
| Fechar a janela só esconde: o app continua na chamada | `tray.rs` |
| Tecla de falar: responder a `Effect::CheckKey`, 1 vez por segundo com ela apertada | novo |
| `Effect::StartNode` (tentar de novo) e `Effect::Quit` (só depois de gravar) | novo |
| Traduzir `links()` do núcleo em `Event::Measure` a cada segundo, e em `Event::LinkGone` quando a pessoa some de lá | novo |
| Contar quando a janela aparece e some (`Event::WindowShown`) | `tray.rs` |
| Ligar o núcleo, com 3 tentativas, e repassar os eventos dele | `lib.rs` |
| Despedida do grupo ao sair **e** antes de instalar uma atualização, que encerra o processo na hora | `lib.rs` |
| Atualização: `latest.json` nos Releases, assinatura minisign, instalar com `/P` e abrir de novo | `tauri.conf.json`, `lib/api/updater.ts` |
| Instalador NSIS, com ícone, atalho e desinstalador | `tauri.conf.json` |
| Tecla global do teclado, reservada só enquanto precisa | `lib/api/shortcut.ts`, `lib.rs` |
| Botões laterais do mouse, sem tirar o clique do jogo | `mouse.rs` |
| Sons curtos, com prazo pra saída travada, e o medidor que diz se o som saiu | `sound.rs` |
| Microfone padrão do Windows, olhado a cada 2 s | `devices.rs` (passa a ser do `jambo-media`) |
| Nome e ícone no mixer de volume | `mixer.rs` (sem WebView2, o som já sai do nosso processo) |
| Registros: um arquivo por dia, 7 dias, com os filtros de hoje | `logs.rs` |
| Desempenho: uma linha a cada 10 s, com processador e memória | `metrics.rs`, `lib/callLog.ts` |
| Registro de queda, que precisa gravar antes de o processo morrer (`panic = "abort"`) | `problems.rs` |
| Exportar: zip em Downloads com resumo, registros e desempenho, sem IPs, usuário nem código, e abrir o Explorador nele | `commands.rs`, `diagnostics.rs` |
| No resumo: data, versão do app e do Windows e núcleos do processador (o resto vem em `Effect::Export`) | `commands.rs`, `lib/diagnostics.ts` |
| Abrir a pasta dos registros | `commands.rs` |
| Abrir "Data e hora" e "Privacidade do microfone" no Windows | `commands.rs` |
| De quem é o som de uma janela, e nunca levar o do app | `processes.rs`, `screen_sound.rs` |
| Saber se o PC tem internet (`Event::Internet`) | navegador (`online`, `offline`) |
| Erro inesperado vira aviso e vai pro registro | `lib/api/log.ts` |
| Copiar texto, escolher arquivo de imagem, reduzir a foto | navegador |
| Fontes embutidas | `main.ts` |
| Permissões, CSP e argumentos do navegador | `capabilities/default.json`, `tauri.conf.json`: sai |

## Testes de hoje e os equivalentes

Os de `call.test.ts` estão em `crates/jambo-app/src/tests/call.rs`, na mesma ordem e com quase o mesmo nome.

| Arquivo | Equivalente |
| --- | --- |
| `stores/call.test.ts` | `tests/call.rs`; "aplicar grava todos os campos" está em `tests/rest.rs` |
| `stores/updates.test.ts` | `updates.rs` |
| `alerts.test.ts` | `problems.rs` |
| `rtc/whoIsHere.test.ts` | `here.rs` |
| `rtc/linkStatus.test.ts`, `rtc/numbersText.test.ts` | `links.rs` |
| `rtc/mesh.test.ts`: jambo só de quem está no canal; pulso; `voiceUp`; `videoArriving` | `tests/media.rs` e `tests/call.rs`; o resto é negociação do WebRTC e sai |
| `rtc/speaker.test.ts`: na padrão se a saída sumiu; nunca dá erro; espera o aviso | `tests/call.rs`; tocar de verdade é do programa |
| `rtc/media.test.ts`: motivos da tela sem som, cancelar não avisa | `tests/call.rs`; de quem é a janela é da mídia |
| `rtc/audio.test.ts`: pedidos cruzados, fechar enquanto abre, desconectar | `tests/call.rs`; abrir e recuperar de verdade é do `jambo-media` |

Sem equivalente aqui:

- `api/contract.test.ts`: conferia os nomes dos comandos entre a tela e o Rust. Sem duas linguagens, o compilador faz.
- `rtc/sdp.test.ts` e `rtc/signals.test.ts`: mensagens do WebRTC, que sai.
- `rtc/metrics.test.ts`: lia as estatísticas do navegador. Os números passam a vir do `jambo-core`.
- `rtc/playback.test.ts`, `rtc/soundQueue.test.ts` e `rtc/screenSound.test.ts`: volume, fila e captura de som, que são
  do `jambo-media`.
- "A tecla do outro apaga sozinha em 7 s", em `mesh.test.ts`: existia porque a mensagem podia se perder. A trilha de
  controle nova não perde, e a queda da ligação apaga a borda em 5 s.

Os casos dos dois críticos estão em `tests/critica.rs`, `tests/dirigidos.rs`, `tests/cruel.rs` (respostas atrasadas,
repetidas e perdidas, ao acaso) e `tests/banda.rs` (quanto mandar, com o `meter.rs` do `jambo-core`).
