/**
 * Áudio de quem está na chamada, com volume por pessoa de 0 a 400%.
 *
 * O `<audio>` só vai até 100%, então o som passa pelo Web Audio:
 * stream remoto → ganho → limitador → stream de saída, que toca num `<audio>`
 * (é ele que escolhe a saída de som com `setSinkId`).
 *
 * O limitador (um compressor rápido) segura os picos depois do ganho: dá pra
 * subir bastante quem fala baixo sem que um grito estoure e chie.
 *
 * O Chromium só "puxa" o áudio de um stream do WebRTC se ele também estiver
 * num elemento de mídia, por isso o stream original fica num `<audio>` mudo.
 */

let ctx: AudioContext | null = null;

function context(): AudioContext {
  ctx ??= new AudioContext();
  void ctx.resume();
  return ctx;
}

/** Volume máximo por pessoa: 4 = 400%. */
export const MAX_VOLUME = 4;

/** Volume máximo do som de uma tela: 2 = 200%. */
export const MAX_LIVE_VOLUME = 2;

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
  const dest = audio.createMediaStreamDestination();
  source.connect(gain);
  gain.connect(limiter);
  limiter.connect(dest);
  return {
    stream: dest.stream,
    setVolume: (volume) => {
      gain.gain.value = Math.max(0, Math.min(MAX_VOLUME, volume));
    },
    close: () => {
      source.disconnect();
      gain.disconnect();
      limiter.disconnect();
    },
  };
}
