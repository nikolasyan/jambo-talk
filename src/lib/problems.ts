/**
 * Tudo o que pode dar errado e a pessoa precisa saber, com o motivo e o que fazer.
 *
 * Regra do app: nada falha em silêncio. Recurso novo que pode falhar ganha uma entrada
 * aqui, e quem falha chama `alerts.show`. Problema de conexão com o grupo fica em
 * `netText.ts`; o do microfone e o da tela sem som, em `stores/call.svelte.ts`.
 */
import type { Problem } from "./api";

export type ProblemText = {
  /** O que houve. */
  title: string;
  why: string;
  /** O que a pessoa pode fazer. */
  fix: string;
  /** A causa não é conhecida: oferece "Exportar diagnóstico". */
  report?: true;
  /** Pode se repetir sozinho: depois de fechado, fica um tempo sem voltar. */
  repeats?: true;
};

const EXPORT = "exporte o diagnóstico e mande pra quem cuida do app.";

/** Os que o Rust percebe (`Problem`, em `jambo-core/src/views.rs`). */
const FROM_RUST: Record<Problem, ProblemText> = {
  crashed: {
    title: "O Jambo Talk fechou sozinho da última vez",
    why: "Foi um erro do próprio app, não seu.",
    fix: `O motivo ficou guardado: ${EXPORT}`,
    report: true,
  },
  identity_reset: {
    title: "A galera vai te ver como uma pessoa nova",
    why: "O arquivo que identifica este PC estragou, e o app criou outro.",
    fix: "Não precisa fazer nada. O seu antigo eu aparece offline na lista dos outros.",
  },
  profile_reset: {
    title: "Seu nome, sua foto e o código do grupo se perderam",
    why: "O arquivo em que eles ficavam estragou.",
    fix: "Preencha de novo. Se não lembrar do código do grupo, peça a um amigo.",
  },
  group_reset: {
    title: "A lista de canais voltou ao começo",
    why: "O arquivo em que ela ficava estragou.",
    fix: "Os canais voltam sozinhos quando um amigo ficar online.",
  },
  group_unread: {
    title: "Ainda não consegui abrir a lista de canais",
    why: "Outro programa, como um antivírus ou um backup, pode estar segurando o arquivo.",
    fix: "Por enquanto aparece só o Geral, e o app tenta de novo sozinho. Se demorar, feche o app pelo ícone perto do relógio e abra de novo.",
  },
  groups_unread: {
    title: "Não consegui abrir a lista dos seus outros grupos",
    why: "O arquivo dela estragou, ou outro programa, como um antivírus, está segurando ele.",
    fix: "O grupo em que você está continua normal. Feche o app pelo ícone perto do relógio e abra de novo. Se os outros não voltarem, entre neles com o código, que um amigo de lá tem.",
  },
  not_saving: {
    title: "O app não está conseguindo salvar",
    why: "O disco pode estar cheio, ou um antivírus pode estar bloqueando.",
    fix: "Libere espaço no disco ou libere o Jambo Talk no antivírus. O app tenta de novo, mas o que mudar nos canais pode se perder se ele fechar antes.",
  },
  no_log: {
    title: "O registro de erros não ligou",
    why: "Não deu pra criar o arquivo dele. O disco pode estar cheio.",
    fix: "As chamadas funcionam normalmente. Pra um erro futuro ficar registrado, libere espaço e abra o app de novo.",
  },
  mic_watch: {
    title: "O app não vai perceber se o microfone padrão mudar",
    why: "O Windows não deixou acompanhar essa troca.",
    fix: "Se trocar de microfone no meio da chamada, escolha o novo em Ajustes › Áudio.",
    report: true,
  },
};

/** Os que a tela percebe. */
const FROM_SCREEN = {
  unexpected: {
    title: "Algo deu errado no app",
    why: "Foi um erro que o app não esperava, e alguma parte pode ter parado de responder.",
    fix: `Se algo parou, saia do canal e entre de novo. Se continuar, ${EXPORT}`,
    report: true,
    repeats: true,
  },
  screen: {
    title: "Não consegui compartilhar a tela",
    why: "O Windows ou o programa escolhido não deixou capturar.",
    fix: `Escolha outra janela ou a tela inteira. Se for um jogo em tela cheia, ponha ele em "janela sem borda". Se continuar, ${EXPORT}`,
    report: true,
  },
  camera_gone: {
    title: "Sua câmera desligou",
    why: "Ela foi desconectada, ou outro programa tomou ela.",
    fix: "Confira o cabo, feche outros programas que usam a câmera e ligue ela de novo no app.",
  },
  media_out: {
    title: "Sua voz, câmera ou tela pode não estar chegando pra alguém",
    why: "Uma das conexões não aceitou a troca.",
    fix: `Se for a câmera ou a tela, desligue e ligue de novo. Se for a voz, saia do canal e entre outra vez. Se continuar, ${EXPORT}`,
    report: true,
    repeats: true,
  },
  state_unsent: {
    title: "A galera não viu o que você ligou ou desligou",
    why: "Não consegui avisar o canal sobre o seu microfone, câmera ou tela.",
    fix: `Saia do canal e entre de novo. Se continuar, ${EXPORT}`,
    report: true,
    repeats: true,
  },
  leave: {
    title: "Você ainda pode aparecer no canal",
    why: "O app não conseguiu avisar o grupo que você saiu. Seu microfone já está desligado.",
    fix: "Se um amigo ainda te vir lá, feche o app pelo ícone perto do relógio e abra de novo.",
    report: true,
  },
  signal: {
    title: "A conexão com alguém do canal pode demorar",
    why: "Uma mensagem que liga vocês dois não saiu deste PC.",
    fix: `O app tenta de novo sozinho. Se alguém continuar sem te ouvir, saia do canal e entre de novo. Se não resolver, ${EXPORT}`,
    report: true,
    repeats: true,
  },
  noise: {
    title: "A redução de ruído não ligou",
    why: "A parte do app que tira o ruído não abriu.",
    fix: `Sua voz vai normalmente, só que com o ruído de fundo. Saia do canal e entre de novo. Se continuar, ${EXPORT}`,
    report: true,
  },
  gate: {
    title: '"Cortar sons baixos" não ligou',
    why: "A parte do app que corta esses sons não abriu.",
    fix: `Sua voz vai normalmente, sem o corte. Saia do canal e entre de novo. Se continuar, ${EXPORT}`,
    report: true,
  },
  mic_default: {
    title: "Usando o microfone padrão do Windows",
    why: "O que você escolheu em Ajustes não está conectado.",
    fix: "Conecte ele de novo ou escolha outro em Ajustes › Áudio.",
  },
  mic_switch: {
    title: "Não consegui trocar de microfone",
    why: "O novo aparelho não abriu.",
    fix: "Escolha o microfone em Ajustes › Áudio e veja lá se a sua voz aparece no teste.",
  },
  speaker: {
    title: "Não consegui usar a saída de som escolhida",
    why: "O Windows não deixou, então o som pode estar saindo por outro aparelho.",
    fix: "Confira se o fone ou a caixa está conectado, ou escolha outra saída em Ajustes › Áudio.",
    repeats: true,
  },
  sounds: {
    title: "Os sons do app não tocaram",
    why: "A saída de som não respondeu.",
    fix: "Confira a saída em Ajustes › Áudio e use o botão de testar o som. Se não quiser esses sons, dá pra desligar lá também.",
    repeats: true,
  },
  ptt_stuck: {
    title: "Sua tecla de falar pode ter ficado presa ao app",
    why: "O Windows não deixou o app soltar ela.",
    fix: "Se ela não funcionar em outros programas, feche o Jambo Talk pelo ícone perto do relógio e abra de novo.",
  },
  quality: {
    title: "A qualidade do vídeo não mudou",
    why: "A câmera ou a tela não aceitou a nova qualidade.",
    fix: "Desligue a câmera ou a tela e ligue de novo, ou escolha outra qualidade.",
  },
  settings_lost: {
    title: "Seus ajustes voltaram ao padrão",
    why: "O que estava salvo não abriu.",
    fix: "Confira em Ajustes o microfone, a saída de som e a tecla de falar.",
  },
  settings_unsaved: {
    title: "Seus ajustes não foram salvos",
    why: "O disco pode estar cheio.",
    fix: "Eles valem até o app fechar. Libere espaço e mude o ajuste de novo pra salvar.",
    repeats: true,
  },
  update: {
    title: "Não consegui baixar a atualização",
    why: "A internet caiu no meio, ou o GitHub não respondeu.",
    fix: "O app tenta de novo em até 6 horas. Pra tentar já, use Ajustes › Sobre › Procurar atualizações.",
    repeats: true,
  },
  logs_folder: {
    title: "Não consegui abrir a pasta dos logs",
    why: "O Explorador de Arquivos não respondeu.",
    fix: "O diagnóstico tem os mesmos arquivos: exporte por aqui.",
    report: true,
  },
  windows_settings: {
    title: "Não consegui abrir as Configurações do Windows",
    why: "O Windows não respondeu ao pedido.",
    fix: 'Abra o menu Iniciar e procure por "Data e hora" ou por "Privacidade do microfone".',
  },
  net_test: {
    title: "Não consegui refazer o teste de conexão",
    why: "A parte de rede do app não respondeu.",
    fix: `Feche o app pelo ícone perto do relógio e abra de novo. Se continuar, ${EXPORT}`,
    report: true,
  },
} satisfies Record<string, ProblemText>;

export type ProblemId = Problem | keyof typeof FROM_SCREEN;

export const PROBLEMS: Record<ProblemId, ProblemText> = { ...FROM_RUST, ...FROM_SCREEN };
