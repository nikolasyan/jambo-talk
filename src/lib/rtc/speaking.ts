/**
 * Detecta quem está falando, pra acender o anel verde em volta do avatar.
 *
 * Mede o volume de cada áudio a cada 100 ms. Depois de parar de falar, o anel
 * fica aceso mais um pouquinho, pra não piscar entre as palavras.
 */

const THRESHOLD = 0.02;
const HOLD_MS = 350;
const TICK_MS = 100;

type Watched = {
  source: MediaStreamAudioSourceNode;
  analyser: AnalyserNode;
  buffer: Float32Array<ArrayBuffer>;
  lastLoud: number;
  speaking: boolean;
};

export class SpeakingMeter {
  private ctx: AudioContext | null = null;
  private watched = new Map<string, Watched>();
  private timer: number | null = null;

  constructor(private readonly onChange: (id: string, speaking: boolean) => void) {}

  watch(id: string, stream: MediaStream): void {
    if (stream.getAudioTracks().length === 0) return;
    this.unwatch(id);
    this.ctx ??= new AudioContext();
    void this.ctx.resume();
    const source = this.ctx.createMediaStreamSource(stream);
    const analyser = this.ctx.createAnalyser();
    analyser.fftSize = 512;
    source.connect(analyser);
    this.watched.set(id, {
      source,
      analyser,
      buffer: new Float32Array(analyser.fftSize),
      lastLoud: 0,
      speaking: false,
    });
    this.timer ??= window.setInterval(() => this.tick(), TICK_MS);
  }

  unwatch(id: string): void {
    const w = this.watched.get(id);
    if (!w) return;
    w.source.disconnect();
    this.watched.delete(id);
    if (w.speaking) this.onChange(id, false);
  }

  clear(): void {
    for (const id of [...this.watched.keys()]) this.unwatch(id);
    if (this.timer !== null) window.clearInterval(this.timer);
    this.timer = null;
  }

  private tick(): void {
    const now = performance.now();
    for (const [id, w] of this.watched) {
      w.analyser.getFloatTimeDomainData(w.buffer);
      let sum = 0;
      for (const v of w.buffer) sum += v * v;
      const rms = Math.sqrt(sum / w.buffer.length);
      if (rms > THRESHOLD) w.lastLoud = now;
      const speaking = now - w.lastLoud < HOLD_MS;
      if (speaking !== w.speaking) {
        w.speaking = speaking;
        this.onChange(id, speaking);
      }
    }
  }
}
