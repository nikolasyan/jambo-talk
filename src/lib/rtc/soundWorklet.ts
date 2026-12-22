/** Toca o som que o Rust captura. Roda na linha de áudio do navegador, fora da página. */
import { SoundQueue } from "./soundQueue";

// O TypeScript não traz os tipos do AudioWorklet.
declare class AudioWorkletProcessor {
  readonly port: MessagePort;
}
declare function registerProcessor(name: string, processor: new () => AudioWorkletProcessor): void;

registerProcessor(
  "som-do-rust",
  class extends AudioWorkletProcessor {
    private readonly queue = new SoundQueue();

    constructor() {
      super();
      this.port.onmessage = ({ data }: MessageEvent<ArrayBuffer>) => {
        // Só quadros inteiros: 2 canais de 2 bytes.
        this.queue.push(new Int16Array(data, 0, (data.byteLength >> 2) * 2));
      };
    }

    process(_: Float32Array[][], [[left, right]]: Float32Array[][]): boolean {
      this.queue.pull(left, right);
      return true;
    }
  },
);
