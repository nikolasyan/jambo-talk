//! Tudo o que pode dar errado e a pessoa precisa saber: o que houve, por quê e o que
//! fazer (ADR 0016). Problema de conexão com o grupo fica em `net.rs`; o do microfone, em
//! `mic.rs`; a dica da tela sem som, em `capture.rs`.

use std::{collections::BTreeMap, time::Duration};

use jambo_core::Problem;

/// Quanto um problema que se repete fica quieto depois de fechado.
const QUIET: Duration = Duration::from_secs(10 * 60);

/// Mais que isso taparia a chamada. Fechando um, aparece o seguinte.
const MAX_SHOWN: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProblemText {
    /// O que houve.
    pub title: &'static str,
    pub why: &'static str,
    /// O que a pessoa pode fazer.
    pub fix: &'static str,
    /// A causa não é conhecida: oferece "Exportar diagnóstico".
    pub report: bool,
    /// Pode se repetir sozinho: depois de fechado, fica um tempo sem voltar.
    pub repeats: bool,
}

/// Um texto que termina mandando exportar o diagnóstico.
macro_rules! export {
    ($start:literal) => {
        concat!(
            $start,
            "exporte o diagnóstico e mande pra quem cuida do app."
        )
    };
}

/// Cria o tipo, a lista de todos e o texto de cada um, pra nenhum ficar sem texto.
macro_rules! problems {
    ($( $id:ident $(+ $flag:ident)* { $title:expr, $why:expr, $fix:expr } )*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum ProblemId { $( $id, )* }

        impl ProblemId {
            pub const ALL: &'static [ProblemId] = &[ $( ProblemId::$id, )* ];

            pub fn text(self) -> ProblemText {
                match self {
                    $( ProblemId::$id => {
                        #[allow(unused_mut)]
                        let mut text = ProblemText {
                            title: $title,
                            why: $why,
                            fix: $fix,
                            report: false,
                            repeats: false,
                        };
                        $( text.$flag = true; )*
                        text
                    } )*
                }
            }
        }
    };
}

problems! {
    // Os que o núcleo e o programa percebem (`jambo_core::Problem`).
    Crashed + report {
        "O Jambo Talk fechou sozinho da última vez",
        "Foi um erro do próprio app, não seu.",
        export!("O motivo ficou guardado: ")
    }
    IdentityReset {
        "A galera vai te ver como uma pessoa nova",
        "O arquivo que identifica este PC estragou, e o app criou outro.",
        "Não precisa fazer nada. O seu antigo eu aparece offline na lista dos outros."
    }
    ProfileReset {
        "Seu nome, sua foto e o código do grupo se perderam",
        "O arquivo em que eles ficavam estragou.",
        "Preencha de novo. Se não lembrar do código do grupo, peça a um amigo."
    }
    GroupReset {
        "A lista de canais voltou ao começo",
        "O arquivo em que ela ficava estragou.",
        "Os canais voltam sozinhos quando um amigo ficar online."
    }
    GroupUnread {
        "Ainda não consegui abrir a lista de canais",
        "Outro programa, como um antivírus ou um backup, pode estar segurando o arquivo.",
        "Por enquanto aparece só o Geral, e o app tenta de novo sozinho. Se demorar, feche o app pelo ícone perto do relógio e abra de novo."
    }
    GroupsUnread {
        "Não consegui abrir a lista dos seus outros grupos",
        "O arquivo dela estragou, ou outro programa, como um antivírus, está segurando ele.",
        "O grupo em que você está continua normal. Feche o app pelo ícone perto do relógio e abra de novo. Se os outros não voltarem, entre neles com o código, que um amigo de lá tem."
    }
    NotSaving {
        "O app não está conseguindo salvar",
        "O disco pode estar cheio, ou um antivírus pode estar bloqueando.",
        "Libere espaço no disco ou libere o Jambo Talk no antivírus. O app tenta de novo, mas o que mudar nos canais pode se perder se ele fechar antes."
    }
    NoLog {
        "O registro de erros não ligou",
        "Não deu pra criar o arquivo dele. O disco pode estar cheio.",
        "As chamadas funcionam normalmente. Pra um erro futuro ficar registrado, libere espaço e abra o app de novo."
    }
    MicWatch + report {
        "O app não vai perceber se o microfone padrão mudar",
        "O Windows não deixou acompanhar essa troca.",
        "Se trocar de microfone no meio da chamada, escolha o novo em Ajustes › Áudio."
    }
    SpeakerWatch + report {
        "O app não vai perceber se a saída de som mudar",
        "O Windows não deixou acompanhar essa troca.",
        "Se trocar de fone ou de caixa no meio da chamada, escolha a nova em Ajustes › Áudio."
    }

    // Os da chamada e da interface.
    Unexpected + report + repeats {
        "Algo deu errado no app",
        "Foi um erro que o app não esperava, e alguma parte pode ter parado de responder.",
        export!("Se algo parou, saia do canal e entre de novo. Se continuar, ")
    }
    Screen + report {
        "Não consegui compartilhar a tela",
        "O Windows ou o programa escolhido não deixou capturar.",
        export!("Escolha outra janela ou a tela inteira. Se for um jogo em tela cheia, ponha ele em \"janela sem borda\". Se continuar, ")
    }
    ScreenClosed {
        "Essa janela não existe mais",
        "Ela fechou antes de o compartilhamento começar.",
        "Clique em compartilhar de novo e escolha outra janela ou a tela inteira."
    }
    ScreenStartMinimized {
        "Essa janela está minimizada",
        "O Windows não desenha uma janela minimizada, então não há o que mostrar.",
        "Abra ela, pode ser atrás das outras, e compartilhe de novo."
    }
    ScreenGone {
        "Sua tela parou de ser compartilhada",
        "O monitor escolhido foi desconectado ou desligado.",
        "Compartilhe de novo e escolha outra tela."
    }
    ScreenBroke + report {
        "Sua tela parou de ser compartilhada",
        "O app não conseguiu continuar pegando a imagem dela.",
        export!("Compartilhe de novo. Se repetir, ")
    }
    CameraGone {
        "Sua câmera desligou",
        "Ela foi desconectada.",
        "Confira o cabo e ligue ela de novo no app."
    }
    CameraTaken {
        "Sua câmera parou",
        "Outro programa começou a usar ela.",
        "Feche o outro programa e ligue a câmera de novo no app."
    }
    CameraBlocked {
        "O Windows bloqueou sua câmera",
        "A privacidade do Windows não deixa os programas usarem ela.",
        "Abra Configurações › Privacidade e segurança › Câmera, ligue \"Permitir que aplicativos da área de trabalho acessem a câmera\" e ligue ela de novo no app."
    }
    CameraBroke + report {
        "Sua câmera parou",
        "O app não conseguiu continuar com a imagem dela.",
        export!("Ligue ela de novo. Se repetir, desconecte e conecte o cabo. Se continuar, ")
    }
    MediaOut + report + repeats {
        "Sua voz, câmera ou tela pode não estar chegando pra alguém",
        "Uma das conexões não aceitou a troca.",
        export!("Se for a câmera ou a tela, desligue e ligue de novo. Se for a voz, saia do canal e entre outra vez. Se continuar, ")
    }
    StateUnsent + report + repeats {
        "A galera pode não ver o que você ligou ou desligou",
        "A parte de rede do app não respondeu quando avisei do seu microfone, câmera ou tela.",
        export!("O app tenta de novo sozinho. Se continuar, saia do canal e entre de novo. Se não resolver, ")
    }
    Leave + report {
        "Você ainda pode aparecer no canal",
        "A parte de rede do app não respondeu quando você saiu. Seu microfone já está desligado.",
        "Se um amigo ainda te vir lá, feche o app pelo ícone perto do relógio e abra de novo."
    }
    Signal + report + repeats {
        "A conexão com alguém do canal pode demorar",
        "Uma mensagem que liga vocês dois não saiu deste PC.",
        export!("O app tenta de novo sozinho. Se alguém continuar sem te ouvir, saia do canal e entre de novo. Se não resolver, ")
    }
    Noise + report {
        "A redução de ruído não ligou",
        "A parte do app que tira o ruído não abriu.",
        export!("Sua voz vai normalmente, só que com o ruído de fundo. Saia do canal e entre de novo. Se continuar, ")
    }
    NoiseStrong + repeats {
        "Troquei o supressor de ruído pro Padrão",
        "Este PC não deu conta do Forte, e a sua voz ia chegar picotada.",
        "Sua voz continua limpa, e não precisa fazer nada. Pra usar o Forte, feche programas pesados, saia do canal e entre de novo. Se repetir, deixe no Padrão em Ajustes › Áudio."
    }
    Gate + report {
        "\"Cortar sons baixos\" não ligou",
        "A parte do app que corta esses sons não abriu.",
        export!("Sua voz vai normalmente, sem o corte. Saia do canal e entre de novo. Se continuar, ")
    }
    MicDefault {
        "Usando o microfone padrão do Windows",
        "O que você escolheu em Ajustes não está conectado.",
        "Conecte ele de novo ou escolha outro em Ajustes › Áudio."
    }
    MicSwitch {
        "Não consegui trocar de microfone",
        "O novo aparelho não abriu.",
        "Escolha o microfone em Ajustes › Áudio e veja lá se a sua voz aparece no teste."
    }
    Speaker + repeats {
        "Não consegui usar a saída de som escolhida",
        "O Windows não deixou, então o som pode estar saindo por outro aparelho.",
        "Confira se o fone ou a caixa está conectado, ou escolha outra saída em Ajustes › Áudio."
    }
    SpeakerNone {
        "Você não está ouvindo ninguém",
        "O app não conseguiu abrir nenhuma saída de som: ou não há fone nem caixa conectados, ou o Windows não deixou usar.",
        "Conecte um fone ou uma caixa, ou escolha outra saída em Ajustes › Áudio. O app continua tentando, e o som volta sozinho."
    }
    Sounds + repeats {
        "Os sons do app não tocaram",
        "A saída de som não respondeu.",
        "Confira a saída em Ajustes › Áudio e use o botão de testar o som. Se não quiser esses sons, dá pra desligar lá também."
    }
    PttStuck {
        "Sua tecla de falar pode ter ficado presa ao app",
        "O Windows não deixou o app soltar ela.",
        "Se ela não funcionar em outros programas, feche o Jambo Talk pelo ícone perto do relógio e abra de novo."
    }
    SettingsLost {
        "Seus ajustes voltaram ao padrão",
        "O arquivo em que eles ficavam não abriu.",
        "Confira em Ajustes o microfone, a saída de som e a tecla de falar."
    }
    SettingsPart {
        "Alguns dos seus ajustes voltaram ao padrão",
        "O app não entendeu uma parte do que estava salvo: ela estragou, ou é de uma versão mais nova.",
        "O resto continua como estava. Confira em Ajustes o que mudou. Uma cópia do arquivo de antes ficou guardada."
    }
    SettingsBusy {
        "Ainda não consegui trazer seus ajustes antigos",
        "Outro programa está segurando o arquivo deles. Pode ser a versão antiga do Jambo Talk ainda aberta, um antivírus ou um backup.",
        "Por enquanto valem os padrões. Feche o app pelo ícone perto do relógio e abra de novo daqui a pouco. O que você mudar agora continua valendo."
    }
    SettingsUnsaved + repeats {
        "Seus ajustes não foram salvos",
        "O disco pode estar cheio.",
        "Eles valem até o app fechar. Libere espaço e mude o ajuste de novo pra salvar."
    }
    Update + repeats {
        "Não consegui baixar a atualização",
        "A internet caiu no meio, ou o GitHub não respondeu.",
        "O app tenta de novo em até 6 horas. Pra tentar já, use Ajustes › Sobre › Procurar atualizações."
    }
    LogsFolder + report {
        "Não consegui abrir a pasta dos logs",
        "O Explorador de Arquivos não respondeu.",
        "O diagnóstico tem os mesmos arquivos: exporte por aqui."
    }
    WindowsSettings {
        "Não consegui abrir as Configurações do Windows",
        "O Windows não respondeu ao pedido.",
        "Abra o menu Iniciar e procure por \"Data e hora\" ou por \"Privacidade do microfone\"."
    }
    NetTest + report {
        "Não consegui refazer o teste de conexão",
        "A parte de rede do app não respondeu.",
        export!("Feche o app pelo ícone perto do relógio e abra de novo. Se continuar, ")
    }

    // Os que só existem na versão toda em Rust.
    DevicesLost {
        "Não achei um aparelho que você tinha escolhido",
        "Ele pode estar desconectado, ou a versão antiga guardou a escolha de um jeito que esta não reconhece.",
        "No lugar dele vai o padrão do Windows. Confira o microfone, a câmera e a saída de som em Ajustes, e escolha de novo o que mudou."
    }
    DeviceList + report {
        "Não consegui ver todos os seus microfones, câmeras e saídas de som",
        "O Windows não respondeu quando o app pediu a lista, ou só mandou uma parte.",
        export!("O app segue com o que já sabia, ou com os padrões do Windows. Feche e abra Ajustes pra tentar de novo. Se continuar, ")
    }
    OldVersion + repeats {
        "Alguém do canal precisa atualizar o Jambo Talk",
        "A versão antiga não conversa com a nova, então vocês não se ouvem.",
        "Peça pra pessoa abrir Ajustes › Sobre, clicar em \"Procurar atualizações\" e reiniciar o app."
    }
    MyOldVersion + repeats {
        "Você precisa atualizar o Jambo Talk",
        "Alguém do canal está numa versão mais nova, que não conversa com a sua, então vocês não se ouvem.",
        "Abra Ajustes › Sobre, clique em \"Procurar atualizações\" e reinicie o app."
    }
    ScreenSoundLeak + repeats {
        "Cortei o som da sua tela",
        "A voz da galera estava indo junto com ele, e todo mundo se ouviria de volta.",
        "Compartilhe só a janela do jogo ou programa. Se você usa um mixer virtual, como Voicemeeter ou Sonar, tire o Jambo Talk dele."
    }
    NoSoundSplit {
        "Sua tela está indo sem som",
        "Este Windows não separou o som dela da voz da galera, e daria eco.",
        "Compartilhe só a janela do jogo ou programa, que o som dela pode ir. Se for o Windows 10, no 11 costuma funcionar."
    }
    ScreenSoundBroke + report {
        "Sua tela está indo sem som",
        "O som dela não abriu neste PC. A imagem continua indo.",
        export!("Pare de compartilhar e comece de novo. Se não voltar, escolha outra janela ou a tela inteira. Se continuar, ")
    }
    ScreenSoundFaint {
        "O som da sua tela está quase mudo pra galera",
        "Os programas estão com o volume baixo, no Windows ou neles mesmos. Você pode ouvir bem, porque o volume geral e o do fone não vão junto.",
        "Abra o Mixer de Volume do Windows e suba o programa até o máximo. Se ficar alto pra você, baixe no volume geral ou no fone."
    }
    NoTray + report {
        "O ícone perto do relógio não apareceu",
        "O Windows não deixou o app colocar ele lá. Sem o ícone, fechar a janela fecha o Jambo Talk e te tira da chamada.",
        export!("Pra continuar na chamada, minimize a janela em vez de fechar. Fechar e abrir o app costuma trazer o ícone de volta. Se não trouxer, ")
    }
    PartialEcho {
        "A galera pode ouvir o som do seu PC",
        "O Windows só deixou tirar do seu microfone a voz da galera, e não a música ou o jogo que tocam na caixa.",
        "Se alguém reclamar de eco, use fone de ouvido."
    }
    VoiceOut + report + repeats {
        "Sua voz não está saindo",
        "O app não conseguiu preparar o som do seu microfone pra enviar.",
        export!("Saia do canal e entre de novo. Se continuar, ")
    }
    VideoReduced + repeats {
        "Seu vídeo está indo com menos qualidade pra alguém",
        "A internet entre vocês parece não aguentar a imagem inteira, e a voz vem primeiro.",
        "A qualidade volta sozinha quando a internet melhorar. Pra ajudar, feche downloads ou escolha uma qualidade menor."
    }
    VideoStopped + repeats {
        "Sua câmera ou tela parou de ir pra alguém",
        "A internet entre vocês não está dando conta de tudo, e a voz vem primeiro.",
        "O vídeo volta sozinho quando a internet melhorar. Pra ajudar, feche downloads ou desligue a câmera ou a tela."
    }
    VideoHeld + report + repeats {
        "Sua câmera ou tela não está chegando em alguém",
        "O app só manda um vídeo quando sabe que ele cabe sem atrasar a voz, e agora não tem essa certeza.",
        export!("Espere um pouco: ele tenta de novo sozinho. Se não chegar, desligue e ligue a câmera ou a tela. Se continuar, ")
    }
    VideoRelay + repeats {
        "Pra alguém, seu vídeo vai só na versão leve",
        "Vocês não conseguiram se ligar direto, e o servidor do meio do caminho não aguenta a imagem inteira.",
        "O app continua procurando a ligação direta sozinho. Se um dos dois usa VPN, 4G ou Wi-Fi de empresa, tente outra rede. A voz continua normal."
    }
    BadPeer + report + repeats {
        "Desliguei a conexão com alguém do canal",
        "O app dessa pessoa mandou dados estragados várias vezes seguidas.",
        export!("Peça pra ela atualizar e abrir o app de novo. Se continuar, ")
    }
    OpenTwice + repeats {
        "Alguém do canal está com o Jambo Talk aberto em dois PCs",
        "Os dois usam o mesmo perfil, e você só ouve um deles por vez.",
        "Peça pra essa pessoa fechar o app em um dos PCs. Se são duas pessoas, uma copiou a pasta do app da outra: quem copiou precisa apagar a dela e entrar no grupo como pessoa nova."
    }
    SelfTwice + repeats {
        "O seu perfil está aberto em outro PC",
        "O Jambo Talk de lá usa a mesma pasta de dados que este, e cada pessoa só consegue falar com um dos dois.",
        "Feche o app no outro PC. Se ele é de outra pessoa, a pasta foi copiada: nele, apague a pasta do Jambo Talk e entre no grupo como pessoa nova."
    }
    VideoCard + report + repeats {
        "A placa de vídeo reiniciou",
        "O driver dela travou ou foi atualizado, e a imagem parou por um instante.",
        export!("A imagem volta sozinha em alguns segundos, e às vezes o Jambo Talk precisa se fechar e abrir de novo, também sozinho. Se ela não voltar, desligue e ligue a câmera ou a tela. Se repetir, atualize o driver da placa e ")
    }
    CameBack + repeats {
        "O Jambo Talk se reabriu sozinho",
        "A placa de vídeo reiniciou ou o app deu um erro, e ele precisou recomeçar.",
        "Você já voltou pro mesmo canal. A câmera e a tela não voltam sozinhas: ligue de novo se quiser."
    }
    CameBackOut + report + repeats {
        "O Jambo Talk se reabriu sozinho, fora do canal",
        "Ele caiu várias vezes seguidas. Costuma ser o driver da placa de vídeo.",
        export!("Entre no canal de novo quando quiser. Se repetir, atualize o driver da placa, ")
    }
    VideoNoCard + repeats {
        "Seu vídeo está indo em 720p, a 30 quadros",
        "A placa de vídeo não está comprimindo a imagem, e o processador só dá conta disso.",
        "Não precisa fazer nada. Pra voltar à qualidade escolhida, feche outros programas que gravam ou transmitem a tela, ou atualize o driver da placa."
    }
    VideoSlow + repeats {
        "Baixei a qualidade do seu vídeo",
        "Este PC não estava conseguindo preparar todos os quadros da câmera ou da tela.",
        "Feche programas pesados e ligue a câmera ou a tela de novo pra voltar à qualidade escolhida."
    }
    ScreenMinimized + repeats {
        "A galera não está vendo sua tela",
        "A janela que você compartilha está minimizada, e o Windows para de desenhar ela.",
        "Abra a janela, pode ser atrás das outras: a imagem volta sozinha."
    }
    ScreenExclusive + repeats {
        "A galera não está vendo sua tela",
        "Um jogo tomou a tela só pra ele, e o Windows não entrega a imagem.",
        "Nas opções do jogo, troque \"tela cheia\" por \"janela sem borda\": a imagem volta sozinha."
    }
    ScreenBlocked + repeats {
        "A galera está vendo sua tela parada",
        "O Windows não está deixando o app copiar a tela. Acontece com um pedido de administrador aberto ou com o PC bloqueado.",
        "Responda ao pedido do Windows: a imagem volta sozinha. Se não voltar, compartilhe a tela de novo."
    }
    PictureUnreadable + report + repeats {
        "Não consigo mostrar a imagem de alguém",
        "Ela está chegando, mas este PC não conseguiu abrir.",
        export!("Peça pra pessoa desligar e ligar a câmera ou a tela. Se continuar, atualize o driver da sua placa de vídeo e ")
    }
}

impl From<Problem> for ProblemId {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::IdentityReset => Self::IdentityReset,
            Problem::ProfileReset => Self::ProfileReset,
            Problem::GroupReset => Self::GroupReset,
            Problem::GroupUnread => Self::GroupUnread,
            Problem::GroupsUnread => Self::GroupsUnread,
            Problem::NotSaving => Self::NotSaving,
            Problem::Crashed => Self::Crashed,
            Problem::NoLog => Self::NoLog,
            Problem::MicWatch => Self::MicWatch,
            // Um que o núcleo ganhe antes de ter texto aqui não pode sumir calado.
            #[allow(unreachable_patterns)]
            _ => Self::Unexpected,
        }
    }
}

/// Os avisos de erro que estão na tela.
#[derive(Debug, Default)]
pub struct Alerts {
    list: Vec<ProblemId>,
    closed: BTreeMap<ProblemId, Duration>,
}

impl Alerts {
    /// Do mais novo pro mais velho, sem repetir.
    pub fn list(&self) -> &[ProblemId] {
        &self.list
    }

    /// Os que cabem na tela, e quantos ficaram de fora ("E mais 3: feche um pra ver.").
    pub fn shown(&self) -> (&[ProblemId], usize) {
        let fit = self.list.len().min(MAX_SHOWN);
        (&self.list[..fit], self.list.len() - fit)
    }

    /// Avisa. Não muda nada se o mesmo aviso já está na tela.
    pub(crate) fn show(&mut self, id: ProblemId, now: Duration) {
        self.add(id, id.text().repeats, now);
    }

    /// Avisa o que as telas ou o programa perceberam. Eles podem contar a mesma coisa sem
    /// parar, então todo aviso fechado fica um tempo quieto, menos os que são a resposta de
    /// um clique.
    pub(crate) fn report(&mut self, id: ProblemId, now: Duration) {
        let clicked = matches!(id, ProblemId::LogsFolder | ProblemId::WindowsSettings);
        self.add(id, !clicked, now);
    }

    fn add(&mut self, id: ProblemId, repeats: bool, now: Duration) {
        if self.list.contains(&id) {
            return;
        }
        let quiet = |at: &Duration| now.saturating_sub(*at) < QUIET;
        if repeats && self.closed.get(&id).is_some_and(quiet) {
            return;
        }
        tracing::warn!("avisando a pessoa: {id:?}");
        self.list.insert(0, id);
    }

    /// A pessoa fechou o aviso.
    pub(crate) fn close(&mut self, id: ProblemId, now: Duration) {
        self.closed.insert(id, now);
        self.solved(id);
    }

    /// O problema acabou: tira o aviso, e ele pode voltar se falhar outra vez.
    pub(crate) fn solved(&mut self, id: ProblemId) {
        self.list.retain(|other| *other != id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const START: Duration = Duration::from_secs(1);

    #[test]
    fn cada_um_diz_o_que_houve_por_que_e_o_que_fazer() {
        for id in ProblemId::ALL {
            let text = id.text();
            assert!(
                !text.title.is_empty() && !text.title.ends_with('.'),
                "{id:?}"
            );
            for part in [text.why, text.fix] {
                assert!(part.starts_with(char::is_uppercase), "{id:?}: {part}");
                assert!(part.ends_with('.'), "{id:?}: {part}");
            }
            // Quem manda exportar tem que ter o botão.
            assert!(!text.fix.contains("exporte") || text.report, "{id:?}");
        }
    }

    #[test]
    fn nao_repete_o_que_esta_na_tela_e_o_mais_novo_vem_primeiro() {
        let mut alerts = Alerts::default();
        for id in [ProblemId::Screen, ProblemId::Noise, ProblemId::Screen] {
            alerts.show(id, START);
        }
        assert_eq!(alerts.list(), [ProblemId::Noise, ProblemId::Screen]);
        alerts.close(ProblemId::Noise, START);
        assert_eq!(alerts.list(), [ProblemId::Screen]);
    }

    #[test]
    fn fechado_o_que_se_repete_da_um_tempo_e_o_que_foi_um_clique_volta_na_hora() {
        let mut alerts = Alerts::default();
        for id in [ProblemId::Sounds, ProblemId::Screen] {
            alerts.show(id, START);
            alerts.close(id, START);
            alerts.show(id, START);
        }
        assert_eq!(alerts.list(), [ProblemId::Screen]);
        alerts.show(ProblemId::Sounds, START + Duration::from_secs(9 * 60));
        assert_eq!(alerts.list(), [ProblemId::Screen]);
        alerts.show(ProblemId::Sounds, START + Duration::from_secs(11 * 60));
        assert_eq!(alerts.list(), [ProblemId::Sounds, ProblemId::Screen]);
    }

    #[test]
    fn resolveu_e_falhou_de_novo_avisa_de_novo() {
        let mut alerts = Alerts::default();
        alerts.show(ProblemId::StateUnsent, START);
        alerts.solved(ProblemId::StateUnsent);
        assert!(alerts.list().is_empty());
        alerts.show(ProblemId::StateUnsent, START);
        assert_eq!(alerts.list(), [ProblemId::StateUnsent]);
    }

    #[test]
    fn so_dois_por_vez_na_tela() {
        let mut alerts = Alerts::default();
        for id in [ProblemId::Screen, ProblemId::Noise, ProblemId::Gate] {
            alerts.show(id, START);
        }
        assert_eq!(
            alerts.shown(),
            (&[ProblemId::Gate, ProblemId::Noise][..], 1)
        );
    }
}
