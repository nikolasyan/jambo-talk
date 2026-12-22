/**
 * O microfone da chamada: quando abre, quando fecha e por que você está mudo.
 *
 * O som sai por um caminho que existe desde a entrada no canal (`MicPipeline`),
 * com ou sem microfone nele. Por isso dá pra entrar e ouvir sem microfone, e
 * trocar de aparelho sem mexer nas conexões.
 *
 * Regra do mudo: microfone que sumiu, falhou ou demorou só volta a ser ouvido
 * se a pessoa pedir. Ninguém pode estar no ar sem saber.
 */
import { alerts } from "../alerts.svelte";
import { MicPipeline } from "../rtc/audio";
import { micErrorText } from "../rtc/checks";
import { within } from "../rtc/media";
import { CHIME_WAIT_MS } from "../rtc/speaker";
import { settings } from "./settings.svelte";

/** Quanto esperar o microfone abrir. Um fone Bluetooth leva uns 3 segundos. */
const OPEN_WAIT_MS = 8_000;

/** Folga pro Windows trocar de aparelho depois que um é desconectado. */
const SWAP_MS = 1_000;

/** Dois sumiços em menos tempo que isso: para de insistir. */
const FLAP_MS = 3_000;

/**
 * Teto da espera pelo fim de um aviso do canal: o prazo que o `speaker.ts`
 * cumpre, com folga.
 *
 * A ordem importa: entrando, o aviso toca e só depois você é ouvido, senão ele
 * iria pros amigos pelo microfone, porque sai pelo Rust e fica fora do
 * cancelamento de eco. Saindo, o microfone é calado na hora e só fecha depois do
 * aviso: assim, voltar logo aproveita o que está aberto (ADR 0013).
 */
const CHIME_CAP_MS = CHIME_WAIT_MS + 100;

const CLICK = "Pra falar, clique no botão do microfone.";

const sleep = (ms: number) => new Promise<void>((done) => setTimeout(done, ms));

/** Espera terminar ou passar do teto: o que vier primeiro. */
async function atMost(work: Promise<void> | null, ms: number): Promise<void> {
  if (work) await Promise.race([work.catch(() => {}), sleep(ms)]);
}

export type MicHooks = {
  /** Abriu, sumiu ou o mudo mudou: hora de calar ou soltar a trilha e avisar o canal. */
  changed: () => void;
  /** Aviso pra mostrar na chamada, ou `null` pra tirar. */
  note: (text: string | null) => void;
};

export class CallMic {
  /** Tem um microfone na chamada, aberto e com o aviso de entrada já tocado. */
  on = $state(false);
  /** Sendo aberto agora. */
  opening = $state(false);
  /** Você está no canal sem microfone nenhum, só ouvindo. */
  missing = $state(false);
  /** Nome do último que abriu. */
  label = $state("");

  /** Você escolheu ficar no mudo. */
  private wantsMute = $state(false);
  /** O microfone parou no meio da chamada: só volta ao ar com um clique. */
  private needsClick = $state(false);

  private pipe: MicPipeline | null = null;
  /** Saiu do canal, mas espera o aviso de saída acabar pra fechar. */
  private parting: MicPipeline | null = null;
  private lostAt = -Infinity;

  constructor(private readonly hooks: MicHooks) {}

  get muted(): boolean {
    return this.wantsMute || this.needsClick;
  }

  /** Está numa chamada, com ou sem microfone aberto. */
  get inCall(): boolean {
    return this.pipe !== null;
  }

  /** Entrando num canal. Devolve o som que vai pras conexões: silêncio, até o
   * `bring`. Trocando de canal, ou voltando logo, aproveita o que está aberto,
   * mas calado, pro aviso não ir junto. */
  start(): MediaStream {
    const pipe = this.pipe ?? this.takeParting() ?? this.create();
    this.pipe = pipe;
    this.on = false;
    this.label = pipe.label;
    this.hooks.changed();
    return pipe.stream;
  }

  /**
   * Depois que o aviso de entrada acabar, abre o escolhido em Ajustes, se ainda
   * não é ele que está aberto, e solta a voz. Sem nenhum, a pessoa fica ouvindo.
   */
  async bring(sound: Promise<void> | null, clicked = false): Promise<void> {
    const { pipe } = this;
    // Trocou de canal com ele ainda abrindo: o pedido de antes continua valendo.
    if (!pipe || this.opening) return;
    const right = () => pipe.isOpen && pipe.asked === settings.micId;
    this.opening = true;
    try {
      await this.tune();
      await atMost(sound, CHIME_CAP_MS);
      if (this.pipe !== pipe) return;
      if (!right() && !(await this.open(pipe, settings.micId))) return;
      if (this.pipe !== pipe) return;
      if (clicked) this.wantsMute = this.needsClick = false;
      this.ready(pipe);
    } catch (e) {
      this.failed(pipe, e);
    } finally {
      if (this.pipe === pipe) this.opening = false;
    }
  }

  /**
   * Saindo do canal: mudo na hora, fechado quando o aviso de saída acabar. Sem
   * aviso, ou sem microfone aberto ainda, fecha já.
   */
  release(sound: Promise<void> | null): void {
    const { pipe } = this;
    this.pipe = null;
    this.on = this.opening = this.missing = this.needsClick = false;
    if (!pipe) return;
    pipe.setEnabled(false);
    if (!sound || !pipe.isOpen) {
      pipe.close();
      return;
    }
    this.parting = pipe;
    void atMost(sound, CHIME_CAP_MS).finally(() => {
      if (this.parting === pipe) this.takeParting()?.close();
    });
  }

  /** O botão: liga, desliga ou, sem microfone, tenta abrir. */
  async click(): Promise<void> {
    if (this.missing) return this.bring(null, true);
    const on = this.muted;
    this.wantsMute = !on;
    this.needsClick = false;
    if (on) this.hooks.note(null);
    this.hooks.changed();
  }

  /** Troca pelo escolhido em Ajustes. Se falhar, o de antes continua. */
  async pick(deviceId: string | null): Promise<void> {
    const { pipe } = this;
    if (!pipe) return;
    let used: boolean;
    try {
      used = await within(pipe.setDevice(deviceId, false), OPEN_WAIT_MS);
    } catch (e) {
      pipe.cancelOpening();
      // O pedido pode ter passado na frente de um que ainda abria.
      this.failed(pipe, e);
      throw e;
    }
    if (this.pipe !== pipe) return;
    if (!used) throw new Error("outro microfone abriu na frente");
    this.needsClick = false;
    this.ready(pipe);
  }

  /**
   * Os aparelhos mudaram. Volta pro escolhido em Ajustes se ele reapareceu ou, no
   * padrão do Windows, vai atrás do padrão novo: o Chromium não troca um microfone
   * já aberto. O de antes segue valendo até o outro abrir, e o mudo não muda.
   */
  async follow(change: { defaultMoved: boolean }): Promise<void> {
    const { pipe } = this;
    if (!pipe?.isOpen || !this.on || this.opening) return;
    const chosen = settings.micId;
    const back = chosen !== null && pipe.using !== chosen && settings.hasMic(chosen);
    if (!back && !(change.defaultMoved && pipe.using === null)) return;
    this.opening = true;
    try {
      if (!(await this.open(pipe, back ? chosen : null)) || this.pipe !== pipe) return;
      // Conta como o escolhido: trocar de canal não sai atrás de outro.
      pipe.asked = chosen;
      this.ready(pipe);
      console.info(`[mic] acompanhando o Windows: ${pipe.label}`);
    } catch (e) {
      console.warn("[mic] não troquei de aparelho", e);
      if (this.pipe === pipe) alerts.show("mic_switch");
    } finally {
      if (this.pipe === pipe) this.opening = false;
    }
  }

  /** Aplica volume, supressor e corte como estão em Ajustes. */
  async tune(): Promise<void> {
    this.pipe?.setVolume(settings.micVolume);
    await this.pipe?.setSuppression(settings.noiseSuppression);
    await this.pipe?.setGate(settings.gate);
  }

  /** Solta ou cala a trilha que vai pras conexões. */
  transmit(on: boolean): void {
    this.pipe?.setEnabled(on);
  }

  private create(): MicPipeline {
    const pipe = MicPipeline.silent({
      suppress: settings.noiseSuppression,
      volume: settings.micVolume,
      gate: settings.gate,
    });
    pipe.onLost = (label) => void this.replace(pipe, label);
    this.lostAt = -Infinity;
    return pipe;
  }

  private takeParting(): MicPipeline | null {
    const pipe = this.parting;
    this.parting = null;
    return pipe;
  }

  /**
   * Abre sem esperar pra sempre. Se responder depois do prazo (a pessoa demorou
   * a dar a permissão), entra mesmo assim, no mudo. Devolve `false` se o pedido
   * perdeu a vez.
   */
  private async open(pipe: MicPipeline, deviceId: string | null): Promise<boolean> {
    const opening = pipe.setDevice(deviceId);
    try {
      return await within(opening, OPEN_WAIT_MS);
    } catch (e) {
      console.warn("[mic] não abriu", e);
      opening.then(
        (used) => {
          if (used && this.pipe === pipe && this.missing) this.ready(pipe);
        },
        () => {},
      );
      throw e;
    }
  }

  private ready(pipe: MicPipeline): void {
    this.missing = false;
    this.on = true;
    this.label = pipe.label;
    this.hooks.note(this.needsClick ? `O microfone abriu. ${CLICK}` : null);
    this.hooks.changed();
  }

  /** Não abriu: segue com o de antes, se ele ainda está aberto. */
  private failed(pipe: MicPipeline, e: unknown): void {
    if (this.pipe !== pipe) return;
    if (!pipe.isOpen) this.fail(micErrorText(e));
    else if (!this.on) this.ready(pipe);
  }

  /** Fica no canal só ouvindo. */
  private fail(reason: string): void {
    this.missing = this.needsClick = true;
    this.on = false;
    this.label = "";
    this.hooks.note(`${reason} Você está só ouvindo. ${CLICK}`);
    this.hooks.changed();
  }

  /**
   * Desconectaram o microfone no meio da chamada: abre o padrão do Windows, no
   * mudo. O escolhido em Ajustes continua escolhido e volta quando reaparecer
   * (`follow`), sem mexer no mudo.
   */
  private async replace(pipe: MicPipeline, label: string): Promise<void> {
    if (this.pipe !== pipe) return;
    const gone = `O microfone ${label ? `"${label}" ` : ""}foi desconectado.`;
    console.warn("[mic]", gone);
    const flapping = performance.now() - this.lostAt < FLAP_MS;
    this.lostAt = performance.now();
    this.needsClick = this.opening = true;
    this.on = false;
    this.label = "";
    this.hooks.note(`${gone} Procurando outro…`);
    this.hooks.changed();
    try {
      if (flapping) throw new Error("caiu duas vezes seguidas");
      const used = await this.open(pipe, null).catch(async () => {
        // O Windows pode levar um instante pra eleger outro.
        await sleep(SWAP_MS);
        return this.pipe === pipe && this.open(pipe, null);
      });
      if (!used || this.pipe !== pipe) return;
      // Conta como o escolhido: trocar de canal não sai atrás do que sumiu.
      pipe.asked = settings.micId;
      this.ready(pipe);
      if (this.needsClick) {
        this.hooks.note(`${gone} Pra falar pelo ${pipe.label ? `"${pipe.label}"` : "padrão do Windows"}, clique no botão do microfone.`);
      }
    } catch (e) {
      console.warn("[mic] sem outro", e);
      if (this.pipe === pipe) this.fail(gone);
    } finally {
      if (this.pipe === pipe) this.opening = false;
    }
  }
}
