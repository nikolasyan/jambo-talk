/**
 * Preferências de áudio e vídeo, salvas no próprio PC: microfone, câmera,
 * saída de som, supressor de ruído, qualidade da câmera e da tela, modo de
 * voz (aberto ou apertar pra falar), volumes e entrar no canal com um clique.
 */
import { listDevices, type Devices, type Quality } from "../rtc/media";

const KEY = "jambo.settings";

type Saved = {
  micId: string | null;
  camId: string | null;
  speakerId: string | null;
  noiseSuppression: boolean;
  camQuality: Quality;
  screenQuality: Quality;
  /** "aberto": o microfone fica ligado; "apertar": só enquanto segura a tecla. */
  voiceMode: VoiceMode;
  /** Tecla do apertar pra falar, no formato do Tauri (`F8`, `Shift+KeyV`). */
  pttKey: string;
  /** Clicar no nome do canal já entra nele. */
  joinOnClick: boolean;
  /** Fundo animado que segue o mouse. */
  animatedBackground: boolean;
  /** Carregamento com a Terra e o jambo em órbita (desligado: rodinha simples). */
  fancyLoader: boolean;
  /** Volume do seu microfone, de 0 a 2. */
  micVolume: number;
  /** Volume de cada pessoa, pelo id, de 0 a 4. Quem não está aqui fica em 1. */
  volumes: Record<string, number>;
};

export type VoiceMode = "aberto" | "apertar";

const DEFAULTS: Saved = {
  micId: null,
  camId: null,
  speakerId: null,
  noiseSuppression: true,
  camQuality: "alta",
  screenQuality: "media",
  voiceMode: "aberto",
  pttKey: "F8",
  joinOnClick: true,
  animatedBackground: true,
  fancyLoader: true,
  micVolume: 1,
  volumes: {},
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
  camQuality = $state<Quality>("alta");
  screenQuality = $state<Quality>("media");
  voiceMode = $state<VoiceMode>("aberto");
  pttKey = $state("F8");
  joinOnClick = $state(true);
  animatedBackground = $state(true);
  fancyLoader = $state(true);
  micVolume = $state(1);
  volumes = $state.raw<Record<string, number>>({});
  devices = $state.raw<Devices>({ mics: [], cams: [], speakers: [] });
  open = $state(false);

  constructor() {
    const saved = load();
    this.micId = saved.micId;
    this.camId = saved.camId;
    this.speakerId = saved.speakerId;
    this.noiseSuppression = saved.noiseSuppression;
    this.camQuality = saved.camQuality;
    this.screenQuality = saved.screenQuality;
    this.voiceMode = saved.voiceMode;
    this.pttKey = saved.pttKey;
    this.joinOnClick = saved.joinOnClick;
    this.animatedBackground = saved.animatedBackground;
    this.fancyLoader = saved.fancyLoader;
    this.micVolume = saved.micVolume;
    this.volumes = saved.volumes;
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

  save(): void {
    const saved: Saved = {
      micId: this.micId,
      camId: this.camId,
      speakerId: this.speakerId,
      noiseSuppression: this.noiseSuppression,
      camQuality: this.camQuality,
      screenQuality: this.screenQuality,
      voiceMode: this.voiceMode,
      pttKey: this.pttKey,
      joinOnClick: this.joinOnClick,
      animatedBackground: this.animatedBackground,
      fancyLoader: this.fancyLoader,
      micVolume: this.micVolume,
      volumes: this.volumes,
    };
    localStorage.setItem(KEY, JSON.stringify(saved));
  }
}

export const settings = new SettingsStore();
