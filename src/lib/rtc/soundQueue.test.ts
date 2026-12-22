/** A fila do som da tela: atrasos, sobras e relógios que não batem. */
import { expect, it } from "vitest";

import { CUSHION, LIMIT, RATE, SoundQueue } from "./soundQueue";

const CHUNK = 960;
const BLOCK = 128;

/** Um pedaço estéreo: o lado direito é o esquerdo com o sinal trocado. */
const chunk = (frames: number, wave: (n: number) => number, from = 0) => {
  const pcm = new Int16Array(frames * 2);
  for (let i = 0; i < frames; i++) {
    pcm[2 * i] = Math.round(wave(from + i));
    pcm[2 * i + 1] = -pcm[2 * i];
  }
  return pcm;
};
const pull = (queue: SoundQueue, frames = BLOCK) => {
  const [left, right] = [new Float32Array(frames), new Float32Array(frames)];
  queue.pull(left, right);
  return { left, right };
};
const tone = (n: number) => 8000 * Math.sin((2 * Math.PI * 440 * n) / RATE);
/** O maior passo entre dois quadros seguidos do tom acima, com uma folga. */
const SMOOTH = ((8000 / 32_768) * 2 * Math.PI * 440 * 1.05) / RATE;

/** Toca por um tempo com o Rust andando `drift` vezes a velocidade do Web Audio. */
function run(queue: SoundQueue, seconds: number, drift: number) {
  let [sent, last, worst] = [0, 0, 0];
  const speeds: number[] = [];
  for (let played = 0; played < seconds * RATE; played += BLOCK) {
    while (sent + CHUNK <= played * drift + CUSHION) {
      queue.push(chunk(CHUNK, tone, sent));
      sent += CHUNK;
    }
    for (const v of pull(queue).left) {
      worst = Math.max(worst, Math.abs(v - last));
      last = v;
    }
    speeds.push(queue.speed);
  }
  return { worst, speeds };
}

it("só toca depois de juntar o colchão", () => {
  const queue = new SoundQueue();
  queue.push(chunk(CUSHION - 1, () => 1000));
  expect(pull(queue).left.every((v) => v === 0)).toBe(true);
  queue.push(chunk(1, () => 1000));
  expect(pull(queue).left.at(-1)).toBeGreaterThan(0);
});

it("sem correção, o som sai idêntico ao que entrou, cada lado no seu", () => {
  const queue = new SoundQueue();
  const wave = (n: number) => ((n * 7919) % 65_535) - 32_767;
  queue.push(chunk(CUSHION, wave));
  pull(queue); // A emenda do começo.
  for (let block = 1; block < 20; block++) {
    const { left, right } = pull(queue);
    for (let i = 0; i < BLOCK; i++) {
      expect(left[i]).toBe(wave(block * BLOCK + i) / 32_768);
      expect(right[i]).toBe(-left[i]);
    }
  }
});

it("faltou som: silêncio, sem clique, e junta o colchão de novo", () => {
  const queue = new SoundQueue();
  queue.push(chunk(CUSHION, () => 16_384));
  const heard = [...pull(queue, CUSHION + 1000).left];
  const steps = heard.map((v, i) => Math.abs(v - (heard[i - 1] ?? 0)));
  expect(Math.max(...steps)).toBeLessThan(0.01);
  expect(heard.at(-1)).toBe(0);
  queue.push(chunk(CHUNK, () => 16_384));
  expect(pull(queue).left.every((v) => v === 0)).toBe(true);
  queue.push(chunk(CUSHION - CHUNK, () => 16_384));
  expect(pull(queue).left.at(-1)).toBeGreaterThan(0.4);
});

it("chegou demais de uma vez: fica só com o mais novo", () => {
  const queue = new SoundQueue();
  queue.push(chunk(LIMIT, tone));
  expect(queue.level).toBe(LIMIT);
  queue.push(chunk(CHUNK, tone, LIMIT));
  expect(queue.level).toBe(CUSHION);
  pull(queue);
  const next = LIMIT + CHUNK - CUSHION + BLOCK;
  expect(pull(queue).left[0]).toBeCloseTo(tone(next) / 32_768, 4);
  queue.push(chunk(RATE * 3, tone)); // Maior que a fila inteira.
  expect(queue.level).toBe(CUSHION);
});

it("relógios iguais: nunca mexe na velocidade", () => {
  expect(run(new SoundQueue(), 20, 1).speeds.every((s) => s === 1)).toBe(true);
});

it.each([1.0005, 0.9995])("relógio do Rust a %f: corrige sem clique, sem faltar nem sobrar", (drift) => {
  const queue = new SoundQueue();
  const { worst, speeds } = run(queue, 100, drift);
  // Uma falta ou um pulo voltaria a velocidade pra 1 com a fila longe do ideal.
  expect(worst).toBeLessThan(SMOOTH);
  expect(queue.level).toBeGreaterThan(CUSHION / 3);
  expect(queue.level).toBeLessThan(CUSHION * 2);
  expect(speeds.some((s) => s !== 1)).toBe(true);
  expect(speeds.every((s) => Math.abs(s - 1) <= 0.003)).toBe(true);
});

it("depois de corrigir, volta à velocidade exata", () => {
  const queue = new SoundQueue();
  run(queue, 1, 1);
  queue.push(chunk(CUSHION, tone)); // 60 ms a mais de uma vez.
  const { speeds } = run(queue, 90, 1);
  expect(speeds.some((s) => s > 1)).toBe(true);
  expect(speeds.at(-1)).toBe(1);
});
