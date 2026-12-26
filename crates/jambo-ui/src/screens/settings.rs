//! Ajustes. Áudio, vídeo e interface mudam uma cópia e só valem no "Aplicar", que confirma o
//! que deu certo e explica o que falhou. Grupo e Sobre são ações na hora.

use iced::{
    widget::{column, container, row, space, text_input},
    Alignment, Length, Padding,
};
use jambo_app::{
    settings::{
        Denoise, Device, Echo, Quality, VideoPreset, VoiceMode, GATE_MAX, GATE_MIN,
        MAX_CHANNEL_VOLUME, MAX_MIC_VOLUME, VOLUME_STEP,
    },
    texts,
    updates::CheckResult,
    Action, App, Field, MicTest, View, Whose,
};
use jambo_core::{sounds::Which, OtherGroup};

use super::{
    dialogs::{radio, tick},
    export::export,
    parts::*,
};
use crate::{
    art::Icon,
    draft::{Change, GroupStep, OtherStep, Settings, Tab},
    theme::{self, *},
    ui::{code_ok, Local, Menu, Message, Select, Ui, CODE_FIELD},
    widgets::{anchor::Place, catch::Catch, icon, meter::Meter, Anchor, Face, Line, Press, Range},
};

const REFUSED_KEY: &str = "Essa tecla não serve: o Windows não segura pro app as de mídia, de volume e outras especiais. Aperte outra, como F8 ou uma do teclado numérico.";

pub fn settings<'a>(ui: &'a Ui, app: &'a App, s: &'a Settings) -> El<'a> {
    let tabs = Tab::ALL.into_iter().map(|(tab, label)| {
        let (back, color) = if s.tab == tab {
            (SELECTED, INK)
        } else {
            (CLEAR, MUTED)
        };
        let face = Face::new(back, 8.0).text(color).hover(RAISED);
        Press::new(Line::new(label, 14.0).font(BOLD), face)
            .left()
            .width(Length::Fill)
            .height(38.0)
            .padding(sides(0.0, 12.0))
            .on_press(Message::from(Local::Tab(tab)))
            .into()
    });
    let tabs = container(column(tabs).spacing(4))
        .width(147)
        .padding(sides(16.0, 12.0));
    let content = match s.tab {
        Tab::Group => group(app, s),
        Tab::Audio => audio(ui, app, s),
        Tab::Video => video(ui, app, s),
        Tab::Interface => interface(s),
        Tab::About => about(app),
    };
    let content = scroll(container(content).padding(sides(20.0, 24.0)))
        .width(Length::Fill)
        .height(Length::Fill)
        // Cada assunto começa do topo.
        .id(iced::advanced::widget::Id::from(format!(
            "ajustes-{:?}",
            s.tab
        )));
    let all = column![
        row![tabs, vertical_rule(LINE_SOFT), content].height(Length::Fill),
        rule(LINE_SOFT),
        foot(app, s)
    ];
    let panel = Panel {
        title: "Ajustes",
        subtitle: None,
        width: 700.0,
        height: Some(620.0),
        compact: false,
        on_close: Local::CloseSettings.into(),
    }
    .show(all);
    // Gravando, a tecla é só daqui: nem o botão com o foco nem a janelinha recebem ela.
    Catch::new(panel, s.recording, |key| match key {
        Ok(key) => Local::Change(Change::Key(key)).into(),
        Err(_) => Local::KeyRefused.into(),
    })
    .into()
}

fn foot<'a>(app: &'a App, s: &Settings) -> El<'a> {
    let dirty = s.dirty(app);
    let applying = app.panel.applying;
    let result = |text: String, color| theme::body(text, 13.0).color(color).width(Length::Fill);
    let unapplied = "Tem mudança sem aplicar.";
    let apply = |label, local: Local, on: bool| {
        let face = Face::new(JAMBO, PILL).text(WHITE).off(0.45);
        Press::new(Line::new(label, 14.0).font(BOLD), face)
            .height(40.0)
            .padding(sides(0.0, 22.0))
            .on_press(on.then(|| Message::from(local)))
    };
    let line = if s.leaving && dirty {
        row![
            result(unapplied.into(), MUTED),
            ghost("Descartar", 40.0, 16.0, 14.0).on_press(Message::from(Action::CloseSettings)),
            apply("Aplicar e fechar", Local::ApplyAndClose, !applying),
        ]
    } else {
        let failures = app.panel.errors.len();
        let (text, color) = if applying {
            ("Aplicando…".into(), MUTED)
        } else if let Some(text) = app.apply_text() {
            (text, if failures > 0 { PINK_SOFT } else { LEAF })
        } else if dirty {
            (unapplied.into(), MUTED)
        } else {
            (String::new(), MUTED)
        };
        row![
            result(text, color),
            apply("Aplicar", Local::Apply, dirty && !applying)
        ]
    };
    container(line.spacing(12).align_y(Alignment::Center))
        .width(Length::Fill)
        .height(68)
        .padding(sides(12.0, 24.0))
        .align_y(Alignment::Center)
        .into()
}

fn change(change: Change) -> Message {
    Local::Change(change).into()
}

fn page<'a>() -> iced::widget::Column<'a, Message> {
    column![].spacing(16).width(Length::Fill)
}

fn switch<'a>(on: bool, title: &'a str, text: &'a str, to: fn(bool) -> Change) -> El<'a> {
    let words = column![
        theme::bold(title, 13.0),
        theme::body(text, 11.0).color(MUTED)
    ]
    .spacing(2)
    .width(Length::Fill);
    let line = row![tick(on), words].spacing(12);
    Press::new(line, Face::new(RAISED, 10.0).text(INK_SOFT))
        .left()
        .width(Length::Fill)
        .padding(12)
        .on_press(change(to(!on)))
        .into()
}

fn option<'a>(on: bool, title: &'a str, text: &'a str, to: Change) -> El<'a> {
    let words = column![
        theme::bold(title, 13.0).color(INK_SOFT),
        theme::body(text, 11.0).color(MUTED)
    ]
    .spacing(2)
    .width(Length::Fill);
    let line = row![radio(on), words].spacing(12);
    Press::new(line, Face::bare(6.0))
        .left()
        .width(Length::Fill)
        .on_press(change(to))
        .into()
}

/// Um grupo de escolhas, com o título na borda.
fn choices<'a>(title: &'a str, content: impl Into<El<'a>>) -> El<'a> {
    let inside = container(content)
        .width(Length::Fill)
        .padding(Padding::new(12.0).top(16))
        .style(surface(CLEAR, Some(LINE_SOFT), 10.0));
    let inside = container(inside).padding(Padding::ZERO.top(9));
    let title = container(Line::new(title, 13.0).font(SEMI).color(INK_SOFT))
        .padding(sides(0.0, 6.0))
        .style(surface(SIDE, None, 0.0));
    let title = container(title).padding(Padding::ZERO.left(12));
    iced::widget::stack![inside, title].into()
}

// ——— Listas ———

/// Uma linha da lista: o texto e o que ela muda.
struct Choice {
    label: String,
    change: Change,
    on: bool,
}

/// Uma lista que abre embaixo do campo. As setas trocam sem abrir.
fn select<'a>(ui: &'a Ui, which: Select, choices: Vec<Choice>) -> El<'a> {
    let now = choices.iter().position(|c| c.on);
    let label = now.map(|at| choices[at].label.clone()).unwrap_or_default();
    let line = row![
        Line::new(label, 14.0).fill(),
        icon(Icon::ChevronDown, 16.0, MUTED)
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let changes: Vec<Change> = choices.iter().map(|c| c.change.clone()).collect();
    let menu = Menu::Select(which);
    let open = ui.menu.as_ref() == Some(&menu);
    let field = Press::new(line, Face::new(BG, 8.0).line(FIELD_LINE).text(INK))
        .left()
        .width(Length::Fill)
        .height(42.0)
        .padding(Padding::from([0.0, 14.0]).left(12))
        .on_press(Message::from(Local::Menu(menu)))
        .on_arrow(move |step| {
            let at = now.unwrap_or(0).checked_add_signed(step as isize)?;
            changes.get(at).cloned().map(self::change)
        });
    let list = open.then(|| {
        let items = choices.into_iter().map(|c| {
            let back = if c.on { RAISED } else { CLEAR };
            let check = opt(c.on.then(|| icon(Icon::Check, 14.0, LEAF)));
            let line = row![container(check).width(16), Line::new(c.label, 14.0).fill()]
                .spacing(8)
                .align_y(Alignment::Center);
            Press::new(line, Face::new(back, 6.0).hover(RAISED).text(INK))
                .left()
                .width(Length::Fill)
                .height(36.0)
                .padding(sides(0.0, 8.0))
                .on_press(chosen(self::change(c.change)))
                .into()
        });
        let items = container(column(items).spacing(2)).padding(6);
        container(scroll(items))
            .max_height(260)
            .style(floating(SIDE, LINE, 10.0))
            .into()
    });
    Anchor::new(field, list, Place::Below, Local::CloseMenu.into()).into()
}

fn device<'a>(ui: &'a Ui, app: &'a App, s: &Settings, which: Select) -> El<'a> {
    let all = app.devices();
    let prefs = app.prefs();
    let (title, what, list, draft, saved, field): (_, _, &[Device], _, _, _) = match which {
        Select::Mic => (
            "Microfone",
            "Microfone",
            &all.mics,
            &s.prefs.mic_id,
            &prefs.mic_id,
            Field::Mic,
        ),
        Select::Speaker => (
            "Saída de som",
            "Saída",
            &all.speakers,
            &s.prefs.speaker_id,
            &prefs.speaker_id,
            Field::Speaker,
        ),
        _ => (
            "Câmera",
            "Câmera",
            &all.cams,
            &s.prefs.cam_id,
            &prefs.cam_id,
            Field::Cam,
        ),
    };
    let to = |id| match which {
        Select::Mic => Change::Mic(id),
        Select::Speaker => Change::Speaker(id),
        _ => Change::Cam(id),
    };
    let choice = |label, id: Option<&str>| Choice {
        label,
        change: to(id.map(str::to_owned)),
        on: draft.as_deref() == id,
    };
    let mut choices = vec![choice("Padrão do Windows".into(), None)];
    choices.extend(list.iter().enumerate().map(|(i, d)| {
        let label = if d.name.is_empty() {
            format!("{what} {}", i + 1)
        } else {
            d.name.clone()
        };
        choice(label, Some(&d.id))
    }));
    if let Some(id) = draft
        .as_deref()
        .filter(|id| list.iter().all(|d| d.id != *id))
    {
        // Vazia, a lista pode só não ter chegado, ou não ter dado pra ler.
        let label = if list.is_empty() {
            format!("{what}: o que você escolheu (não sei se está conectado)")
        } else {
            format!("{what}: o aparelho escolhido não está conectado")
        };
        choices.push(choice(label, Some(id)));
    }
    // O que vale agora pode não ser o escolhido: ele pode ter sido desconectado. Enquanto a
    // escolha não é aplicada, isto não diz nada sobre ela.
    let in_use = match which {
        _ if draft != saved => None,
        Select::Mic if app.call.mic.on => Some(app.call.mic.label.as_str()),
        Select::Speaker if app.speaker_missing() => {
            Some("a saída padrão do Windows, até a escolhida voltar")
        }
        _ => None,
    };
    let in_use = in_use.filter(|name| !name.is_empty());
    let error = app.panel.errors.get(&field);
    let all = column![select(ui, which, choices)]
        .push(in_use.map(|name| help(format!("Usando agora: {name}"))))
        .push(error.map(|e| error_text(e.as_str(), 12.0)))
        .spacing(8);
    labeled(title, all)
}

fn quality<'a>(
    ui: &'a Ui,
    which: Select,
    value: Quality,
    preset: fn(Quality) -> VideoPreset,
    to: fn(Quality) -> Change,
) -> El<'a> {
    let choices = Quality::ALL.into_iter().map(|q| {
        let preset = preset(q);
        Choice {
            label: format!("{} · {}", preset.label, preset.hint),
            change: to(q),
            on: q == value,
        }
    });
    select(ui, which, choices.collect())
}

// ——— Áudio ———

fn audio<'a>(ui: &'a Ui, app: &'a App, s: &'a Settings) -> El<'a> {
    let p = &s.prefs;
    let percent = (p.mic_volume * 100.0).round();
    let volume = Range::new(
        (0.0, MAX_MIC_VOLUME * 100.0),
        VOLUME_STEP as f32,
        percent,
        |percent| change(Change::MicVolume(percent)),
    );
    let volume = column![
        Line::new(format!("Volume do seu microfone · {percent}%"), 13.0)
            .font(SEMI)
            .color(INK_SOFT),
        volume
    ]
    .spacing(8);

    let echo = Echo::ALL.into_iter().map(|echo| {
        option(
            p.echo == echo,
            echo.label(),
            echo.hint(),
            Change::Echo(echo),
        )
    });
    let denoise = Denoise::ALL.into_iter().map(|which| {
        option(
            p.denoise == which,
            which.label(),
            which.hint(),
            Change::Denoise(which),
        )
    });
    let cut = p.cut_quiet.then(|| gate(p.gate_threshold));
    let mut all = page()
        .push(device(ui, app, s, Select::Mic))
        .push(mic_test(app, s))
        .push(volume)
        .push(switch(
            p.noise_suppression,
            "Supressor de ruído",
            "Tira ventilador, teclado e barulho de fundo da sua voz.",
            Change::Noise,
        ))
        .push(
            p.noise_suppression
                .then(|| choices("Qual supressor", column(denoise).spacing(10))),
        )
        .push(switch(
            p.cut_quiet,
            "Cortar sons baixos",
            "Fecha o microfone quando o som é baixo demais pra ser fala, como mastigação. Desligado, ele capta tudo.",
            Change::CutQuiet,
        ))
        .push(cut)
        .push(choices("Tirar o eco da galera", column(echo).spacing(10)))
        .push(device(ui, app, s, Select::Speaker))
        .push(sound_test(app, s));
    all = all
        .push(switch(
            p.channel_sounds,
            "Som de entrada e saída",
            "Toca um aviso curto quando alguém entra ou sai do canal em que você está.",
            Change::ChannelSounds,
        ))
        .push(p.channel_sounds.then(|| channel_volume(app, s)))
        .push(p.channel_sounds.then(|| {
            switch(
                p.group_sounds,
                "Usar os sons do grupo",
                "O aviso é o que a galera escolheu em Ajustes, na aba Grupo. Desligado, você ouve os do app, e nada muda pros outros. Um som só seu, escolhido lá, toca de qualquer jeito.",
                Change::GroupSounds,
            )
        }))
        .push(switch(
            p.touch_sounds,
            "Sons de interação",
            "Sons curtos ao ligar e desligar coisas, ao abrir uma tela, quando alguém do canal começa a compartilhar a dele, quando acaba a que você estava vendo e quando alguém começa ou para de ver a sua.",
            Change::TouchSounds,
        ))
        .push(choices("Modo de voz", voice(app, s)));
    all.into()
}

/// O volume dos avisos de entrada e saída, só neste PC, e como eles ficam.
fn channel_volume<'a>(app: &App, s: &Settings) -> El<'a> {
    let p = &s.prefs;
    let percent = (p.channel_volume * 100.0).round();
    let volume = Range::new(
        (0.0, MAX_CHANNEL_VOLUME * 100.0),
        VOLUME_STEP as f32,
        percent,
        |percent| change(Change::ChannelVolume(percent)),
    );
    let (group, volume_now) = (p.group_sounds, p.channel_volume);
    let hear = |label, which| {
        small(label).on_press(Message::from(Action::HearSound {
            which,
            from: app.sound_from(which, group),
            volume: volume_now,
        }))
    };
    let about = "Só muda pra você. No zero, não toca.";
    column![
        Line::new(
            format!("Volume do som de entrada e saída · {percent}%"),
            13.0
        )
        .font(SEMI)
        .color(INK_SOFT),
        volume,
        row![
            hear("Ouvir entrada", Which::Enter),
            hear("Ouvir saída", Which::Leave),
            container(help(about)).width(Length::Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    ]
    .spacing(8)
    .into()
}

/// Uma barra que se mexe com a voz, já com o aparelho e o tratamento escolhidos.
fn mic_test<'a>(app: &'a App, s: &Settings) -> El<'a> {
    let test = &app.mic_test;
    let running = test.running();
    let (label, action) = if running {
        ("Parar teste", Action::StopMicTest)
    } else {
        let (device, tune) = (s.prefs.mic_id.clone(), s.prefs.mic_tune());
        ("Testar microfone", Action::TestMic { device, tune })
    };
    let gate = s.prefs.gate();
    let level = if running {
        MicTest::percent(test.level)
    } else {
        0.0
    };
    let meter = Meter {
        level,
        cut: gate.is_some_and(|gate| test.level < gate),
        mark: gate.map(MicTest::percent),
    };
    let line = row![
        ghost(label, 36.0, 14.0, 13.0).on_press(Message::from(action)),
        meter
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    let about = if let Some(error) = &test.error {
        Some(error_text(error.as_str(), 12.0))
    } else {
        let label = test.label.as_deref().filter(|_| running);
        label.map(|label| {
            let what = if gate.is_none() {
                "Fale alguma coisa: a barra tem que se mexer."
            } else {
                "Só passa o que chega depois do risco: a sua voz deve passar dele, os barulhos não."
            };
            help(format!("Testando: {label}. {what}"))
        })
    };
    column![line].push(about).spacing(8).into()
}

fn gate<'a>(threshold: f32) -> El<'a> {
    let small = |text: &str| Line::new(text, 11.0).color(MUTED);
    let ends = row![
        small("Corta pouco"),
        space::horizontal(),
        small("Corta muito")
    ];
    let slider = Range::new((GATE_MIN, GATE_MAX), 1.0, threshold, |db| {
        change(Change::Gate(db))
    });
    let all = column![
        Line::new("Cortar o que ficar abaixo de", 13.0)
            .font(SEMI)
            .color(INK_SOFT),
        slider,
        ends,
        help("Aperte \"Testar microfone\" e deixe o risco acima dos barulhos e abaixo da sua voz. Se o começo das frases sumir, corte menos."),
    ]
    .spacing(8);
    container(all).padding(Padding::ZERO.left(42)).into()
}

fn sound_test<'a>(app: &'a App, s: &Settings) -> El<'a> {
    let playing = app.sound_test.playing();
    let label = if playing { "Tocando…" } else { "Testar som" };
    let speaker = s.prefs.speaker_id.clone();
    let button = small(label).on_press((!playing).then(|| Action::TestSound(speaker).into()));
    let about = match app.sound_test.error {
        Some(error) => error_text(error, 12.0),
        None => help("Toca na saída escolhida aqui em cima, antes mesmo de aplicar."),
    };
    row![button, container(about).width(Length::Fill)]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
}

fn voice<'a>(app: &'a App, s: &'a Settings) -> El<'a> {
    let mode = s.prefs.voice_mode;
    let mut all = column![
        option(
            mode == VoiceMode::Aberto,
            "Microfone aberto",
            "Todo mundo ouve quando você fala.",
            Change::Voice(VoiceMode::Aberto),
        ),
        option(
            mode == VoiceMode::Apertar,
            "Apertar pra falar",
            "O microfone só abre enquanto você segura a tecla, mesmo dentro do jogo.",
            Change::Voice(VoiceMode::Apertar),
        ),
    ]
    .spacing(10);
    if mode != VoiceMode::Apertar {
        return all.into();
    }
    let (label, line, color) = if s.recording {
        let label = "Aperte a tecla ou o botão do mouse… (Esc cancela)".to_owned();
        (label, JAMBO, PINK_SOFT)
    } else {
        (texts::shortcut_label(&s.prefs.ptt_key), LINE, INK)
    };
    let face = Face::new(BG, 8.0).line(line).text(color);
    let key = Press::new(Line::new(label, 13.0).font(BOLD), face)
        .height(36.0)
        .padding(sides(0.0, 28.0))
        .on_press(Message::from(Local::Record(!s.recording)));
    let key = row![Line::new("Tecla", 13.0).font(SEMI).color(INK_SOFT), key]
        .spacing(12)
        .align_y(Alignment::Center);
    let refused = (s.recording && s.refused).then_some(REFUSED_KEY);
    let error = app.panel.errors.get(&Field::PttKey).map(|e| e.as_str());
    all = all
        .push(key)
        .push(refused.or(error).map(|e| error_text(e, 12.0)))
        .push(help("Vale tecla ou botão lateral do mouse. O botão do mouse continua funcionando no jogo; já uma tecla fica só pro Jambo Talk enquanto você está num canal, então escolha uma que você não usa, como F8 ou uma do teclado numérico."));
    all.into()
}

// ——— Vídeo e interface ———

fn video<'a>(ui: &'a Ui, app: &'a App, s: &'a Settings) -> El<'a> {
    let p = &s.prefs;
    let cam = quality(
        ui,
        Select::CamQuality,
        p.cam_quality,
        Quality::cam,
        Change::CamQuality,
    );
    let screen = quality(
        ui,
        Select::ScreenQuality,
        p.screen_quality,
        Quality::screen,
        Change::ScreenQuality,
    );
    let screen = column![
        screen,
        help("O som vai junto. Pra mandar só a imagem, desligue \"Mandar o som junto\" na janelinha em que você escolhe a tela.")
    ]
    .spacing(8);
    page()
        .push(device(ui, app, s, Select::Cam))
        .push(labeled("Qualidade da câmera", cam))
        .push(labeled("Qualidade da tela compartilhada", screen))
        .push(switch(
            p.video_on_click,
            "Ver tela e câmera só quando eu clicar",
            "O vídeo dos outros só chega depois do clique no quadro. Economiza internet e processador, seu e de quem compartilha. A voz não muda.",
            Change::VideoOnClick,
        ))
        .into()
}

fn interface<'a>(s: &'a Settings) -> El<'a> {
    let p = &s.prefs;
    page()
        .push(switch(
            p.join_on_click,
            "Entrar no canal com um clique",
            "Clicar no nome do canal já conecta, sem o botão do centro.",
            Change::JoinOnClick,
        ))
        .push(switch(
            p.animated_background,
            "Fundo animado",
            "O fundo que se mexe e segue o mouse. Desligado, fica escuro e parado, mais leve.",
            Change::Background,
        ))
        .push(switch(
            p.jambos,
            "Cesta de jambos",
            "Num canal, clique no jambo do logo, no alto à esquerda, e arremesse jambos nos quadros. Todo mundo do canal vê. Desligada, você não joga nem vê os dos outros.",
            Change::Jambos,
        ))
        .push(switch(
            p.fancy_loader,
            "Animação de carregamento",
            "A Terra girando com um jambo em órbita enquanto conecta. Desligada, vira uma rodinha simples.",
            Change::FancyLoader,
        ))
        .into()
}

// ——— Grupo ———

fn group<'a>(app: &'a App, s: &'a Settings) -> El<'a> {
    let title = |text: &str| Line::new(text, 13.0).font(SEMI).color(INK_SOFT);
    let code = app.profile.group_code.as_deref().unwrap_or_default();
    // Escondido por padrão, porque quem tem ele entra no grupo. À mostra, dá pra selecionar.
    let shown: El<'a> = if s.show_code {
        text_input("", code)
            .on_input(|_| Local::Alarm.into())
            .font(CODE)
            .size(13)
            .padding(0)
            .style(plain_field)
            .into()
    } else {
        Line::new("•".repeat(16), 13.0).font(CODE).fill().into()
    };
    let show = if s.show_code { "Esconder" } else { "Mostrar" };
    let copy = if s.copied == Some(true) {
        "Copiado!"
    } else {
        "Copiar"
    };
    let line = row![
        container(shown).width(Length::Fill),
        small(show).on_press(Message::from(Local::ShowCode(!s.show_code))),
        small(copy).on_press(Message::from(Local::CopyCode)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let failed = s.copied == Some(false);
    let mine = column![
        title("Código do grupo"),
        line,
        help("Mande só pra quem é da galera: quem tem o código entra no grupo.")
    ]
    .push(failed.then(|| {
        error_text(
            "Não consegui copiar. Selecione o código e aperte Ctrl+C.",
            12.0,
        )
    }))
    .push(
        app.form
            .message
            .map(|text| theme::body(text, 12.0).color(LEAF)),
    )
    .spacing(8);

    let busy = app.form.busy;
    let error = app.form.error.as_deref();
    let error = error.or(s
        .no_random
        .then_some("O Windows não conseguiu sortear um código. Tente de novo."));
    let error = error.map(|e| error_text(e, 12.0));
    let cancel = || small("Cancelar").on_press(Message::from(Local::Group(None)));
    let name = &app.group.name;
    let more: El<'a> = match s.group {
        Some(GroupStep::Join) => {
            let input = field("Cole aqui o código do grupo", &s.new_code, |code| {
                Local::Code(code).into()
            })
            .id(CODE_FIELD)
            .size(13)
            .padding(sides(7.0, 10.0))
            .font(if s.new_code.is_empty() { BODY } else { CODE });
            let can = code_ok(&s.new_code) && !busy;
            let line = row![
                input,
                small("Entrar").on_press(can.then(|| Local::Submit.into())),
                cancel()
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            let about = format!(
                "Você sai do grupo {name}, e ele fica guardado aqui em Seus outros grupos."
            );
            let all = column![title("Entrar em outro grupo"), line, help(about)].push(error);
            boxed(all.spacing(8)).into()
        }
        Some(GroupStep::Create) => {
            let face = Face::new(JAMBO, 8.0).line(JAMBO).text(WHITE).off(0.5);
            let create = Press::new(Line::new("Criar grupo", 12.0).font(BOLD), face)
                .height(32.0)
                .padding(sides(0.0, 12.0))
                .on_press((!busy).then(|| Local::AskCode.into()));
            let about = format!(
                "Você sai do grupo {name}, e ele fica guardado aqui em Seus outros grupos."
            );
            let all = column![
                title("Criar um grupo novo?"),
                help(about),
                row![create, cancel()].spacing(8)
            ]
            .push(error);
            boxed(all.spacing(8)).into()
        }
        None => {
            let go = |shape, label, local: Local| {
                ghost_icon(shape, label)
                    .on_press(Message::from(local))
                    .into()
            };
            row([
                go(
                    Icon::Plus,
                    "Criar grupo novo",
                    Local::Group(Some(GroupStep::Create)),
                ),
                go(
                    Icon::Users,
                    "Entrar em outro grupo",
                    Local::Group(Some(GroupStep::Join)),
                ),
                go(
                    Icon::ChevronLeft,
                    "Voltar pra tela inicial",
                    Local::Go(View::Start),
                ),
            ])
            .spacing(12)
            .wrap()
            .vertical_spacing(12)
            .into()
        }
    };
    let groups = &app.profile.groups;
    let others = (!groups.is_empty()).then(|| {
        let rows = groups.iter().map(|g| other_group(app, s, g));
        // Com "Entrar em outro" ou "Criar" aberto, o erro é de lá.
        let error = s.group.is_none().then_some(app.form.error.as_deref());
        let error = error.flatten().map(|e| error_text(e, 12.0));
        let about = "Os códigos ficam só neste PC.";
        let all = column![title("Seus outros grupos"), help(about)]
            .extend(rows)
            .push(error);
        boxed(all.spacing(12))
    });
    page()
        .push(boxed(mine))
        .push(boxed(sounds(app, s)))
        .push(others)
        .push(more)
        .into()
}

/// Os sons de quando alguém entra ou sai do canal: os do grupo todo e os só deste PC.
fn sounds<'a>(app: &'a App, s: &'a Settings) -> El<'a> {
    let line = |whose: Whose, which: Which| {
        let (title, pick) = match which {
            Which::Enter => ("Quando alguém entra", &app.sounds.enter),
            Which::Leave => ("Quando alguém sai", &app.sounds.leave),
        };
        let mine = app.saved().my_sounds.of(which).is_some();
        let chosen = match whose {
            Whose::Group => pick.is_some(),
            Whose::Mine => mine,
        };
        let about = match pick {
            _ if whose == Whose::Mine && mine => "Um som seu, em vez do som do grupo".to_owned(),
            _ if whose == Whose::Mine => "Nenhum escolhido".into(),
            None => "Som do app".into(),
            Some(pick) if pick.data.is_none() => "Chegando de um amigo…".into(),
            Some(pick) if pick.by == app.profile.id => "Escolhido por você".into(),
            Some(pick) => match app.members.iter().find(|m| m.id == pick.by) {
                Some(member) => format!("Escolhido por {}", member.name),
                None => "Escolhido por alguém do grupo".into(),
            },
        };
        let words = column![
            Line::new(title, 13.0).font(BOLD).fill(),
            Line::new(about, 12.0).color(MUTED).fill()
        ]
        .spacing(2)
        .width(Length::Fill);
        let drop = Message::from(Local::DropSound(whose, which));
        let hear = Message::from(Action::HearSound {
            which,
            from: Some(whose),
            volume: s.prefs.channel_volume,
        });
        let (back, pick) = match whose {
            Whose::Group => ("Voltar ao do app", "Trocar"),
            Whose::Mine if chosen => ("Tirar", "Trocar"),
            Whose::Mine => ("", "Escolher"),
        };
        let hears = chosen || whose == Whose::Group;
        row![words]
            .push(hears.then(|| small("Ouvir").on_press(hear)))
            .push(small(pick).on_press(Message::from(Local::PickSound(whose, which))))
            .push(chosen.then(|| small(back).on_press(drop)))
            .spacing(8)
            .align_y(Alignment::Center)
    };
    let prefs = app.prefs();
    let off = if !prefs.channel_sounds {
        Some("Você desligou o som de entrada e saída em Áudio, então não ouve nenhum destes.")
    } else if s.prefs.channel_volume == 0.0 {
        Some("O volume do som de entrada e saída está no zero em Áudio, então você não ouve nenhum destes.")
    } else if !prefs.group_sounds {
        Some("Você desligou os sons do grupo em Áudio: sem um som só seu, você ouve os do app.")
    } else {
        None
    };
    let error = s.sound_error.or(app.sounds_error.as_deref());
    let part = |name, about| {
        column![
            Line::new(name, 13.0).font(BOLD).color(INK_SOFT),
            help(about)
        ]
        .spacing(2)
    };
    column![
        Line::new("Sons de entrada e saída", 13.0)
            .font(SEMI)
            .color(INK_SOFT),
        help("Do arquivo que você escolher, tocam os primeiros 3 segundos. O volume cada um escolhe o seu, em Áudio."),
        part("Pro grupo todo", "Todos ouvem estes, e qualquer um pode trocar."),
    ]
    .extend(Which::ALL.map(|which| line(Whose::Group, which).into()))
    .push(part("Só pra mim", "Só você ouve, neste PC, e ninguém fica sabendo."))
    .extend(Which::ALL.map(|which| line(Whose::Mine, which).into()))
    .push(off.map(help))
    .push(error.map(|e| error_text(e, 12.0)))
    .spacing(12)
    .into()
}

fn other_group<'a>(app: &'a App, s: &'a Settings, g: &'a OtherGroup) -> El<'a> {
    let busy = app.form.busy;
    let step = s.other.as_ref().filter(|(code, _)| *code == g.code);
    let step = step.map(|(_, step)| *step);
    let to = |step| Message::from(Local::Other(Some((g.code.clone(), step))));
    let close = |label| small(label).on_press(Message::from(Local::Other(None)));
    let enter = |label| {
        let go = || Local::EnterOther(g.code.clone()).into();
        small(label).on_press((!busy).then(go))
    };
    let code = if step == Some(OtherStep::Code) {
        close("Esconder")
    } else {
        small("Ver código").on_press(to(OtherStep::Code))
    };
    let words = column![
        theme::bold(&g.name, 14.0),
        help(format!("Canais: {}", g.channels.join(", ")))
    ]
    .spacing(2)
    .width(Length::Fill);
    let line = row![
        words,
        enter("Entrar"),
        code,
        small("Apagar").on_press(to(OtherStep::Forget))
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let more: Option<El<'a>> = step.map(|step| match step {
        OtherStep::Code => text_input("", &g.code)
            .on_input(|_| Local::Alarm.into())
            .font(CODE)
            .size(13)
            .padding(0)
            .style(plain_field)
            .into(),
        OtherStep::Enter => column![
            help("Você está numa chamada. Entrar neste grupo tira você dela."),
            row![enter("Sair e entrar"), close("Cancelar")].spacing(8)
        ]
        .spacing(8)
        .into(),
        OtherStep::Forget => {
            let go = || Local::ForgetOther(g.code.clone()).into();
            let forget = small("Apagar deste PC").on_press((!busy).then(go));
            column![
                help("O código some deste PC. Pra voltar, só pedindo ele a alguém do grupo. Pros outros, nada muda."),
                row![forget, close("Cancelar")].spacing(8)
            ]
            .spacing(8)
            .into()
        }
    });
    column![line].push(more).spacing(8).into()
}

// ——— Sobre ———

fn about(app: &App) -> El<'_> {
    let updates = &app.updates;
    let button = if updates.ready {
        let label = if updates.installing {
            "Instalando…"
        } else {
            "Reiniciar agora"
        };
        let can = !updates.installing;
        ghost(label, 40.0, 16.0, 14.0).on_press(can.then(|| Action::InstallUpdate.into()))
    } else {
        let busy = updates.result == Some(CheckResult::Searching) || updates.version.is_some();
        ghost_icon(Icon::Refresh, "Procurar atualizações")
            .on_press((!busy).then(|| Action::CheckUpdate.into()))
    };
    let version = column![
        theme::bold(format!("Versão {}", app.version), 14.0),
        help(updates.status_text())
    ]
    .push(updates.error.as_deref().map(|e| error_text(e, 12.0)))
    .push((!updates.off).then_some(button))
    .spacing(8);
    let actions = row![
        ghost_icon(Icon::Refresh, "Testar conexão")
            .on_press(Message::from(Local::Go(View::Diagnostics))),
        ghost_icon(Icon::Download, "Abrir pasta dos logs")
            .on_press(Message::from(Action::OpenLogs)),
    ]
    .spacing(12);
    let wrong = column![
        theme::bold("Algo deu errado?", 14.0),
        help("Exporte o diagnóstico e mande o arquivo pra quem cuida do app. Vão os logs e os números das chamadas dos últimos 7 dias, a versão do Windows, seus ajustes e o nome dos seus aparelhos. Não vão áudio, vídeo, IPs nem o código do grupo."),
        export(app, false)
    ]
    .spacing(8);
    page()
        .push(boxed(version))
        .push(actions)
        .push(boxed(wrong))
        .into()
}
