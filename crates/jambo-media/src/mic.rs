//! O tratamento do microfone, em passos que se encaixam, 10 ms por vez.
//!
//! A ordem: eco → ganho automático → ruído → medidor → corte de sons baixos → volume →
//! limitador → mudo e tecla de falar. O corte julga o som já limpo, e antes do volume, pra
//! aumentar o microfone não mudar o ponto de corte. O mudo é o último: nada passa dele.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering},
    Arc,
};

use crate::{
    codec::Air,
    level::{power, ramp, repair, to_db, Limiter, Meter, SILENCE_DB},
    pcm::{micros, Block, BLOCK},
    ring::AtomicF32,
};

/// Tira do microfone o que saiu na caixa de som.
///
/// A cada 10 ms de microfone vêm antes, em ordem, os pedaços da caixa que chegaram desde
/// o anterior: nenhum, um ou vários. As horas são da captura, em microssegundos (QPC).
pub trait EchoCanceller: Send {
    /// 10 ms do que saiu na caixa de som **inteira**, com os outros programas.
    fn reference(&mut self, far: &Block, at: u64);
    fn process(&mut self, near: &mut Block, at: u64);
    /// O microfone ou a caixa mudou.
    fn reset(&mut self);
}

/// Um passo que só precisa do próprio som: redução de ruído, ganho automático.
pub trait Step: Send {
    fn process(&mut self, block: &mut Block);
    fn reset(&mut self);
}

/// Quanto tirar do ruído.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum NoiseMode {
    Off,
    /// Tira um pouco e quase não mexe na voz.
    Light,
    #[default]
    Standard,
    /// Limpa melhor e pesa mais no PC.
    Strong,
}

impl NoiseMode {
    const ALL: [Self; 4] = [Self::Off, Self::Light, Self::Standard, Self::Strong];

    /// Até quantos blocos do som passado ela segura antes de soltar.
    const fn holds(self) -> usize {
        match self {
            Self::Off | Self::Light | Self::Standard => 1,
            Self::Strong => 3,
        }
    }
}

/// A redução de ruído. Nunca é chamada com [`NoiseMode::Off`].
pub trait Denoiser: Send {
    fn process(&mut self, block: &mut Block, mode: NoiseMode);
    fn reset(&mut self);
    /// Este PC não dá conta do modo forte, e outro está no lugar dele.
    fn gave_up(&self) -> bool {
        false
    }
}

/// Não faz nada, no lugar do que ainda não existe.
pub struct Nothing;

impl EchoCanceller for Nothing {
    fn reference(&mut self, _: &Block, _: u64) {}
    fn process(&mut self, _: &mut Block, _: u64) {}
    fn reset(&mut self) {}
}

impl Step for Nothing {
    fn process(&mut self, _: &mut Block) {}
    fn reset(&mut self) {}
}

impl Denoiser for Nothing {
    fn process(&mut self, _: &mut Block, _: NoiseMode) {}
    fn reset(&mut self) {}
}

/// Os passos que podem ser trocados. Rodam fora da thread do aparelho.
pub struct Steps {
    pub echo: Box<dyn EchoCanceller>,
    pub auto_gain: Box<dyn Step>,
    pub noise: Box<dyn Denoiser>,
}

impl Default for Steps {
    fn default() -> Self {
        Self {
            echo: Box::new(Nothing),
            auto_gain: Box::new(Nothing),
            noise: Box::new(Nothing),
        }
    }
}

/// Quando tirar o eco.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum EchoMode {
    /// Só se a saída não for um fone, segundo o Windows.
    #[default]
    Auto,
    /// Pra um fone que deixa vazar som pro microfone.
    Always,
    /// Pra um fone que o Windows acha que é caixa de som.
    Never,
}

/// O volume máximo do microfone: 2 = 200%.
pub const MAX_MIC_VOLUME: f32 = 2.0;

/// O que a pessoa escolhe do microfone. Vale na hora, de qualquer thread.
pub struct MicControl {
    volume: AtomicF32,
    /// O nível do corte, em dB. Desligado é um número que não existe (`NaN`).
    gate: AtomicF32,
    noise: AtomicU8,
    echo: AtomicU8,
    muted: AtomicBool,
    stopped: AtomicBool,
    /// Quantos pedidos de fechar ainda não terminaram.
    closing: AtomicU32,
    push_to_talk: AtomicBool,
    pressed: AtomicBool,
    pub(crate) level: AtomicF32,
}

impl Default for MicControl {
    fn default() -> Self {
        Self {
            volume: AtomicF32::new(1.0),
            gate: AtomicF32::new(f32::NAN),
            noise: AtomicU8::new(NoiseMode::default() as u8),
            echo: AtomicU8::new(EchoMode::Auto as u8),
            muted: AtomicBool::new(true),
            stopped: AtomicBool::new(false),
            closing: AtomicU32::new(0),
            push_to_talk: AtomicBool::new(false),
            pressed: AtomicBool::new(false),
            level: AtomicF32::new(SILENCE_DB),
        }
    }
}

impl MicControl {
    /// De 0 a [`MAX_MIC_VOLUME`].
    pub fn set_volume(&self, volume: f32) {
        self.volume.set(clean_volume(volume, MAX_MIC_VOLUME));
    }

    /// Corta o que ficar abaixo deste nível, em dB. `None`, que é como vem, não corta.
    pub fn set_gate(&self, threshold: Option<f32>) {
        self.gate.set(threshold.unwrap_or(f32::NAN));
    }

    /// A redução de ruído. Vem no modo normal.
    pub fn set_noise(&self, mode: NoiseMode) {
        self.noise.store(mode as u8, Ordering::Relaxed);
    }

    fn noise(&self) -> NoiseMode {
        let now = self.noise.load(Ordering::Relaxed);
        let mode = NoiseMode::ALL.into_iter().find(|mode| *mode as u8 == now);
        mode.unwrap_or_default()
    }

    /// Quando tirar o eco. Tirar sem precisar come pedaços da fala.
    pub fn set_echo(&self, mode: EchoMode) {
        self.echo.store(mode as u8, Ordering::Relaxed);
    }

    /// O mudo que a pessoa escolheu. Nasce mudo: a voz só sai quando alguém manda.
    pub fn set_muted(&self, muted: bool) {
        self.muted.store(muted, Ordering::Relaxed);
    }

    /// Só fala com a tecla apertada.
    pub fn set_push_to_talk(&self, on: bool) {
        self.push_to_talk.store(on, Ordering::Relaxed);
    }

    /// A tecla de falar foi apertada ou solta.
    pub fn set_pressed(&self, pressed: bool) {
        self.pressed.store(pressed, Ordering::Relaxed);
    }

    /// O microfone parou no meio, ou não abriu: ninguém volta ao ar sem saber. Fica
    /// calado, por mais que o mudo mude, até um [`MicControl::resume`].
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::Relaxed)
    }

    /// A pessoa pediu pra voltar a ser ouvida. Só vale com um microfone aberto: um que
    /// ainda vai abrir depois de uma queda espera outro pedido.
    pub fn resume(&self) {
        self.stopped.store(false, Ordering::Relaxed);
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
        self.level.set(SILENCE_DB);
    }

    /// Está deixando a voz passar agora.
    pub fn on_air(&self) -> bool {
        let is = |flag: &AtomicBool| flag.load(Ordering::Relaxed);
        !is(&self.muted)
            && !is(&self.stopped)
            && self.closing.load(Ordering::Relaxed) == 0
            && (!is(&self.push_to_talk) || is(&self.pressed))
    }

    /// A altura do som já limpo, em dB, antes do corte e do volume. Funciona no mudo.
    pub fn level(&self) -> f32 {
        self.level.get()
    }
}

/// Cala o microfone enquanto existir: ele pode levar segundos pra fechar.
pub(crate) struct Hush(Arc<MicControl>);

impl Hush {
    pub fn new(mic: &Arc<MicControl>) -> Self {
        mic.closing.fetch_add(1, Ordering::Relaxed);
        Self(mic.clone())
    }
}

impl Drop for Hush {
    fn drop(&mut self) {
        self.0.closing.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Um volume válido: um número estragado vira 100%.
pub(crate) fn clean_volume(volume: f32, most: f32) -> f32 {
    if volume.is_nan() {
        1.0
    } else {
        volume.clamp(0.0, most)
    }
}

/// Depois de abrir, o corte só fecha quando o som cai isto abaixo do limite, em dB...
const GATE_HYSTERESIS: f32 = 8.0;
/// ...e fica assim por estes blocos (300 ms), pra não picotar a fala.
const GATE_HOLD: u32 = 30;

/// Em quantos quadros a voz entra (2 ms). Pra sair, leva o bloco inteiro.
const FADE_IN: usize = BLOCK / 5;

/// O mais alto que a voz sai daqui.
const CEILING: f32 = 0.99;

/// Uma porta que abre e fecha sem estalo.
#[derive(Default)]
struct Door {
    gain: f32,
}

impl Door {
    fn apply(&mut self, block: &mut Block, open: bool) -> Air {
        let before = self.gain;
        self.gain = f32::from(u8::from(open));
        let over = if open { FADE_IN } else { BLOCK };
        ramp(block, 1, before, self.gain, over);
        Air {
            heard: open || before > 0.0,
            goes_on: open,
        }
    }
}

/// Os passos ligados um no outro.
pub(crate) struct Chain {
    steps: Steps,
    /// A saída é um fone.
    in_ear: bool,
    cancelling: bool,
    suppressing: bool,
    meter: Meter,
    gate: Door,
    /// Há quantos blocos o som está abaixo do corte. `None` com a porta fechada.
    quiet_for: Option<u32>,
    volume: f32,
    limiter: Limiter,
    air: Door,
    /// Está no ar, e desde que hora. O que foi captado antes disso não sai.
    on_air: bool,
    since: u64,
}

impl Chain {
    pub fn new(steps: Steps) -> Self {
        Self {
            steps,
            in_ear: false,
            cancelling: true,
            suppressing: true,
            meter: Meter::new(0.02),
            gate: Door::default(),
            quiet_for: None,
            volume: 1.0,
            limiter: Limiter::new(1, CEILING),
            air: Door::default(),
            on_air: false,
            since: 0,
        }
    }

    pub fn reference(&mut self, far: &mut Block, at: u64) {
        repair(far);
        self.steps.echo.reference(far, at);
    }

    /// Agora o som vem de outro microfone. As portas fecham: se for pra ficar calado, nem a
    /// descida do volume pode sair.
    pub fn new_mic(&mut self) {
        self.steps.echo.reset();
        self.steps.auto_gain.reset();
        self.steps.noise.reset();
        self.gate = Door::default();
        self.quiet_for = None;
        self.limiter = Limiter::new(1, CEILING);
        self.air = Door::default();
    }

    /// Vê se a pessoa entrou no ar. Chamado antes de tratar o que chegou: o microfone pode
    /// ter guardado um pouco do que foi dito no mudo.
    pub fn look(&mut self, control: &MicControl, now: u64) {
        let on_air = control.on_air();
        if on_air && !self.on_air {
            // Os passos de antes ainda seguram um pouco do som passado.
            self.since = now + micros(BLOCK * control.noise().holds());
        }
        self.on_air = on_air;
    }

    pub fn cancels_echo(&self, control: &MicControl) -> bool {
        match control.echo.load(Ordering::Relaxed) {
            mode if mode == EchoMode::Always as u8 => true,
            mode if mode == EchoMode::Never as u8 => false,
            _ => !self.in_ear,
        }
    }

    /// Agora a referência vem de outra caixa, ou de um fone.
    pub fn new_speaker(&mut self, in_ear: bool) {
        self.in_ear = in_ear;
        self.steps.echo.reset();
    }

    /// A redução de ruído forte foi pedida, e este PC não dá conta dela.
    pub fn noise_gave_up(&self) -> bool {
        self.suppressing && self.steps.noise.gave_up()
    }

    pub fn process(&mut self, block: &mut Block, at: u64, control: &MicControl) -> Air {
        repair(block);
        let cancel = self.cancels_echo(control);
        if cancel {
            if !self.cancelling {
                self.steps.echo.reset();
            }
            self.steps.echo.process(block, at);
            repair(block);
        }
        self.cancelling = cancel;
        self.steps.auto_gain.process(block);
        let noise = control.noise();
        let suppress = noise != NoiseMode::Off;
        if suppress {
            if !self.suppressing {
                self.steps.noise.reset();
            }
            self.steps.noise.process(block, noise);
        }
        self.suppressing = suppress;
        // Um passo de fora com defeito não pode estragar o resto.
        repair(block);
        control.level.set(self.meter.push(block));

        let open = self.gate_open(block, control.gate.get());
        self.gate.apply(block, open);
        let volume = control.volume.get();
        ramp(block, 1, self.volume, volume, BLOCK);
        self.volume = volume;
        self.limiter.process(block);
        let on_air = self.on_air && control.on_air() && at >= self.since;
        self.air.apply(block, on_air)
    }

    fn gate_open(&mut self, block: &Block, threshold: f32) -> bool {
        if threshold.is_nan() {
            self.quiet_for = Some(0);
            return true;
        }
        let level = to_db(power(block));
        self.quiet_for = match self.quiet_for {
            _ if level >= threshold => Some(0),
            Some(_) if level >= threshold - GATE_HYSTERESIS => Some(0),
            Some(blocks) if blocks < GATE_HOLD => Some(blocks + 1),
            _ => None,
        };
        self.quiet_for.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aberto pra falar.
    fn speaking() -> MicControl {
        let control = MicControl::default();
        control.set_muted(false);
        control
    }

    fn block(level: f32) -> Block {
        std::array::from_fn(|i| level * (i as f32 * 0.0576).sin())
    }

    fn peak(block: &Block) -> f32 {
        block.iter().fold(0.0, |peak, s| peak.max(s.abs()))
    }

    /// Passa o mesmo som algumas vezes e devolve o último bloco.
    fn run(chain: &mut Chain, control: &MicControl, level: f32, blocks: usize) -> (Block, Air) {
        let mut out = (block(level), Air::OFF);
        for _ in 0..blocks {
            out.0 = block(level);
            chain.look(control, 0);
            out.1 = chain.process(&mut out.0, 20_000, control);
        }
        out
    }

    #[test]
    fn como_vem_de_fabrica_nao_corta_nem_o_som_mais_baixo() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        let (out, air) = run(&mut chain, &control, 0.0005, 100);
        assert!((peak(&out) - 0.0005).abs() < 0.00005);
        assert_eq!(air, Air::ON);
    }

    #[test]
    fn o_corte_tira_o_som_baixo_e_nao_come_o_fim_da_fala() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        control.set_gate(Some(-40.0));
        assert_eq!(peak(&run(&mut chain, &control, 0.003, 50).0), 0.0);
        // O primeiro bloco de fala já passa.
        assert!(peak(&run(&mut chain, &control, 0.3, 1).0) > 0.25);
        // Uma pausa de 290 ms não fecha; depois dela, fecha.
        assert!(peak(&run(&mut chain, &control, 0.003, 29).0) > 0.0);
        assert_eq!(peak(&run(&mut chain, &control, 0.003, 4).0), 0.0);
        // Dentro da folga de 8 dB, a porta aberta continua aberta.
        run(&mut chain, &control, 0.3, 1);
        assert!(peak(&run(&mut chain, &control, 0.008, 100).0) > 0.0);
        control.set_gate(None);
        assert!(peak(&run(&mut chain, &control, 0.003, 2).0) > 0.0);
    }

    #[test]
    fn mudo_nao_deixa_passar_nada_e_o_medidor_segue_vivo() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        run(&mut chain, &control, 0.5, 5);
        control.set_muted(true);
        // O bloco da descida ainda vai, avisando que é o último.
        let (_, air) = run(&mut chain, &control, 0.5, 1);
        assert_eq!((air.heard, air.goes_on), (true, false));
        let (out, air) = run(&mut chain, &control, 0.5, 1);
        assert_eq!((peak(&out), air), (0.0, Air::OFF));
        assert!(control.level() > -12.0);
    }

    #[test]
    fn a_tecla_de_falar_so_abre_apertada_e_o_mudo_vale_mais() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        control.set_push_to_talk(true);
        assert_eq!(run(&mut chain, &control, 0.5, 2).1, Air::OFF);
        control.set_pressed(true);
        assert_eq!(run(&mut chain, &control, 0.5, 1).1, Air::ON);
        control.set_muted(true);
        assert_eq!(run(&mut chain, &control, 0.5, 2).1, Air::OFF);
    }

    #[test]
    fn microfone_que_parou_so_volta_com_pedido() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        control.stop();
        control.set_muted(true);
        control.set_muted(false);
        assert_eq!(run(&mut chain, &control, 0.5, 2).1, Air::OFF);
        control.resume();
        assert_eq!(run(&mut chain, &control, 0.5, 1).1, Air::ON);
    }

    #[test]
    fn o_volume_vai_ate_200_por_cento_sem_estourar() {
        let (mut chain, control) = (Chain::new(Steps::default()), speaking());
        control.set_volume(9.0);
        assert!((peak(&run(&mut chain, &control, 0.3, 5).0) - 0.6).abs() < 0.01);
        let loud = peak(&run(&mut chain, &control, 0.9, 5).0);
        assert!(loud <= CEILING && loud > 0.9);
        control.set_volume(f32::NAN);
        assert!((peak(&run(&mut chain, &control, 0.3, 100).0) - 0.3).abs() < 0.01);
    }

    /// O supressor segura um pouco do som: o que foi dito no mudo não pode sair com o começo da
    /// fala.
    #[test]
    fn o_que_o_supressor_segurou_no_mudo_nao_sai() {
        for (mode, waits) in [(NoiseMode::Standard, 10_000), (NoiseMode::Strong, 30_000)] {
            let (mut chain, control) = (Chain::new(Steps::default()), speaking());
            control.set_noise(mode);
            let now = 500_000;
            chain.look(&control, now);
            let mut heard = |at| chain.process(&mut block(0.3), at, &control).heard;
            assert!(!heard(now + waits - 10_000), "{mode:?}");
            assert!(heard(now + waits), "{mode:?}");
        }
    }

    #[test]
    fn um_passo_com_defeito_nao_estraga_o_som_de_depois() {
        struct Broken(bool);
        impl Denoiser for Broken {
            fn process(&mut self, block: &mut Block, _: NoiseMode) {
                if std::mem::take(&mut self.0) {
                    block.fill(f32::NAN);
                }
            }
            fn reset(&mut self) {}
        }
        let steps = Steps {
            noise: Box::new(Broken(true)),
            ..Steps::default()
        };
        let (mut chain, control) = (Chain::new(steps), speaking());
        assert_eq!(peak(&run(&mut chain, &control, 0.3, 1).0), 0.0);
        assert!(peak(&run(&mut chain, &control, 0.3, 2).0) > 0.25);
        assert!(control.level().is_finite());
    }
}
