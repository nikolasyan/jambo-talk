/**
 * A fila entre o som que o Rust captura e o que o Web Audio toca. O Rust entrega aos
 * pedaços, com atrasos, e o relógio dele nunca bate exatamente com o do Web Audio.
 *
 * Roda dentro do AudioWorklet (`soundWorklet.ts`): `pull` não pode criar objetos.
 */

export const RATE = 48_000;
const ms = (n: number) => (n * RATE) / 1000;

/** Quanto junta antes de tocar, pra um atraso pequeno não picotar. */
export const CUSHION = ms(60);
/** Passou disso, joga fora o mais velho: a tela não pode ficar na frente do som. */
export const LIMIT = ms(250);

/** Capacidade em quadros. Potência de 2, com folga pro limite mais um pedaço grande. */
const SIZE = 32_768;
const MASK = SIZE - 1;

/** Em quantos segundos a média do tamanho da fila acompanha uma mudança. */
const AVERAGE_S = 2;
/** A fila pode ficar assim de longe do ideal sem mexer no som... */
const TOLERANCE = ms(20);
/** ...e, depois de mexer, só para quando chega perto assim. */
const SETTLED = ms(2.5);
/** Acelera ou freia no máximo 0,3%: não dá pra ouvir. */
const MAX_CORRECTION = 0.003;
/** Todo corte (começo, falta de som, pulo) é emendado neste tanto de quadros. */
const SPLICE = 128;

/** O ponto entre `b` e `c`, por uma curva que passa pelos vizinhos (Catmull-Rom). */
function between(a: number, b: number, c: number, d: number, t: number): number {
  return b + 0.5 * t * (c - a + t * (2 * a - 5 * b + 4 * c - d + t * (3 * (b - c) + d - a)));
}

export class SoundQueue {
  private readonly left = new Float32Array(SIZE);
  private readonly right = new Float32Array(SIZE);
  /** Quadros lidos e escritos desde o começo. Só crescem; a posição é `& MASK`. */
  private read = 0;
  private written = 0;
  private playing = false;

  private average = CUSHION;
  private correcting = false;
  /** Quanto anda por quadro tocado. Exatamente 1 deixa o som intacto. */
  private step = 1;
  /** O pedaço de quadro que já andou, de 0 a 1. */
  private part = 0;

  /** O próximo quadro não continua o anterior: a diferença some aos poucos, sem clique. */
  private jumped = false;
  private splice = 0;
  private gapLeft = 0;
  private gapRight = 0;
  private lastLeft = 0;
  private lastRight = 0;

  /** Quantos quadros estão esperando. */
  get level(): number {
    return this.written - this.read;
  }

  /** A velocidade agora: 1 é sem correção. */
  get speed(): number {
    return this.step;
  }

  /** Guarda um pedaço do Rust: estéreo intercalado, 16 bits. */
  push(pcm: Int16Array): void {
    const frames = pcm.length >> 1;
    for (let i = Math.max(0, frames - LIMIT); i < frames; i++) {
      const at = this.written++ & MASK;
      this.left[at] = pcm[2 * i] / 32_768;
      this.right[at] = pcm[2 * i + 1] / 32_768;
    }
    if (this.level > LIMIT) {
      this.read = this.written - CUSHION;
      this.restart();
    }
  }

  /** Preenche a saída. Sem som na fila, sai silêncio até o colchão encher de novo. */
  pull(left: Float32Array, right: Float32Array): void {
    if (!this.playing && this.level >= CUSHION) {
      this.playing = true;
      this.restart();
    }
    if (this.playing) this.followClock(left.length);
    for (let i = 0; i < left.length; i++) {
      // No meio de dois quadros, a curva precisa também dos dois seguintes.
      if (this.playing && this.level < (this.part === 0 ? 1 : 3)) {
        this.playing = false;
        this.restart();
      }
      let l = 0;
      let r = 0;
      if (this.playing) {
        l = this.sample(this.left);
        r = this.sample(this.right);
        this.advance();
      }
      if (this.jumped) {
        this.jumped = false;
        this.splice = SPLICE;
        this.gapLeft = this.lastLeft - l;
        this.gapRight = this.lastRight - r;
      }
      if (this.splice > 0) {
        l += (this.gapLeft * this.splice) / SPLICE;
        r += (this.gapRight * this.splice) / SPLICE;
        this.splice -= 1;
      }
      left[i] = this.lastLeft = l;
      right[i] = this.lastRight = r;
    }
  }

  private restart(): void {
    this.average = CUSHION;
    this.correcting = false;
    this.step = 1;
    this.part = 0;
    this.jumped = true;
  }

  private sample(from: Float32Array): number {
    const at = this.read;
    if (this.part === 0) return from[at & MASK];
    return between(from[(at - 1) & MASK], from[at & MASK], from[(at + 1) & MASK], from[(at + 2) & MASK], this.part);
  }

  private advance(): void {
    this.read += 1;
    this.part += this.step - 1;
    if (this.part >= 0 && this.part < 1) return;
    if (this.correcting) {
      const whole = Math.floor(this.part);
      this.read += whole;
      this.part -= whole;
    } else {
      // A correção acabou e a posição está em cima de um quadro: volta ao som intacto.
      this.read += Math.round(this.part);
      this.part = 0;
      this.step = 1;
    }
  }

  /** Fila crescendo é o Rust mais rápido que o Web Audio: toca um tico mais rápido. */
  private followClock(frames: number): void {
    this.average += ((this.level - this.average) * frames) / (RATE * AVERAGE_S);
    const extra = this.average - CUSHION;
    if (Math.abs(extra) > TOLERANCE) this.correcting = true;
    else if (Math.abs(extra) < SETTLED) this.correcting = false;
    if (!this.correcting) return;
    // Desfaz a diferença em uns 10 segundos.
    this.step = 1 + Math.max(-MAX_CORRECTION, Math.min(MAX_CORRECTION, extra / RATE / 10));
  }
}
