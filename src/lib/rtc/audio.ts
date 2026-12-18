/**
 * O microfone que vai pra chamada, com o supressor de ruído RNNoise.
 *
 * O caminho do som é: microfone → (RNNoise, se ligado) → volume → saída. A trilha de
 * saída nunca muda, então trocar de microfone ou ligar e desligar o
 * supressor não precisa renegociar as conexões.
 *
 * O RNNoise roda em WASM dentro de um AudioWorklet e só funciona a 48 kHz,
 * por isso o AudioContext é criado nessa taxa.
 */
import { loadRnnoise, RnnoiseWorkletNode } from "@sapphi-red/web-noise-suppressor";
import rnnoiseWorklet from "@sapphi-red/web-noise-suppressor/rnnoiseWorklet.js?url";
import rnnoiseWasm from "@sapphi-red/web-noise-suppressor/rnnoise.wasm?url";
import rnnoiseSimdWasm from "@sapphi-red/web-noise-suppressor/rnnoise_simd.wasm?url";

import { getMicrophone, stopStream } from "./media";

let wasm: Promise<ArrayBuffer> | null = null;

export class MicPipeline {
  private raw: MediaStream | null = null;
  private source: MediaStreamAudioSourceNode | null = null;
  private rnnoise: RnnoiseWorkletNode | null = null;
  private workletLoaded = false;
  private readonly dest: MediaStreamAudioDestinationNode;
  /** Volume do microfone, de 0 a 2 (0% a 200%). */
  private readonly gain: GainNode;

  private constructor(
    private readonly ctx: AudioContext,
    private suppress: boolean,
  ) {
    this.dest = ctx.createMediaStreamDestination();
    this.gain = ctx.createGain();
    this.gain.connect(this.dest);
  }

  /** Abre o microfone escolhido (ou o padrão) já ligado no supressor. */
  static async open(
    deviceId: string | null,
    suppress: boolean,
    volume = 1,
  ): Promise<MicPipeline> {
    const ctx = new AudioContext({ sampleRate: 48_000 });
    const pipeline = new MicPipeline(ctx, suppress);
    pipeline.setVolume(volume);
    try {
      await pipeline.setDevice(deviceId);
    } catch (e) {
      void ctx.close();
      throw e;
    }
    void ctx.resume();
    return pipeline;
  }

  /** O som já tratado, que vai pras conexões. */
  get stream(): MediaStream {
    return this.dest.stream;
  }

  get suppressing(): boolean {
    return this.suppress && this.rnnoise !== null;
  }

  /** Troca de microfone sem derrubar a chamada. */
  async setDevice(deviceId: string | null): Promise<void> {
    // Com o RNNoise ligado, o supressor do navegador sai, pra não tratar duas vezes.
    const raw = await getMicrophone(deviceId, !this.suppress);
    stopStream(this.raw);
    this.raw = raw;
    this.source?.disconnect();
    this.source = this.ctx.createMediaStreamSource(raw);
    await this.wire();
  }

  /** Liga ou desliga o RNNoise. */
  async setSuppression(on: boolean): Promise<void> {
    if (on === this.suppress) return;
    this.suppress = on;
    // O supressor do navegador entra e sai junto, ao contrário do RNNoise.
    await this.raw?.getAudioTracks()[0]?.applyConstraints({ noiseSuppression: !on }).catch(() => {});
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

  /** Nome do microfone em uso. */
  get label(): string {
    return this.raw?.getAudioTracks()[0]?.label ?? "";
  }

  close(): void {
    this.source?.disconnect();
    this.rnnoise?.disconnect();
    this.rnnoise?.destroy();
    stopStream(this.raw);
    stopStream(this.dest.stream);
    void this.ctx.close();
  }

  private async wire(): Promise<void> {
    if (!this.source) return;
    this.source.disconnect();
    this.rnnoise?.disconnect();
    if (this.suppress) {
      try {
        const node = await this.ensureRnnoise();
        this.source.connect(node);
        node.connect(this.gain);
        return;
      } catch (e) {
        console.warn("[audio] RNNoise indisponível, seguindo sem", e);
      }
    }
    this.source.connect(this.gain);
  }

  private async ensureRnnoise(): Promise<RnnoiseWorkletNode> {
    if (this.rnnoise) return this.rnnoise;
    wasm ??= loadRnnoise({ url: rnnoiseWasm, simdUrl: rnnoiseSimdWasm });
    const wasmBinary = await wasm;
    if (!this.workletLoaded) {
      await this.ctx.audioWorklet.addModule(rnnoiseWorklet);
      this.workletLoaded = true;
    }
    this.rnnoise = new RnnoiseWorkletNode(this.ctx, { wasmBinary, maxChannels: 1 });
    return this.rnnoise;
  }
}
