/** Saída de som escolhida: conferir, testar e tocar os avisos do canal. */

type Sink = HTMLAudioElement & { setSinkId(id: string): Promise<void> };

/** O TypeScript ainda não conhece a saída do `AudioContext`. */
type SinkContext = AudioContext & { sinkId: string; setSinkId(id: string): Promise<void> };

/** Uma nota: frequência em Hz, quando começa e quanto dura, em segundos. */
type Note = { hz: number; at: number; secs: number };

type Sound = { notes: Note[]; wave: OscillatorType; loudness: number };

const TEST: Sound = {
  wave: "sine",
  loudness: 0.25,
  notes: [
    { hz: 523, at: 0, secs: 0.4 },
    { hz: 659, at: 0.18, secs: 0.4 },
    { hz: 784, at: 0.36, secs: 0.4 },
  ],
};

/**
 * Feitos pra não confundir um com o outro nem sem prestar atenção: quem entra
 * são três notas agudas, rápidas e subindo; quem sai, duas mais baixas, lentas
 * e descendo. Nada abaixo de uns 500 Hz: caixinha de notebook quase não toca
 * grave, e o aviso de saída some nela.
 */
const CHANNEL: Record<"entrou" | "saiu", Sound> = {
  entrou: {
    wave: "triangle",
    loudness: 0.2,
    notes: [
      { hz: 659, at: 0, secs: 0.16 },
      { hz: 880, at: 0.08, secs: 0.16 },
      { hz: 1319, at: 0.16, secs: 0.38 },
    ],
  },
  saiu: {
    wave: "triangle",
    loudness: 0.3,
    notes: [
      { hz: 784, at: 0, secs: 0.3 },
      { hz: 523, at: 0.2, secs: 0.55 },
    ],
  },
};

/** Folga pra saída de som acordar antes da primeira nota. */
const LEAD_SECS = 0.15;

/** Quanto esperar a saída de som responder antes de desistir dela. */
const ANSWER_MS = 1_000;

/** Sem tocar nada por esse tempo, solta a saída de som. */
const IDLE_MS = 10_000;

/** Dá erro se a saída escolhida não existe mais. `null` é a padrão do Windows. */
export async function checkSpeaker(deviceId: string | null): Promise<void> {
  await (new Audio() as Sink).setSinkId(deviceId ?? "");
}

/** Toca três notinhas na saída escolhida. Termina quando o som acaba. */
export function playTestSound(deviceId: string | null): Promise<void> {
  return play(deviceId, TEST);
}

/** Aviso de que alguém entrou ou saiu do canal. */
export async function playChannelSound(
  deviceId: string | null,
  which: "entrou" | "saiu",
): Promise<void> {
  const sound = CHANNEL[which];
  try {
    await play(deviceId, sound);
    console.info(`[som] aviso tocado: ${which}`);
  } catch (e) {
    console.warn("[som] aviso do canal", which, e);
    // A saída escolhida sumiu: melhor ouvir na padrão do que não ouvir.
    if (deviceId && e instanceof DOMException) {
      await play(null, sound).catch((e) => console.warn("[som] saída padrão", which, e));
    }
  }
}

/**
 * Um contexto só pra todos os avisos, direto na saída escolhida. Abrir e
 * fechar um a cada aviso dependia de o Windows acordar a saída a tempo.
 */
let shared: SinkContext | null = null;
let idle: number | undefined;
let playing = 0;

/** A saída não respondeu e nenhuma nota saiu: dá pra tentar de novo. */
class Stuck extends Error {}

/** Toca. Se a saída travou antes da primeira nota, tenta mais uma vez, do zero. */
async function play(deviceId: string | null, sound: Sound): Promise<void> {
  window.clearTimeout(idle);
  playing += 1;
  try {
    await playOnce(deviceId ?? "", sound).catch((e) => {
      if (!(e instanceof Stuck)) throw e;
      console.warn("[som] a saída travou, abrindo outra", e);
      return playOnce(deviceId ?? "", sound);
    });
  } finally {
    playing -= 1;
    if (playing === 0) idle = window.setTimeout(() => void shared?.suspend(), IDLE_MS);
  }
}

async function playOnce(sink: string, sound: Sound): Promise<void> {
  const ctx = (shared ??= new AudioContext() as SinkContext);
  try {
    if (ctx.sinkId !== sink) await answer(ctx.setSinkId(sink), "trocar de saída");
    // Sempre, porque ele pode estar no meio de um `suspend`.
    await answer(ctx.resume(), "acordar");
    const start = ctx.currentTime + LEAD_SECS;
    let end = start;
    for (const { hz, at, secs } of sound.notes) {
      const note = ctx.createOscillator();
      const volume = ctx.createGain();
      const from = start + at;
      note.type = sound.wave;
      note.frequency.value = hz;
      volume.gain.setValueAtTime(0, from);
      volume.gain.linearRampToValueAtTime(sound.loudness, from + 0.015);
      volume.gain.exponentialRampToValueAtTime(0.001, from + secs);
      note.connect(volume).connect(ctx.destination);
      note.start(from);
      note.stop(from + secs);
      end = Math.max(end, from + secs);
    }
    // O relógio do contexto só anda se a saída estiver tocando de verdade.
    await sleep(LEAD_SECS * 1000 + 250);
    if (ctx.currentTime < start) throw new Stuck("o som não começou");
    await sleep((end - ctx.currentTime) * 1000 + 250);
    if (ctx.currentTime < end) throw new Error("a saída de som parou no meio");
  } catch (e) {
    // Contexto com problema não serve mais: o próximo aviso abre outro.
    if (shared === ctx) shared = null;
    void ctx.close().catch(() => {});
    throw e;
  }
}

const sleep = (ms: number) => new Promise<void>((done) => window.setTimeout(done, ms));

/**
 * Espera a saída de som, mas não pra sempre: se ela nunca responde, o aviso
 * ficava preso aqui e todos os seguintes ficavam mudos junto com ele.
 */
async function answer(step: Promise<void>, what: string): Promise<void> {
  let timer: number | undefined;
  const late = new Promise<never>((_, fail) => {
    timer = window.setTimeout(() => fail(new Stuck(`sem resposta ao ${what}`)), ANSWER_MS);
  });
  try {
    await Promise.race([step, late]);
  } finally {
    window.clearTimeout(timer);
  }
}
