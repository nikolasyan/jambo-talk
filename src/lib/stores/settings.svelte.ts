/**
 * Preferências de áudio e vídeo, salvas no próprio PC: microfone, câmera,
 * saída de som, supressor de ruído, corte de sons baixos, qualidade da câmera
 * e da tela, modo de voz (aberto ou apertar pra falar), volumes e entrar no
 * canal com um clique.
 */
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
  /** Volume do som da tela de cada pessoa, pelo id, de 0 a 2. */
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
  joinOnClick: true,
  animatedBackground: true,
  jambos: true,
  fancyLoader: true,
  micVolume: 1,
  volumes: {},
  liveVolumes: {},
};

function load(): Saved {
  try {
    return { ...DEFAULTS, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return DEFAULTS;
  }
}

class SettingsStore {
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
  joinOnClick = $state(true);
  animatedBackground = $state(true);
  jambos = $state(true);
  fancyLoader = $state(true);
  micVolume = $state(1);
  volumes = $state.raw<Record<string, number>>({});
  liveVolumes = $state.raw<Record<string, number>>({});
  devices = $state.raw<Devices>({ mics: [], cams: [], speakers: [] });
  open = $state(false);

  constructor() {
    const saved = load();
    this.micId = saved.micId;
    this.camId = saved.camId;
    this.speakerId = saved.speakerId;
    this.noiseSuppression = saved.noiseSuppression;
    this.cutQuiet = saved.cutQuiet;
    this.gateThreshold = saved.gateThreshold;
    this.camQuality = saved.camQuality;
    this.screenQuality = saved.screenQuality;
    this.videoOnClick = saved.videoOnClick;
    this.voiceMode = saved.voiceMode;
    this.pttKey = saved.pttKey;
    this.channelSounds = saved.channelSounds;
    this.joinOnClick = saved.joinOnClick;
    this.animatedBackground = saved.animatedBackground;
    this.jambos = saved.jambos;
    this.fancyLoader = saved.fancyLoader;
    this.micVolume = saved.micVolume;
    this.volumes = saved.volumes;
    this.liveVolumes = saved.liveVolumes;
    navigator.mediaDevices?.addEventListener("devicechange", () => void this.refresh());
  }

  async refresh(): Promise<void> {
    try {
      this.devices = await listDevices();
    } catch {
      // Sem permissão ainda: a lista vem vazia.
    }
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

  /** Volume do som da tela de uma pessoa, de 0 a 2. */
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
    return {
      micId: this.micId,
      camId: this.camId,
      speakerId: this.speakerId,
      noiseSuppression: this.noiseSuppression,
      cutQuiet: this.cutQuiet,
      gateThreshold: this.gateThreshold,
      camQuality: this.camQuality,
      screenQuality: this.screenQuality,
      videoOnClick: this.videoOnClick,
      voiceMode: this.voiceMode,
      pttKey: this.pttKey,
      channelSounds: this.channelSounds,
      joinOnClick: this.joinOnClick,
      animatedBackground: this.animatedBackground,
      jambos: this.jambos,
      fancyLoader: this.fancyLoader,
      micVolume: this.micVolume,
      volumes: this.volumes,
      liveVolumes: this.liveVolumes,
    };
  }

  save(): void {
    localStorage.setItem(KEY, JSON.stringify(this.snapshot()));
  }
}

export const settings = new SettingsStore();
