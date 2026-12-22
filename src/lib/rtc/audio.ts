/**
 * O microfone que vai pra chamada, com o supressor de ruído RNNoise.
 *
 * O caminho do som é: microfone → (RNNoise, se ligado) → (corte de sons
 * baixos, se ligado) → volume → saída. A trilha de saída nunca muda, então
 * trocar de microfone ou mexer no tratamento não renegocia as conexões. Ela
 * existe até sem microfone nenhum: manda silêncio até um abrir.
 *
 * O corte fica depois do RNNoise, pra julgar o som já limpo, e antes do
 * volume, pra aumentar o microfone não mudar o ponto de corte.
 *
 * O RNNoise roda em WASM dentro de um AudioWorklet e só funciona a 48 kHz,
 * por isso o AudioContext é criado nessa taxa.
 */
import { alerts } from "../alerts.svelte";
import {
  loadRnnoise,
  NoiseGateWorkletNode,
  RnnoiseWorkletNode,
} from "@sapphi-red/web-noise-suppressor";
// `no-inline`: pequeno, ele viraria um `data:` no pacote, que a CSP do app barra.
import noiseGateWorklet from "@sapphi-red/web-noise-suppressor/noiseGateWorklet.js?url&no-inline";
import rnnoiseWorklet from "@sapphi-red/web-noise-suppressor/rnnoiseWorklet.js?url";
import rnnoiseWasm from "@sapphi-red/web-noise-suppressor/rnnoise.wasm?url";
import rnnoiseSimdWasm from "@sapphi-red/web-noise-suppressor/rnnoise_simd.wasm?url";

import { getMicrophone, stopStream } from "./media";

let wasm: Promise<ArrayBuffer> | null = null;

/** Depois de abrir, o corte só fecha quando o som cai isto abaixo do limite. */
const GATE_HYSTERESIS_DB = 8;

/** Quanto o corte espera em silêncio antes de fechar, pra não picotar a fala. */
const GATE_HOLD_MS = 300;

export type MicOptions = {
  /** Supressor de ruído (RNNoise). */
  suppress: boolean;
  /** Volume, de 0 a 2. */
  volume: number;
  /** Corta o que ficar abaixo deste nível, em dB. `null` não corta nada. */
  gate: number | null;
};

/**
 * Faz a peça trabalhar em um canal só. Sem isso, um microfone estéreo chega
 * com dois, o tratamento só preenche o primeiro e a voz sai pela metade.
 */
function mono<T extends AudioNode>(node: T): T {
  node.channelCount = 1;
  node.channelCountMode = "explicit";
  return node;
}

export class MicPipeline {
  /** O microfone em uso foi desconectado. Recebe o nome dele. */
  onLost: ((label: string) => void) | null = null;

  /** Que escolha de Ajustes o microfone aberto atende. */
  asked: string | null = null;

  /** O aparelho pedido de verdade: `null` é o padrão do Windows, inclusive quando
   * o escolhido não estava conectado. */
  using: string | null = null;

  private raw: MediaStream | null = null;
  /** Muda a cada pedido de microfone: um que abre atrasado não vale mais. */
  private asking = 0;
  private source: MediaStreamAudioSourceNode | null = null;
  private rnnoise: RnnoiseWorkletNode | null = null;
  private gateNode: NoiseGateWorkletNode | null = null;
  private loaded = new Map<string, Promise<void>>();
  /** Muda a cada montagem: uma montagem velha que termina depois não vale. */
  private wiring = 0;
  /** O som já limpo, antes do corte. É daqui que sai o medidor. */
  private readonly clean: GainNode;
  private readonly analyser: AnalyserNode;
  private readonly samples: Float32Array<ArrayBuffer>;
  private suppress: boolean;
  private gate: number | null;
  private readonly dest: MediaStreamAudioDestinationNode;
  /** Volume do microfone, de 0 a 2 (0% a 200%). */
  private readonly gain: GainNode;

  private constructor(
    private readonly ctx: AudioContext,
    options: MicOptions,
  ) {
    this.suppress = options.suppress;
    this.gate = options.gate;
    this.clean = mono(ctx.createGain());
    this.analyser = ctx.createAnalyser();
    this.analyser.fftSize = 1024;
    this.samples = new Float32Array(this.analyser.fftSize);
    this.clean.connect(this.analyser);
    this.dest = ctx.createMediaStreamDestination();
    this.gain = ctx.createGain();
    this.gain.connect(this.dest);
    this.setVolume(options.volume);
  }

  /** O caminho pronto, ainda sem microfone: só silêncio até um `setDevice`. */
  static silent(options: MicOptions): MicPipeline {
    const ctx = new AudioContext({ sampleRate: 48_000 });
    void ctx.resume();
    return new MicPipeline(ctx, options);
  }

  /** Abre o microfone escolhido (ou o padrão) já ligado no supressor. */
  static async open(deviceId: string | null, options: MicOptions): Promise<MicPipeline> {
    const pipeline = MicPipeline.silent(options);
    try {
      await pipeline.setDevice(deviceId);
    } catch (e) {
      pipeline.close();
      throw e;
    }
    return pipeline;
  }

  /** O som já tratado, que vai pras conexões. */
  get stream(): MediaStream {
    return this.dest.stream;
  }

  get suppressing(): boolean {
    return this.suppress && this.rnnoise !== null;
  }

  /** Nível do som agora, em dB (0 é o máximo, silêncio fica perto de -100). */
  level(): number {
    this.analyser.getFloatTimeDomainData(this.samples);
    let sum = 0;
    for (const v of this.samples) sum += v * v;
    const rms = Math.sqrt(sum / this.samples.length);
    return Math.max(-100, 20 * Math.log10(rms || 1e-5));
  }

  /**
   * Troca de microfone sem derrubar a chamada. Se falhar, o de antes continua
   * ligado. Com `fallback`, um microfone que sumiu vira o padrão do Windows.
   * Devolve `false` se este pedido perdeu a vez enquanto o microfone abria.
   */
  async setDevice(deviceId: string | null, fallback = true): Promise<boolean> {
    const turn = ++this.asking;
    // Com o RNNoise ligado, o supressor do navegador sai, pra não tratar duas vezes.
    let raw: MediaStream;
    let using = deviceId;
    try {
      raw = await getMicrophone(deviceId, !this.suppress);
    } catch (e) {
      // O microfone escolhido sumiu ou mudou de id (outro PC, outra porta
      // USB, app reinstalado): volta pro padrão do Windows.
      const name = e instanceof DOMException ? e.name : "";
      if (!fallback || !deviceId || (name !== "OverconstrainedError" && name !== "NotFoundError")) throw e;
      console.warn("[audio] microfone escolhido não encontrado, usando o padrão", name);
      alerts.show("mic_default");
      using = null;
      raw = await getMicrophone(null, !this.suppress);
    }
    if (turn !== this.asking) {
      // Fechou, ou outro pedido veio depois. Sem isso o microfone ficaria aberto.
      stopStream(raw);
      return false;
    }
    stopStream(this.raw);
    this.raw = raw;
    this.asked = deviceId;
    this.using = using;
    if (using === deviceId) alerts.solved("mic_default");
    this.source?.disconnect();
    this.source = this.ctx.createMediaStreamSource(raw);
    // Só dispara quando o aparelho some: `stop()` não avisa.
    raw.getAudioTracks()[0]?.addEventListener("ended", () => this.lost(raw), { once: true });
    await this.wire();
    return this.raw === raw; // Pode ter sumido, ou sido trocado, na montagem.
  }

  /** Desiste do microfone que ainda está abrindo, se houver. */
  cancelOpening(): void {
    this.asking += 1;
  }

  private lost(raw: MediaStream): void {
    if (this.raw !== raw) return;
    const label = this.label;
    this.source?.disconnect();
    this.source = null;
    this.raw = null;
    this.onLost?.(label);
  }

  /** Liga ou desliga o RNNoise. */
  async setSuppression(on: boolean): Promise<void> {
    if (on === this.suppress) return;
    this.suppress = on;
    // O supressor do navegador entra e sai junto, ao contrário do RNNoise.
    await this.raw
      ?.getAudioTracks()[0]
      ?.applyConstraints({ noiseSuppression: !on })
      .catch((e) => console.warn("[audio] supressor do navegador não trocou", e));
    await this.wire();
  }

  /** Liga, ajusta ou desliga (`null`) o corte de sons baixos. */
  async setGate(gate: number | null): Promise<void> {
    if (gate === this.gate) return;
    this.gate = gate;
    await this.wire();
  }

  /** Volume do microfone, de 0 a 2 (0% a 200%). */
  setVolume(volume: number): void {
    this.gain.gain.value = Math.max(0, Math.min(2, volume));
  }

  /** Liga ou desliga o som enviado (mudo), sem fechar o microfone. */
  setEnabled(enabled: boolean): void {
    this.stream.getAudioTracks().forEach((t) => (t.enabled = enabled));
  }

  /** Tem um microfone aberto agora. */
  get isOpen(): boolean {
    return this.raw !== null;
  }

  /** Nome do microfone em uso. */
  get label(): string {
    return this.raw?.getAudioTracks()[0]?.label ?? "";
  }

  close(): void {
    this.asking += 1;
    this.wiring += 1;
    this.onLost = null;
    // Primeiro o microfone: nada aqui pode deixar ele aberto.
    stopStream(this.raw);
    this.raw = null;
    stopStream(this.dest.stream);
    this.source?.disconnect();
    this.source = null;
    this.rnnoise?.disconnect();
    this.rnnoise?.destroy();
    this.gateNode?.disconnect();
    void this.ctx.close();
  }

  private async wire(): Promise<void> {
    if (!this.source) return;
    const turn = ++this.wiring;
    // Prepara tudo antes de mexer nos fios, pra não cortar o som à toa.
    let rnnoise: RnnoiseWorkletNode | null = null;
    if (this.suppress) {
      try {
        rnnoise = await this.ensureRnnoise();
      } catch (e) {
        console.warn("[audio] RNNoise indisponível, seguindo sem", e);
        alerts.show("noise");
      }
    }
    let gate: NoiseGateWorkletNode | null = null;
    if (this.gate !== null) {
      try {
        gate = await this.createGate(this.gate);
      } catch (e) {
        console.warn("[audio] corte de sons baixos indisponível, seguindo sem", e);
        alerts.show("gate");
      }
    }
    // Outra montagem começou, ou o microfone sumiu, enquanto esta se preparava.
    if (turn !== this.wiring || !this.source) return;

    this.source.disconnect();
    this.rnnoise?.disconnect();
    this.clean.disconnect();
    this.gateNode?.disconnect();
    this.gateNode = gate;

    if (rnnoise) this.source.connect(rnnoise).connect(this.clean);
    else this.source.connect(this.clean);
    this.clean.connect(this.analyser);
    if (gate) this.clean.connect(gate).connect(this.gain);
    else this.clean.connect(this.gain);
  }

  /** O corte é criado de novo a cada montagem: o processador dele morre se
   * ficar um instante sem entrada, e o limite só se escolhe ao criar. */
  private async createGate(threshold: number): Promise<NoiseGateWorkletNode> {
    await this.loadWorklet(noiseGateWorklet);
    return mono(
      new NoiseGateWorkletNode(this.ctx, {
        openThreshold: threshold,
        closeThreshold: threshold - GATE_HYSTERESIS_DB,
        holdMs: GATE_HOLD_MS,
        maxChannels: 1,
      }),
    );
  }

  private loadWorklet(url: string): Promise<void> {
    let loading = this.loaded.get(url);
    if (!loading) {
      loading = this.ctx.audioWorklet.addModule(url);
      this.loaded.set(url, loading);
    }
    return loading;
  }

  private async ensureRnnoise(): Promise<RnnoiseWorkletNode> {
    if (this.rnnoise) return this.rnnoise;
    wasm ??= loadRnnoise({ url: rnnoiseWasm, simdUrl: rnnoiseSimdWasm });
    const wasmBinary = await wasm;
    await this.loadWorklet(rnnoiseWorklet);
    // Outra montagem pode ter criado enquanto esta esperava.
    if (this.rnnoise) return this.rnnoise;
    this.rnnoise = mono(new RnnoiseWorkletNode(this.ctx, { wasmBinary, maxChannels: 1 }));
    return this.rnnoise;
  }
}
