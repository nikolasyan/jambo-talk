/**
 * Áudio de quem está na chamada, com volume por pessoa de 0 a 200%.
 *
 * O `<audio>` só vai até 100%, então o som passa por um GainNode do Web
 * Audio: stream remoto → ganho → stream de saída, que toca num `<audio>` (é
 * ele que escolhe a saída de som com `setSinkId`).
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

export type Playback = {
  /** O som com o volume aplicado, pra tocar. */
  stream: MediaStream;
  /** De 0 a 2 (0% a 200%). */
  setVolume: (volume: number) => void;
  close: () => void;
};

export function createPlayback(remote: MediaStream): Playback {
  const audio = context();
  const source = audio.createMediaStreamSource(remote);
  const gain = audio.createGain();
  const dest = audio.createMediaStreamDestination();
  source.connect(gain);
  gain.connect(dest);
  return {
    stream: dest.stream,
    setVolume: (volume) => {
      gain.gain.value = Math.max(0, Math.min(2, volume));
    },
    close: () => {
      source.disconnect();
      gain.disconnect();
    },
  };
}
