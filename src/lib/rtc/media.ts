/** Acesso ao microfone, à câmera, à tela e à lista de aparelhos. */

/** Qualidade escolhida pra câmera ou tela. */
export type Quality = "fluida" | "alta" | "media" | "leve";

/** Resolução, quadros por segundo e teto de banda de cada qualidade. */
export type VideoPreset = {
  width: number;
  height: number;
  frameRate: number;
  /** Teto do envio pra cada pessoa, em bits por segundo. */
  maxBitrate: number;
  label: string;
  hint: string;
};

export const QUALITIES: Quality[] = ["fluida", "alta", "media", "leve"];

/** A partir daqui o vídeo é tratado como movimento (jogo), não como texto. */
const MOTION_FPS = 60;

/** Câmera: com mais de 3 ligadas no canal, a alta cai pra média (ADR 0004). */
export const CAM_PRESETS: Record<Quality, VideoPreset> = {
  fluida: {
    width: 1280,
    height: 720,
    frameRate: 60,
    maxBitrate: 2_500_000,
    label: "Fluida",
    hint: "720p, 60 quadros · se a câmera aguentar",
  },
  alta: {
    width: 1280,
    height: 720,
    frameRate: 30,
    maxBitrate: 1_500_000,
    label: "Alta",
    hint: "720p, 30 quadros",
  },
  media: {
    width: 640,
    height: 360,
    frameRate: 30,
    maxBitrate: 600_000,
    label: "Média",
    hint: "360p, 30 quadros",
  },
  leve: {
    width: 320,
    height: 180,
    frameRate: 15,
    maxBitrate: 200_000,
    label: "Leve",
    hint: "180p, 15 quadros · internet fraca",
  },
};

/** Tela: a fluida pra jogo, a alta pra vídeo, a leve pra texto e slides. */
export const SCREEN_PRESETS: Record<Quality, VideoPreset> = {
  fluida: {
    width: 1920,
    height: 1080,
    frameRate: 60,
    maxBitrate: 6_000_000,
    label: "Fluida",
    hint: "1080p, 60 quadros · pra jogo, pesa na internet",
  },
  alta: {
    width: 1920,
    height: 1080,
    frameRate: 30,
    maxBitrate: 4_000_000,
    label: "Alta",
    hint: "1080p, 30 quadros",
  },
  media: {
    width: 1280,
    height: 720,
    frameRate: 30,
    maxBitrate: 2_000_000,
    label: "Média",
    hint: "720p, 30 quadros",
  },
  leve: {
    width: 854,
    height: 480,
    frameRate: 10,
    maxBitrate: 600_000,
    label: "Leve",
    hint: "480p, 10 quadros · bom pra texto",
  },
};

/**
 * Pede o microfone, com cancelamento de eco e ganho do navegador. O
 * supressor de ruído do navegador só entra quando o RNNoise está desligado.
 */
export function getMicrophone(
  deviceId: string | null,
  browserNoiseSuppression: boolean,
): Promise<MediaStream> {
  return navigator.mediaDevices.getUserMedia({
    audio: {
      deviceId: deviceId ? { exact: deviceId } : undefined,
      echoCancellation: true,
      noiseSuppression: browserNoiseSuppression,
      autoGainControl: true,
      channelCount: 1,
    },
    video: false,
  });
}

/**
 * Espera um aparelho abrir, mas não pra sempre: um driver travado, ou a
 * pergunta de permissão esquecida na tela, deixa o `getUserMedia` sem resposta.
 * O pedido continua correndo: quem chama cuida do que chegar atrasado.
 */
export async function within<T>(opening: Promise<T>, ms: number): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, fail) => {
    timer = setTimeout(() => fail(new DOMException("sem resposta", "TimeoutError")), ms);
  });
  try {
    return await Promise.race([opening, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** Pede a câmera escolhida (ou a padrão) na qualidade pedida. */
export function getCamera(deviceId: string | null, preset: VideoPreset): Promise<MediaStream> {
  return navigator.mediaDevices.getUserMedia({
    audio: false,
    video: {
      deviceId: deviceId ? { exact: deviceId } : undefined,
      width: { ideal: preset.width },
      height: { ideal: preset.height },
      frameRate: { ideal: preset.frameRate },
    },
  });
}

/**
 * Troca a qualidade de uma câmera ou tela já aberta, sem renegociar. Na tela
 * o limite é teto (`max`): uma janela pequena não é esticada.
 */
export async function applyPreset(
  stream: MediaStream | null,
  preset: VideoPreset,
  kind: "cam" | "screen",
): Promise<void> {
  const track = stream?.getVideoTracks()[0];
  if (!track) return;
  const limits =
    kind === "cam"
      ? {
          width: { ideal: preset.width },
          height: { ideal: preset.height },
          frameRate: { ideal: preset.frameRate },
        }
      : {
          width: { max: preset.width },
          height: { max: preset.height },
          frameRate: { max: preset.frameRate },
        };
  await track.applyConstraints(limits).catch((e) => console.warn("[video] qualidade", e));
  if (kind === "screen") track.contentHint = screenHint(preset);
}

/** Opções do `getDisplayMedia` que o TypeScript ainda não conhece. */
type ScreenOptions = DisplayMediaStreamOptions & {
  audio: MediaTrackConstraints & { restrictOwnAudio: boolean };
  systemAudio: "include" | "exclude";
  windowAudio: "window" | "system" | "exclude";
};

/** O WebView2 deste PC sabe tirar o som do próprio app da captura? */
function canLeaveOwnSoundOut(): boolean {
  const known = navigator.mediaDevices.getSupportedConstraints() as Record<string, boolean>;
  return known.restrictOwnAudio === true;
}

/**
 * Abre o seletor do Windows pra escolher a tela inteira ou uma janela, já na
 * qualidade escolhida e com a dica de conteúdo certa (`screenHint`).
 *
 * O som vai junto se a pessoa marcar a opção no seletor: de uma janela, só o
 * som daquele programa; da tela inteira, o som do PC menos o do Jambo Talk.
 * Sem essa última parte a galera ouviria a própria voz de volta, então, se
 * ela não funcionar, a tela vai sem som (ADR 0012).
 */
export async function getScreen(preset: VideoPreset): Promise<MediaStream> {
  const options: ScreenOptions = {
    video: {
      width: { max: preset.width },
      height: { max: preset.height },
      frameRate: { ideal: preset.frameRate, max: preset.frameRate },
    },
    audio: {
      restrictOwnAudio: true,
      // É música e jogo, não voz: nada de tratar o som.
      echoCancellation: false,
      noiseSuppression: false,
      autoGainControl: false,
    },
    systemAudio: canLeaveOwnSoundOut() ? "include" : "exclude",
    windowAudio: "window",
  };
  const stream = await navigator.mediaDevices.getDisplayMedia(options);
  const video = stream.getVideoTracks()[0];
  if (video) video.contentHint = screenHint(preset);
  const wholeScreen = video?.getSettings().displaySurface === "monitor";
  for (const sound of stream.getAudioTracks()) {
    const settings = sound.getSettings() as MediaTrackSettings & { restrictOwnAudio?: boolean };
    if (wholeScreen && settings.restrictOwnAudio !== true) {
      console.warn("[tela] o som do app não saiu da captura: compartilhando sem som");
      sound.stop();
      stream.removeTrack(sound);
      continue;
    }
    sound.contentHint = "music";
  }
  return stream;
}

/**
 * `motion` faz o WebRTC segurar os quadros e baixar a nitidez quando falta
 * banda (bom pra jogo); `detail` faz o contrário (bom pra texto).
 */
function screenHint(preset: VideoPreset): string {
  return preset.frameRate >= MOTION_FPS ? "motion" : "detail";
}

export type Devices = {
  mics: MediaDeviceInfo[];
  cams: MediaDeviceInfo[];
  speakers: MediaDeviceInfo[];
};

/** Lista microfones, câmeras e saídas de som. Os nomes só aparecem depois
 * que o app já teve permissão pra usar algum deles. */
export async function listDevices(): Promise<Devices> {
  const all = await navigator.mediaDevices.enumerateDevices();
  return {
    mics: all.filter((d) => d.kind === "audioinput"),
    cams: all.filter((d) => d.kind === "videoinput"),
    speakers: all.filter((d) => d.kind === "audiooutput"),
  };
}

/** Para todas as trilhas, o que apaga a luz de "microfone/câmera em uso". */
export function stopStream(stream: MediaStream | null): void {
  stream?.getTracks().forEach((track) => track.stop());
}
