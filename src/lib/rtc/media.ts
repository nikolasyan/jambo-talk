/** Acesso ao microfone, à câmera, à tela e à lista de aparelhos. */
import { alerts } from "../alerts.svelte";
import { commands } from "../api";
import { openScreenSound, type ScreenSound } from "./screenSound";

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
  await track.applyConstraints(limits).catch((e) => {
    console.warn("[video] qualidade", e);
    alerts.show("quality");
  });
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
 * No Windows 10, só o Rust pode separar os programas. O Chromium separa a partir
 * do Windows 11 (que ele conta como plataforma 13); no 10, pedir o som de
 * uma janela traz o do PC inteiro, com a voz da galera. Sem resposta, vale como 11.
 */
async function isWindows10(): Promise<boolean> {
  type Hints = { getHighEntropyValues(names: string[]): Promise<{ platformVersion?: string }> };
  const hints = (navigator as Navigator & { userAgentData?: Hints }).userAgentData;
  const found = await hints?.getHighEntropyValues(["platformVersion"]).catch(() => null);
  const version = Number.parseInt(found?.platformVersion ?? "", 10);
  return version > 0 && version < 13;
}

/** Por que a tela está indo sem som. */
export type Silence =
  /** O WebView2 não sabe separar o som do app, então nem oferece o som do PC. */
  | "sem-suporte"
  /** Windows 10, e nem o Rust conseguiu separar o som do app. */
  | "windows-10"
  /** A pessoa não ligou a opção de áudio no seletor. */
  | "nao-marcado"
  /** O som do app veio junto: mandar daria eco. */
  | "protegido"
  /** A janela escolhida é a do app, ou a do programa que abriu ele. */
  | "janela-do-app"
  /** Ia com som, e a captura caiu no meio. */
  | "caiu";

export type ScreenCapture = { stream: MediaStream; silence: Silence | null };

/** O número da janela no Windows. O Chromium põe ele no nome da trilha. */
function windowNumber(track: MediaStreamTrack | undefined): number | null {
  const found = /^window:(\d+)/.exec(track?.label ?? "");
  return found ? Number(found[1]) : null;
}

/** O som dessa janela levaria o do app, com a voz da galera? */
async function hasAppSound(window: number | null): Promise<boolean> {
  if (window === null) return false;
  return commands.windowHasAppSound(window).catch((e) => {
    console.warn("[tela] não sei de quem é a janela", e);
    return false;
  });
}

/** O som capturado pelo WebView2 traria a voz da galera de volta? Devolve o motivo. */
function echoRisk(sound: MediaStreamTrack): Silence | null {
  // Vale também pra janela: sem essa confirmação, o WebView2 não garante que o som é
  // só dela, e poderia vir o do PC inteiro.
  const settings = sound.getSettings() as MediaTrackSettings & { restrictOwnAudio?: boolean };
  return settings.restrictOwnAudio === true ? null : "protegido";
}

/** Quanto espera o Rust abrir o som, antes de seguir com o do WebView2. */
const RUST_SOUND_MS = 4_000;

/** O som capturado pelo Rust, ou `null` se este PC não souber. Se ele viu que o som
 * levaria a voz da galera, não adianta tentar pelo WebView2: devolve o motivo. */
function rustSound(window: number | null): Promise<ScreenSound | "janela-do-app" | null> {
  const opening = openScreenSound(window);
  return within(opening, RUST_SOUND_MS).catch((e) => {
    console.warn("[tela] o som pelo Rust não abriu", e);
    opening.then((late) => late.close(), () => {}); // Abriu tarde: não vale mais.
    return e === "janela-do-app" ? e : null;
  });
}

/** A tela parou de ser compartilhada enquanto o som dela abria. */
const STOPPED = "a tela parou antes de começar";

/** A tela não abriu porque a pessoa quis: fechou o seletor, ou parou logo em seguida. O
 * Windows negando dá o mesmo nome de erro, mas com "system" no texto. */
export function changedMind(e: unknown): boolean {
  if (!(e instanceof DOMException)) return false;
  return (e.name === "NotAllowedError" && !/system/i.test(e.message)) || e.message === STOPPED;
}

/** O que mais fechar quando um stream é parado (`stopStream`). */
const closers = new WeakMap<MediaStream, () => void>();

/**
 * Abre o seletor do Windows pra escolher a tela inteira ou uma janela, já na
 * qualidade escolhida e com a dica de conteúdo certa (`screenHint`).
 *
 * O som vai junto se a pessoa marcar a opção no seletor: de uma janela, só o
 * som daquele programa; da tela inteira, o som do PC menos o do Jambo Talk.
 * Quem captura é o Rust; se ele não conseguir, fica o som do WebView2. Sem tirar
 * o do app, a galera ouviria a própria voz de volta: se isso não funcionar, a tela
 * vai sem som (ADR 0012). Vale o mesmo pra uma janela cujo som traria o do app.
 * `silence` diz por que ficou sem som.
 */
export async function getScreen(preset: VideoPreset): Promise<ScreenCapture> {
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
  const surface = video?.getSettings().displaySurface ?? "?";
  const sound = stream.getAudioTracks()[0];
  const window = windowNumber(video);
  let silence: Silence | null = null;
  let ours: ScreenSound | null = null;
  if (!sound) {
    // Num WebView2 antigo, o seletor nem oferece o som da tela inteira. Sem a pessoa pedir,
    // ele não vai, nem pelo Rust.
    silence = surface === "monitor" && !canLeaveOwnSoundOut() ? "sem-suporte" : "nao-marcado";
  } else if (await hasAppSound(window)) {
    silence = "janela-do-app";
  } else {
    // Sem o número, o Rust não teria como achar a janela.
    const opened = window !== null || surface === "monitor" ? await rustSound(window) : null;
    if (opened === "janela-do-app") silence = opened;
    else if (opened) ours = opened;
    else silence = echoRisk(sound);
  }
  if (sound && (ours || silence)) {
    sound.stop();
    stream.removeTrack(sound);
  }
  if (ours) {
    stream.addTrack(ours.track);
    closers.set(stream, ours.close);
  }
  const going = stream.getAudioTracks()[0];
  if (going) going.contentHint = "music";
  if ((silence === "protegido" || silence === "sem-suporte") && (await isWindows10())) silence = "windows-10";
  if (video?.readyState === "ended") {
    // A pessoa parou enquanto o som abria, e quem chama não teria como saber.
    stopStream(stream);
    throw new DOMException(STOPPED, "AbortError");
  }
  const result = silence ? `sem som: ${silence}` : `com som, pelo ${ours ? "Rust" : "WebView2"}`;
  console.info(`[tela] compartilhando (${surface}), ${result}`);
  return { stream, silence };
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

/** Para todas as trilhas, o que apaga a luz de "microfone/câmera em uso", e a
 * captura de som do Rust, se este stream tiver uma. */
export function stopStream(stream: MediaStream | null): void {
  if (!stream) return;
  stream.getTracks().forEach((track) => track.stop());
  closers.get(stream)?.();
  closers.delete(stream);
}
