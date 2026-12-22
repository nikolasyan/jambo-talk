/**
 * Áudio de quem está na chamada, com volume de 0 a 400% pra cada voz e cada tela.
 *
 * O `<audio>` só vai até 100%, então o som passa pelo Web Audio:
 * stream remoto → ganho → limitador → compensação → stream de saída, que toca num `<audio>`
 * (é ele que escolhe a saída de som com `setSinkId`).
 *
 * O limitador (um compressor rápido) segura os picos depois do ganho: dá pra
 * subir bastante quem fala baixo sem que um grito estoure e chie.
 *
 * O Chromium só "puxa" o áudio de um stream do WebRTC se ele também estiver
 * num elemento de mídia, por isso o stream original fica num `<audio>` mudo.
 *
 * Esse `<audio>` mudo também tem que ir pra saída escolhida (`routeTo`): é por
 * ele que o cancelamento de eco sabe de qual aparelho o som está saindo. Na saída
 * padrão, com outra escolhida, o microfone devolveria a voz de todo mundo.
 */

import { alerts } from "../alerts.svelte";

let ctx: AudioContext | null = null;

function context(): AudioContext {
  ctx ??= new AudioContext();
  void ctx.resume();
  return ctx;
}

/** Volume máximo de uma voz ou do som de uma tela: 4 = 400%. */
export const MAX_VOLUME = 4;

/**
 * O compressor do navegador aumenta tudo por conta própria, sem opção de
 * desligar: com os valores daqui, 1,305 vezes (2,3 dB), medido com
 * `OfflineAudioContext`. Isto desfaz, pra 100% soar como chegou. Mudou o
 * limitador, tem que medir de novo.
 */
const UNDO_MAKEUP = 1 / 1.30503;

/** O silêncio, em dB. */
export const SILENCE_DB = -100;
/** Uns 0,7 s de som: o bastante pra uma medida não cair no meio de uma pausa curta. */
const LEVEL_WINDOW = 32_768;

/** Como medir o volume com que cada som chega. Pela trilha: o som de uma tela toca num
 * stream diferente do que veio. */
const levels = new WeakMap<MediaStreamTrack, () => number | null>();

/**
 * O volume com que um som está chegando, em dB (0 é o máximo), antes do volume
 * escolhido aqui. `null` se ele não está tocando ou na primeira pergunta, que só
 * liga o medidor. As estatísticas do WebRTC não servem: contam depois do volume do
 * `<audio>`, que é mudo.
 */
export function levelOf(track: MediaStreamTrack): number | null {
  return levels.get(track)?.() ?? null;
}

export type Playback = {
  /** O som com o volume aplicado, pra tocar. */
  stream: MediaStream;
  /** De 0 a `MAX_VOLUME` (0% a 400%). */
  setVolume: (volume: number) => void;
  close: () => void;
};

export function createPlayback(remote: MediaStream): Playback {
  const audio = context();
  const source = audio.createMediaStreamSource(remote);
  const gain = audio.createGain();
  const limiter = audio.createDynamicsCompressor();
  limiter.threshold.value = -6;
  limiter.knee.value = 6;
  limiter.ratio.value = 20;
  limiter.attack.value = 0.003;
  limiter.release.value = 0.15;
  const undo = audio.createGain();
  undo.gain.value = UNDO_MAKEUP;
  const dest = audio.createMediaStreamDestination();
  source.connect(gain);
  gain.connect(limiter);
  limiter.connect(undo);
  undo.connect(dest);

  let meter: AnalyserNode | null = null;
  const level = () => {
    if (!meter) {
      meter = audio.createAnalyser();
      meter.fftSize = LEVEL_WINDOW;
      source.connect(meter);
      return null;
    }
    const samples = new Float32Array(LEVEL_WINDOW);
    meter.getFloatTimeDomainData(samples);
    let sum = 0;
    for (const v of samples) sum += v * v;
    return Math.max(SILENCE_DB, Math.round(10 * Math.log10(sum / LEVEL_WINDOW || 1e-10)));
  };
  const track = remote.getAudioTracks()[0];
  if (track) levels.set(track, level);
  return {
    stream: dest.stream,
    setVolume: (volume) => {
      gain.gain.value = Math.max(0, Math.min(MAX_VOLUME, volume));
    },
    close: () => {
      if (track && levels.get(track) === level) levels.delete(track);
      meter?.disconnect();
      source.disconnect();
      gain.disconnect();
      limiter.disconnect();
      undo.disconnect();
    },
  };
}

type Sink = HTMLMediaElement & { sinkId: string; setSinkId(id: string): Promise<void> };

/** A última saída pedida pra cada elemento: o `sinkId` só muda quando termina. */
const asked = new WeakMap<HTMLMediaElement, string>();

/** Manda um elemento pra uma saída de som. `null` é a padrão do Windows. */
export async function routeTo(el: HTMLMediaElement, deviceId: string | null): Promise<void> {
  const sink = el as Sink;
  const target = deviceId ?? "";
  if ((asked.get(el) ?? sink.sinkId) === target) return;
  asked.set(el, target);
  try {
    await sink.setSinkId(target);
  } catch (e) {
    // Fica onde estava. Esquece o pedido, pra um próximo tentar de verdade.
    if (asked.get(el) === target) asked.delete(el);
    console.warn("[audio] saída", e);
    alerts.show("speaker");
  }
}
