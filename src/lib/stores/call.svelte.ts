/**
 * A chamada: microfone, câmera, tela, malha WebRTC e quem está falando.
 *
 * As telas só leem este estado e chamam as ações (`join`, `leave`,
 * `toggleMute`, `toggleDeafen`, `toggleCam`, `toggleScreen`...). Quem
 * conversa com o WebRTC e com o Rust é este arquivo.
 */
import { commands, shortcut, type MemberView } from "../api";
import { shortcutLabel } from "../keys";
import { MicPipeline } from "../rtc/audio";
import { micErrorText } from "../rtc/checks";
import {
  applyPreset,
  CAM_PRESETS,
  getCamera,
  getMicrophone,
  getScreen,
  SCREEN_PRESETS,
  stopStream,
  type Quality,
  type VideoPreset,
} from "../rtc/media";
import type { LinkSample } from "../rtc/linkStatus";
import { Mesh, type MediaKind } from "../rtc/mesh";
import { checkSpeaker, playChannelSound } from "../rtc/speaker";
import { SpeakingMeter } from "../rtc/speaking";
import { group } from "./group.svelte";
import { jambos } from "./jambos.svelte";
import { profile } from "./profile.svelte";
import { settings, type Saved } from "./settings.svelte";

/** Acima disso, a câmera em qualidade alta cai pra média. */
const MAX_HD_CAMS = 3;

/** O que não deu pra aplicar em Ajustes, com o motivo. */
export type SettingsErrors = Partial<Record<keyof Saved, string>>;

class CallStore {
  /** Id do canal em que você está, ou `null`. */
  channel = $state<string | null>(null);
  muted = $state(false);
  deafened = $state(false);
  camOn = $state(false);
  screenOn = $state(false);
  joining = $state(false);
  /** A tecla do apertar pra falar está apertada agora. */
  pttDown = $state(false);
  error = $state<string | null>(null);
  /** Nome do microfone que abriu por último, pra confirmar a troca. */
  micInUse = $state("");

  /** Voz, câmera e tela de cada pessoa conectada, pelo id. */
  remoteAudio = $state.raw<Record<string, MediaStream>>({});
  remoteCam = $state.raw<Record<string, MediaStream>>({});
  remoteScreen = $state.raw<Record<string, MediaStream>>({});
  /** Som da tela de quem compartilha com som, pelo id. */
  remoteScreenSound = $state.raw<Record<string, MediaStream>>({});
  /** Sua câmera e sua tela, pra mostrar no seu quadro. */
  localCam = $state.raw<MediaStream | null>(null);
  localScreen = $state.raw<MediaStream | null>(null);
  /** Quem está falando agora, pelo id. */
  speaking = $state.raw<Record<string, boolean>>({});
  /** Estado da conexão com cada pessoa, pelo id. */
  peerState = $state.raw<Record<string, RTCPeerConnectionState>>({});
  /** Tentativas de conectar com cada pessoa, enquanto não conecta. */
  peerAttempts = $state.raw<Record<string, number>>({});

  /** Vídeos que você clicou pra ver (`id:cam`, `id:screen`), com "ver só ao clicar" ligado. */
  private watched = $state.raw<readonly string[]>([]);

  /** Quem estava no canal com você na última vez, pra avisar quem entrou e saiu. */
  private present: Set<string> | null = null;

  private mic: MicPipeline | null = null;
  private mesh: Mesh | null = null;
  private mutedBeforeDeafen = false;
  /** Câmera ou seletor de tela abrindo agora: outro clique espera. */
  private opening = new Set<"cam" | "screen">();
  /** Mais de 3 câmeras no canal: a alta e a fluida viram média. */
  crowded = $state(false);
  private meter = new SpeakingMeter((id, on) => {
    this.speaking = { ...this.speaking, [id]: on };
  });

  async join(channel: string): Promise<void> {
    if (this.channel === channel || this.joining) return;
    this.joining = true;
    this.error = null;
    try {
      if (this.channel) await this.disconnect();
      try {
        this.mic = await MicPipeline.open(
          settings.micId,
          {
            suppress: settings.noiseSuppression,
            volume: settings.micVolume,
            gate: settings.gate,
          },
        );
        this.micInUse = this.mic.label;
      } catch (e) {
        console.warn("[call] microfone", e);
        this.error = micErrorText(e);
        return;
      }
      this.applyMic();
      this.meter.watch(profile.id, this.mic.stream);
      this.mesh = new Mesh(profile.id, group.iceServers, this.mic.stream, {
        send: (to, payload) => {
          commands.signalSend(to, payload).catch((e) => console.warn("[rtc] envio", e));
        },
        onMedia: (id, kind, stream) => this.setRemote(id, kind, stream),
        onClosed: (id) => {
          for (const kind of ["audio", "cam", "screen"] as const) this.setRemote(id, kind, null);
          const { [id]: _, ...rest } = this.peerState;
          this.peerState = rest;
        },
        onState: (id, state) => {
          this.peerState = { ...this.peerState, [id]: state };
          if (state === "connected") this.setAttempts(id, 0);
        },
        onRetry: (id, attempt) => this.setAttempts(id, attempt),
        onJambo: (from, hit) => jambos.receive(from, hit),
        wants: (id) => ({ cam: this.watching(id, "cam"), screen: this.watching(id, "screen") }),
      });
      jambos.onHit = (hit) => this.mesh?.tossJambo(hit);
      await commands.channelJoin(channel);
      this.channel = channel;
      this.error = await this.armPtt();
      await this.publishMedia();
      this.reconcile(group.members);
      this.chime("entrou");
    } catch (e) {
      this.error = String(e);
      this.teardown();
      this.channel = null;
    } finally {
      this.joining = false;
    }
  }

  async leave(): Promise<void> {
    if (!this.channel) return;
    this.chime("saiu");
    await this.disconnect();
  }

  /** Aviso de entrada ou saída, se estiver ligado e com o áudio ligado. */
  private chime(which: "entrou" | "saiu"): void {
    if (settings.channelSounds && !this.deafened) {
      void playChannelSound(settings.speakerId, which);
    }
  }

  private async disconnect(): Promise<void> {
    this.teardown();
    this.channel = null;
    await commands.channelLeave().catch((e) => console.warn("[call] sair", e));
  }

  async toggleMute(): Promise<void> {
    if (this.deafened) {
      await this.toggleDeafen();
      return;
    }
    this.muted = !this.muted;
    this.applyMic();
    await this.publishMedia();
  }

  /** Desligar o áudio também desliga o microfone, como no Discord. */
  async toggleDeafen(): Promise<void> {
    this.deafened = !this.deafened;
    if (this.deafened) {
      this.mutedBeforeDeafen = this.muted;
      this.muted = true;
    } else {
      this.muted = this.mutedBeforeDeafen;
    }
    this.applyMic();
    await this.publishMedia();
  }

  async toggleCam(): Promise<void> {
    const mesh = this.mesh;
    if (!mesh) return;
    if (this.camOn) {
      this.stopCam();
    } else {
      const stream = await this.capture("cam", mesh, () => getCamera(settings.camId, this.camPreset()), () => {
        this.error = "Não consegui abrir a câmera. Ela está conectada e liberada pro app?";
      });
      if (!stream) return;
      this.localCam = stream;
      this.camOn = true;
      mesh.setVideoBitrate("cam", this.camPreset().maxBitrate);
      mesh.setVideo("cam", stream);
    }
    await this.publishMedia();
  }

  async toggleScreen(): Promise<void> {
    const mesh = this.mesh;
    if (!mesh) return;
    if (this.screenOn) {
      this.stopScreen();
    } else {
      // Sem aviso se falhar: é a pessoa que cancelou o seletor.
      const stream = await this.capture("screen", mesh, () => getScreen(SCREEN_PRESETS[settings.screenQuality]));
      if (!stream) return;
      this.localScreen = stream;
      // Quando a pessoa clica em "Parar de compartilhar" do Windows.
      stream.getVideoTracks()[0]?.addEventListener("ended", () => {
        if (this.localScreen === stream) {
          this.stopScreen();
          void this.publishMedia();
        }
      });
      this.screenOn = true;
      mesh.setVideoBitrate("screen", SCREEN_PRESETS[settings.screenQuality].maxBitrate);
      mesh.setVideo("screen", stream);
    }
    await this.publishMedia();
  }

  /**
   * Abre a câmera ou a tela. Demora, e nesse tempo a pessoa pode sair do canal:
   * se a chamada não é mais a mesma, fecha o que abriu e devolve `null`. Sem
   * isso a captura ficaria ligada, sem dono e sem botão pra desligar.
   */
  private async capture(
    kind: "cam" | "screen",
    mesh: Mesh,
    open: () => Promise<MediaStream>,
    onFail?: () => void,
  ): Promise<MediaStream | null> {
    if (this.opening.has(kind)) return null;
    this.opening.add(kind);
    try {
      const stream = await open();
      if (this.mesh === mesh) return stream;
      stopStream(stream);
    } catch (e) {
      console.warn("[call] captura", kind, e);
      if (this.mesh === mesh) onFail?.();
    } finally {
      this.opening.delete(kind);
    }
    return null;
  }

  /**
   * Aplica de uma vez o que mudou em Ajustes, na chamada ou fora dela. Cada
   * parte que falha continua como estava e volta com o motivo.
   */
  async applySettings(next: Saved): Promise<SettingsErrors> {
    const errors: SettingsErrors = {};
    const attempt = async (key: keyof Saved, run: () => unknown, reason: (e: unknown) => string) => {
      if (next[key] === settings[key]) return;
      try {
        await run();
      } catch (e) {
        console.warn("[ajustes]", key, e);
        errors[key] = reason(e);
      }
    };
    const unexpected = (e: unknown) => `Não consegui aplicar (${String(e)}).`;

    await attempt("micId", () => this.setMic(next.micId), micErrorText);
    await attempt("speakerId", () => this.setSpeaker(next.speakerId), () => "Essa saída de som não está mais conectada.");
    await attempt("camId", () => this.setCam(next.camId), () => "Não consegui abrir essa câmera. Ela está conectada e livre?");
    await attempt("camQuality", () => this.setCamQuality(next.camQuality), unexpected);
    await attempt("screenQuality", () => this.setScreenQuality(next.screenQuality), unexpected);
    await attempt("micVolume", () => this.setMicVolume(next.micVolume), unexpected);
    await attempt("noiseSuppression", () => this.setNoiseSuppression(next.noiseSuppression), unexpected);

    settings.cutQuiet = next.cutQuiet;
    settings.gateThreshold = next.gateThreshold;
    await this.mic?.setGate(settings.gate);

    if (next.voiceMode !== settings.voiceMode || next.pttKey !== settings.pttKey) {
      settings.voiceMode = next.voiceMode;
      settings.pttKey = next.pttKey;
      const problem = await this.armPtt();
      this.applyMic();
      if (problem) errors.pttKey = problem;
    }

    settings.videoOnClick = next.videoOnClick;
    this.mesh?.syncWants();

    settings.channelSounds = next.channelSounds;
    settings.joinOnClick = next.joinOnClick;
    settings.animatedBackground = next.animatedBackground;
    settings.jambos = next.jambos;
    if (!next.jambos) jambos.clear();
    settings.fancyLoader = next.fancyLoader;
    settings.save();
    return errors;
  }

  /** Troca de microfone. Fora da chamada, só confere se ele abre. */
  private async setMic(deviceId: string | null): Promise<void> {
    if (this.mic) {
      await this.mic.setDevice(deviceId, false);
      this.applyMic();
      this.micInUse = this.mic.label;
    } else {
      const stream = await getMicrophone(deviceId, false);
      this.micInUse = stream.getAudioTracks()[0]?.label ?? "";
      stopStream(stream);
    }
    settings.micId = deviceId;
  }

  /** Troca de câmera, inclusive com ela ligada. */
  private async setCam(deviceId: string | null): Promise<void> {
    const { mesh, localCam } = this;
    if (this.camOn && mesh) {
      const next = await getCamera(deviceId, this.camPreset());
      if (this.mesh === mesh && this.localCam === localCam) {
        stopStream(localCam);
        this.localCam = next;
        mesh.setVideo("cam", next);
      } else {
        stopStream(next); // Desligou a câmera ou saiu enquanto a nova abria.
      }
    }
    settings.camId = deviceId;
  }

  /** Troca a qualidade da câmera, inclusive com ela ligada. */
  async setCamQuality(quality: Quality): Promise<void> {
    settings.camQuality = quality;
    settings.save();
    await this.applyCamPreset();
  }

  /** Troca a qualidade da tela, inclusive no meio do compartilhamento. */
  async setScreenQuality(quality: Quality): Promise<void> {
    settings.screenQuality = quality;
    settings.save();
    const preset = SCREEN_PRESETS[quality];
    this.mesh?.setVideoBitrate("screen", preset.maxBitrate);
    await applyPreset(this.localScreen, preset, "screen");
  }

  /** Qualidade que a câmera está usando agora, já com o limite de 3 câmeras. */
  get camQualityInUse(): Quality {
    const heavy = settings.camQuality === "alta" || settings.camQuality === "fluida";
    return this.crowded && heavy ? "media" : settings.camQuality;
  }

  /** Volume do seu microfone, de 0 a 2. */
  private setMicVolume(volume: number): void {
    settings.micVolume = volume;
    this.mic?.setVolume(volume);
  }

  /** Você está mandando voz agora (sem mudo e, no apertar pra falar, segurando a tecla). */
  get transmitting(): boolean {
    return !this.muted && (settings.voiceMode === "aberto" || this.pttDown);
  }

  private async setNoiseSuppression(on: boolean): Promise<void> {
    await this.mic?.setSuppression(on);
    settings.noiseSuppression = on;
  }

  private async setSpeaker(deviceId: string | null): Promise<void> {
    await checkSpeaker(deviceId);
    settings.speakerId = deviceId;
  }

  /** Abre e fecha conexões conforme a lista de membros muda. */
  reconcile(members: MemberView[]): void {
    if (!this.mesh || !this.channel) return;
    // Canal apagado por alguém: sai dele.
    if (group.channels.length && !group.hasChannel(this.channel)) {
      void this.leave();
      return;
    }
    const inside = members.filter((m) => m.online && m.channel === this.channel);
    const others = inside.filter((m) => !m.isMe).map((m) => m.id);
    this.mesh.reconcile(others);

    const before = this.present;
    this.present = new Set(others);
    if (before) {
      // Um aviso de cada tipo, mesmo se várias pessoas mudarem juntas.
      if (others.some((id) => !before.has(id))) this.chime("entrou");
      if ([...before].some((id) => !others.includes(id))) this.chime("saiu");
    }

    // Quem desligou o vídeo sai da lista: se ligar de novo, precisa de outro clique.
    const live = new Set(
      inside.flatMap((m) => [m.cam ? `${m.id}:cam` : "", m.screen ? `${m.id}:screen` : ""]),
    );
    if (this.watched.some((k) => !live.has(k))) {
      this.watched = this.watched.filter((k) => live.has(k));
      this.mesh.syncWants();
    }

    const crowded = inside.filter((m) => m.cam).length > MAX_HD_CAMS;
    if (crowded !== this.crowded) {
      this.crowded = crowded;
      void this.applyCamPreset();
    }
  }

  /** Você está recebendo esse vídeo? Sempre, menos com "ver só ao clicar". */
  watching(id: string, kind: "cam" | "screen"): boolean {
    return !settings.videoOnClick || this.watched.includes(`${id}:${kind}`);
  }

  /** Começa ou para de receber a câmera ou a tela de alguém. */
  setWatching(id: string, kind: "cam" | "screen", on: boolean): void {
    const key = `${id}:${kind}`;
    const rest = this.watched.filter((k) => k !== key);
    this.watched = on ? [...rest, key] : rest;
    this.mesh?.syncWants();
  }

  /** Como está a sua conexão com cada pessoa do canal, pelo id. */
  async measureLinks(): Promise<Record<string, LinkSample>> {
    return (await this.mesh?.measure()) ?? {};
  }

  /** Recomeça a conexão só com uma pessoa. */
  retryLink(id: string): void {
    this.mesh?.retry(id);
  }

  handleSignal(from: string, payload: string): void {
    void this.mesh?.handleSignal(from, payload);
  }

  private setAttempts(id: string, attempts: number): void {
    const { [id]: _, ...rest } = this.peerAttempts;
    this.peerAttempts = attempts ? { ...rest, [id]: attempts } : rest;
  }

  private camPreset(): VideoPreset {
    return CAM_PRESETS[this.camQualityInUse];
  }

  private async applyCamPreset(): Promise<void> {
    const preset = this.camPreset();
    this.mesh?.setVideoBitrate("cam", preset.maxBitrate);
    await applyPreset(this.localCam, preset, "cam");
  }

  private setRemote(id: string, kind: MediaKind, stream: MediaStream | null): void {
    const key = kind === "audio" ? "remoteAudio" : kind === "cam" ? "remoteCam" : "remoteScreen";
    const { [id]: _, ...rest } = this[key];
    this[key] = stream ? { ...rest, [id]: stream } : rest;
    if (kind === "audio") {
      if (stream) this.meter.watch(id, stream);
      else this.meter.unwatch(id);
    }
    if (kind === "screen") this.setScreenSound(id, stream?.getAudioTracks()[0] ?? null);
  }

  private setScreenSound(id: string, track: MediaStreamTrack | null): void {
    const { [id]: now, ...rest } = this.remoteScreenSound;
    // O mesmo aviso chega uma vez pela imagem e outra pelo som.
    if (track && now?.getAudioTracks()[0] === track) return;
    this.remoteScreenSound = track ? { ...rest, [id]: new MediaStream([track]) } : rest;
  }

  private async publishMedia(): Promise<void> {
    await commands.mediaStateSet(!this.muted, this.camOn, this.screenOn).catch(() => {});
  }

  /** A sua tela está indo com som. */
  get screenHasSound(): boolean {
    return (this.localScreen?.getAudioTracks().length ?? 0) > 0;
  }

  private stopCam(): void {
    this.mesh?.setVideo("cam", null);
    stopStream(this.localCam);
    this.localCam = null;
    this.camOn = false;
  }

  private stopScreen(): void {
    this.mesh?.setVideo("screen", null);
    stopStream(this.localScreen);
    this.localScreen = null;
    this.screenOn = false;
  }

  private releasePtt: (() => Promise<void>) | null = null;

  /** Liga o microfone só quando deve: sem mudo e, no apertar pra falar, com a tecla apertada. */
  private applyMic(): void {
    this.mic?.setEnabled(this.transmitting);
  }

  /**
   * Registra a tecla do apertar pra falar enquanto estiver num canal com esse
   * modo ligado, e solta quando não. A tecla fica reservada pro app só nesse
   * tempo, pra não atrapalhar o resto do Windows. Devolve o motivo se falhar.
   */
  private async armPtt(): Promise<string | null> {
    await this.disarmPtt();
    if (!this.channel || settings.voiceMode !== "apertar") return null;
    try {
      this.releasePtt = await shortcut.hold(settings.pttKey, (down) => {
        this.pttDown = down;
        this.applyMic();
      });
      return null;
    } catch (e) {
      console.warn("[ptt] tecla", settings.pttKey, e);
      return settings.pttKey.startsWith("Mouse")
        ? `Não consegui escutar o ${shortcutLabel(settings.pttKey)} pra falar. Escolha uma tecla em Ajustes.`
        : `Não consegui usar a tecla ${shortcutLabel(settings.pttKey)} pra falar: outro app já usa. Escolha outra em Ajustes.`;
    }
  }

  private async disarmPtt(): Promise<void> {
    const release = this.releasePtt;
    this.releasePtt = null;
    this.pttDown = false;
    if (release) await release().catch((e) => console.warn("[ptt] soltar", e));
  }

  private teardown(): void {
    void this.disarmPtt();
    this.stopCam();
    this.stopScreen();
    this.mesh?.closeAll();
    this.mesh = null;
    this.meter.clear();
    this.mic?.close();
    this.mic = null;
    this.remoteAudio = {};
    this.remoteCam = {};
    this.remoteScreen = {};
    this.remoteScreenSound = {};
    this.present = null;
    this.speaking = {};
    this.peerState = {};
    this.peerAttempts = {};
    this.watched = [];
    jambos.clear();
  }
}

export const call = new CallStore();
