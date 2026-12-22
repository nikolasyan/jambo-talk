/**
 * Preferências de áudio e vídeo, salvas no próprio PC: microfone, câmera,
 * saída de som, supressor de ruído, corte de sons baixos, qualidade da câmera
 * e da tela, modo de voz (aberto ou apertar pra falar), volumes e entrar no
 * canal com um clique.
 */
import { alerts } from "../alerts.svelte";
import { listDevices, type Devices, type Quality } from "../rtc/media";

const KEY = "jambo.settings";

/** Limites do ajuste de sensibilidade do corte de sons baixos, em dB. */
export const GATE_MIN = -60;
export const GATE_MAX = -20;

export type Saved = {
  micId: string | null;
  camId: string | null;
  speakerId: string | null;
  noiseSuppression: boolean;
  /** Corta do microfone o que ficar abaixo de `gateThreshold` (dB). */
  cutQuiet: boolean;
  gateThreshold: number;
  camQuality: Quality;
  screenQuality: Quality;
  /** Câmera e tela dos outros só vêm depois de clicar no quadro. */
  videoOnClick: boolean;
  /** "aberto": o microfone fica ligado; "apertar": só enquanto segura a tecla. */
  voiceMode: VoiceMode;
  /** Tecla do apertar pra falar, no formato do Tauri (`F8`, `Shift+KeyV`). */
  pttKey: string;
  /** Toca um aviso quando alguém entra ou sai do canal em que você está. */
  channelSounds: boolean;
  /** Sons curtos ao clicar e quando alguém entra ou sai da sua transmissão. */
  touchSounds: boolean;
  /** Clicar no nome do canal já entra nele. */
  joinOnClick: boolean;
  /** Fundo animado que segue o mouse. */
  animatedBackground: boolean;
  /** Cesta de jambos pra arremessar nos quadros, e os arremessos dos outros. */
  jambos: boolean;
  /** Carregamento com a Terra e o jambo em órbita (desligado: rodinha simples). */
  fancyLoader: boolean;
  /** Volume do seu microfone, de 0 a 2. */
  micVolume: number;
  /** Volume de cada pessoa, pelo id, de 0 a 4. Quem não está aqui fica em 1. */
  volumes: Record<string, number>;
  /** Volume do som da tela de cada pessoa, pelo id, de 0 a 4. */
  liveVolumes: Record<string, number>;
};

export type VoiceMode = "aberto" | "apertar";

const DEFAULTS: Saved = {
  micId: null,
  camId: null,
  speakerId: null,
  noiseSuppression: true,
  cutQuiet: false,
  gateThreshold: -40,
  camQuality: "alta",
  screenQuality: "media",
  videoOnClick: false,
  voiceMode: "aberto",
  pttKey: "F8",
  channelSounds: true,
  touchSounds: true,
  joinOnClick: true,
  animatedBackground: true,
  jambos: true,
  fancyLoader: true,
  micVolume: 1,
  volumes: {},
  liveVolumes: {},
};

const KEYS = Object.keys(DEFAULTS) as (keyof Saved)[];

/** Só os campos de `Saved`: o que uma versão antiga deixou a mais fica pra trás. */
function copy(from: Saved, to: Saved): void {
  const one = <K extends keyof Saved>(key: K) => (to[key] = from[key]);
  KEYS.forEach(one);
}

function load(): Saved {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch (e) {
    console.warn("[ajustes] ler", e);
    alerts.show("settings_lost");
    return DEFAULTS;
  }
}

class SettingsStore implements Saved {
  micId = $state<string | null>(null);
  camId = $state<string | null>(null);
  speakerId = $state<string | null>(null);
  noiseSuppression = $state(true);
  cutQuiet = $state(false);
  gateThreshold = $state(-40);
  camQuality = $state<Quality>("alta");
  screenQuality = $state<Quality>("media");
  videoOnClick = $state(false);
  voiceMode = $state<VoiceMode>("aberto");
  pttKey = $state("F8");
  channelSounds = $state(true);
  touchSounds = $state(true);
  joinOnClick = $state(true);
  animatedBackground = $state(true);
  jambos = $state(true);
  fancyLoader = $state(true);
  micVolume = $state(1);
  volumes = $state.raw<Record<string, number>>({});
  liveVolumes = $state.raw<Record<string, number>>({});
  devices = $state.raw<Devices>({ mics: [], cams: [], speakers: [] });
  open = $state(false);

  /** A lista de aparelhos mudou. Quem liga é a chamada. */
  onDevices: () => void = () => {};

  constructor() {
    copy(load(), this);
    navigator.mediaDevices?.addEventListener("devicechange", () => void this.refresh());
  }

  async refresh(): Promise<void> {
    try {
      this.devices = await listDevices();
    } catch {
      // Sem permissão ainda: a lista vem vazia.
      return;
    }
    this.onDevices();
  }

  hasMic(id: string): boolean {
    return this.devices.mics.some((d) => d.deviceId === id);
  }

  /** A saída escolhida em Ajustes não está conectada agora. Sem permissão, a lista
   * vem sem ids, e aí não dá pra saber. */
  get speakerMissing(): boolean {
    const { speakers } = this.devices;
    return (
      this.speakerId !== null &&
      speakers.some((d) => d.deviceId) &&
      !speakers.some((d) => d.deviceId === this.speakerId)
    );
  }

  /** Por onde o som sai agora: a escolhida ou, se ela sumiu, a padrão (`null`).
   * Uma saída desconectada não dá erro, só fica muda. */
  get speakerInUse(): string | null {
    return this.speakerMissing ? null : this.speakerId;
  }

  /** Volume de uma pessoa, de 0 a 4. */
  volumeOf(id: string): number {
    return this.volumes[id] ?? 1;
  }

  setVolumeOf(id: string, volume: number): void {
    const { [id]: _, ...rest } = this.volumes;
    this.volumes = volume === 1 ? rest : { ...rest, [id]: volume };
    this.save();
  }

  /** Volume do som da tela de uma pessoa, de 0 a 4. */
  liveVolumeOf(id: string): number {
    return this.liveVolumes[id] ?? 1;
  }

  setLiveVolumeOf(id: string, volume: number): void {
    const { [id]: _, ...rest } = this.liveVolumes;
    this.liveVolumes = volume === 1 ? rest : { ...rest, [id]: volume };
    this.save();
  }

  /** Nível do corte em uso, ou `null` se estiver desligado. */
  get gate(): number | null {
    return this.cutQuiet ? this.gateThreshold : null;
  }

  /** Cópia de tudo o que está valendo agora. */
  snapshot(): Saved {
    const now = { ...DEFAULTS };
    copy(this, now);
    return now;
  }

  save(): void {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.snapshot()));
      alerts.solved("settings_unsaved");
    } catch (e) {
      console.warn("[ajustes] salvar", e);
      alerts.show("settings_unsaved");
    }
  }
}

export const settings = new SettingsStore();
