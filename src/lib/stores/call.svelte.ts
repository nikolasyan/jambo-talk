/**
 * A chamada: câmera, tela, malha WebRTC e quem está falando. O microfone
 * (`mic.svelte.ts`) e quem assiste a tela de quem (`audience.svelte.ts`) têm
 * arquivo próprio.
 *
 * As telas só leem este estado e chamam as ações (`join`, `leave`,
 * `toggleMute`, `toggleDeafen`, `toggleCam`, `toggleScreen`...). Quem
 * conversa com o WebRTC e com o Rust é este arquivo.
 */
import { alerts } from "../alerts.svelte";
import { commands, shortcut, type MemberView, type TouchSound } from "../api";
import { logCall } from "../callLog";
import { shortcutLabel } from "../keys";
import { micErrorText } from "../rtc/checks";
import {
  applyPreset,
  CAM_PRESETS,
  changedMind,
  getCamera,
  getMicrophone,
  getScreen,
  SCREEN_PRESETS,
  stopStream,
  within,
  type Quality,
  type Silence,
  type VideoPreset,
} from "../rtc/media";
import type { LinkSample } from "../rtc/linkStatus";
import type { LinkMeter, LinkNumbers } from "../rtc/metrics";
import { Mesh, type MediaKind, type Wants } from "../rtc/mesh";
import { checkSpeaker, playChannelSound, playTouch } from "../rtc/speaker";
import { SpeakingMeter } from "../rtc/speaking";
import { whoIsHere, type Here } from "../rtc/whoIsHere";
import { Audience } from "./audience.svelte";
import { group } from "./group.svelte";
import { jambos } from "./jambos.svelte";
import { CallMic } from "./mic.svelte";
import { profile } from "./profile.svelte";
import { settings, type Saved } from "./settings.svelte";

/** Acima disso, a câmera em qualidade alta cai pra média. */
const MAX_HD_CAMS = 3;

/** Quanto esperar um microfone abrir, só pra conferir se ele funciona. */
const MIC_CHECK_MS = 8_000;

/** Com alguém segurado só pela voz, confere a cada tanto se ela caiu. */
const HELD_CHECK_MS = 1_000;

/** Lembrar de ligar o som na tela é uma dica: some sozinha. */
const HINT_MS = 12_000;

const SPEAKER_GONE = "A saída de som escolhida não está conectada: o som está indo pela padrão do Windows.";

/** Por que a sua tela vai sem som, e o que fazer. */
const SILENCE_TEXT: Record<Silence, string> = {
  "nao-marcado":
    "Sua tela está indo sem som. Pra mandar o som, compartilhe de novo e ligue a opção de áudio na janela em que você escolhe a tela.",
  protegido:
    "Sua tela está indo sem som: este PC não separou o som dela da voz da galera, e daria eco. Compartilhe só a janela do jogo ou programa, que o som dela vai.",
  "sem-suporte":
    "Sua tela está indo sem som: o WebView2 deste PC não sabe mandar o som da tela inteira. Compartilhe só a janela do jogo ou programa, ou atualize o Windows.",
  "windows-10":
    "Sua tela está indo sem som: este PC, com Windows 10, não separou o som do jogo da voz da galera, e daria eco. No Windows 11 funciona.",
  "janela-do-app":
    "Essa janela está indo sem som: o som dela levaria a voz da galera junto. Escolha a janela do jogo ou programa.",
  caiu: "O som da sua tela parou. Pare de compartilhar e comece de novo pra ele voltar.",
};

/** O que não deu pra aplicar em Ajustes, com o motivo. */
export type SettingsErrors = Partial<Record<keyof Saved, string>>;

class CallStore {
  /** Id do canal em que você está, ou `null`. */
  channel = $state<string | null>(null);
  deafened = $state(false);
  camOn = $state(false);
  screenOn = $state(false);
  joining = $state(false);
  /** A tecla do apertar pra falar está apertada agora. */
  pttDown = $state(false);
  error = $state<string | null>(null);

  /** Voz, câmera e tela de cada pessoa conectada, pelo id. */
  remoteAudio = $state.raw<Record<string, MediaStream>>({});
  remoteCam = $state.raw<Record<string, MediaStream>>({});
  remoteScreen = $state.raw<Record<string, MediaStream>>({});
  /** Som da tela de quem compartilha com som, pelo id. */
  remoteScreenSound = $state.raw<Record<string, MediaStream>>({});
  /** Sua câmera e sua tela, pra mostrar no seu quadro. */
  localCam = $state.raw<MediaStream | null>(null);
  localScreen = $state.raw<MediaStream | null>(null);
  /** A sua tela está indo com som. */
  screenHasSound = $state(false);
  /** Quem faz som agora, pelo id. */
  private loud = $state.raw<Record<string, boolean>>({});
  /** Quem está com a tecla do apertar pra falar apertada, pelo id. */
  private holding = $state.raw<Record<string, boolean>>({});
  /** Quem está com a borda acesa: faz som ou, no apertar pra falar, segura a tecla. */
  speaking = $derived.by((): Record<string, boolean> => {
    const on = { ...this.loud };
    for (const [id, held] of Object.entries(this.holding)) if (held) on[id] = true;
    return on;
  });
  /** Por que a sua tela está sem som, até a pessoa fechar o aviso. */
  screenNote = $state<string | null>(null);
  private screenNoteTimer: number | undefined;

  /** Quem está no canal, você inclusive, como na última conferida. */
  private inside: MemberView[] = [];
  private stopLog: (() => void) | null = null;
  /** Estado da conexão com cada pessoa, pelo id. */
  peerState = $state.raw<Record<string, RTCPeerConnectionState>>({});
  /** Tentativas de conectar com cada pessoa, enquanto não conecta. */
  peerAttempts = $state.raw<Record<string, number>>({});

  /** Vídeos que você clicou pra ver (`id:cam`, `id:screen`), com "ver só ao clicar" ligado. */
  private watched = $state.raw<readonly string[]>([]);

  /** Quem estava no canal com você na última vez, pra avisar quem entrou e saiu. */
  private here: Here | null = null;
  /** Como cada pessoa do canal estava na última presença dela. */
  private lastSeen = new Map<string, MemberView>();
  private heldTimer: number | undefined;
  /** Que vídeos ainda chegam de quem está segurado. */
  private heldVideo = new Map<string, Wants>();

  /** Muda a cada entrada e saída: uma entrada que perdeu a vez para onde está. */
  private turn = 0;
  /** Entrar, sair e o estado da mídia vão pro Rust um de cada vez, na ordem. */
  private orders: Promise<unknown> = Promise.resolve();
  /** O que está pendente com cada coisa, mostrado em `error`. */
  private notes: Partial<Record<"mic" | "ptt" | "speaker" | "cam", string | null>> = {};

  private readonly mic = new CallMic({
    changed: () => {
      this.applyMic();
      void this.publishMedia();
    },
    note: (text) => this.note("mic", text),
  });
  private readonly audience = new Audience({
    receiving: () =>
      this.mesh &&
      this.inside.filter((m) => !m.isMe && m.screen && this.watching(m.id, "screen")).map((m) => m.id),
    tell: (viewing) => this.mesh?.setPulse({ viewing }),
    mine: () => this.viewersOf(profile.id),
    here: (id) => this.here?.ids.has(id) ?? false,
    touch: (which) => this.touch(which),
  });
  private mesh: Mesh | null = null;
  /** Câmera ou seletor de tela abrindo agora: outro clique espera. */
  private opening = new Set<"cam" | "screen">();
  /** Mais de 3 câmeras no canal: a alta e a fluida viram média. */
  crowded = $state(false);
  private meter = new SpeakingMeter((id, on) => {
    this.loud = { ...this.loud, [id]: on };
  });

  constructor() {
    group.onAnnounced = (members) => this.reconcile(members);
    settings.onDevices = () => {
      void this.mic.follow({ defaultMoved: false });
      this.checkSpeakerNote();
    };
  }

  /** Ninguém te ouve: por escolha sua, por falta de microfone ou porque o áudio
   * está desligado. */
  get muted(): boolean {
    return this.deafened || this.mic.muted;
  }
  /** Nome do microfone que abriu por último, pra confirmar a troca. */
  get micInUse(): string {
    return this.mic.label;
  }
  /** Tem um microfone aberto na chamada. Até lá, quem está no canal te vê mudo. */
  get micOn(): boolean {
    return this.mic.on;
  }
  /** O microfone está sendo aberto: logo depois de entrar, ou pelo botão. */
  get micOpening(): boolean {
    return this.mic.opening;
  }
  /** Você está no canal sem microfone nenhum, só ouvindo. */
  get micMissing(): boolean {
    return this.mic.missing;
  }

  async join(channel: string): Promise<void> {
    if (this.channel === channel || this.joining) return;
    // Confere antes de sair do canal de agora.
    if (group.channels.length && !group.hasChannel(channel)) {
      this.error = "Esse canal não existe mais.";
      return;
    }
    this.notes = {};
    this.error = null;
    const turn = ++this.turn;
    const gaveUp = () => turn !== this.turn;
    this.joining = true;
    try {
      // Trocando de canal, o microfone continua aberto.
      if (this.channel) await this.disconnect();
      if (gaveUp()) return;
      const voice = this.mic.start();
      this.meter.watch(profile.id, voice);
      this.mesh = new Mesh(profile.id, group.iceServers, voice, {
        send: (to, payload) => {
          commands.signalSend(to, payload).catch((e) => {
            console.warn("[rtc] envio", e);
            alerts.show("signal");
          });
        },
        onMedia: (id, kind, stream) => this.setRemote(id, kind, stream),
        onClosed: (id) => {
          for (const kind of ["audio", "cam", "screen"] as const) this.setRemote(id, kind, null);
          const { [id]: _, ...rest } = this.peerState;
          this.peerState = rest;
          this.setHolding(id, false);
          this.audience.forget(id);
        },
        onState: (id, state) => {
          this.peerState = { ...this.peerState, [id]: state };
          if (state === "connected") this.setAttempts(id, 0);
        },
        onStuck: () => alerts.show("media_out"),
        onRetry: (id, attempt) => this.setAttempts(id, attempt),
        onPulse: (id, { talking, viewing }) => {
          this.setHolding(id, talking);
          this.audience.heard(id, viewing);
        },
        onJambo: (from, hit) => jambos.receive(from, hit),
        wants: (id) => ({ cam: this.watching(id, "cam"), screen: this.watching(id, "screen") }),
      });
      jambos.onHit = (hit) => this.mesh?.tossJambo(hit);
      await this.inOrder(async () => {
        if (!gaveUp()) await commands.channelJoin(channel);
      });
      if (gaveUp()) return;
      this.channel = channel;
      this.joining = false;
      this.reconcile(group.announced);
      // Com o microfone aberto, a lista de aparelhos já vem com os nomes.
      void this.mic.bring(this.chime("entrou")).then(() => settings.refresh());
      const mesh = this.mesh;
      this.stopLog = logCall(
        () => ({ mic: !this.muted && this.mic.on, cam: this.camOn, screen: this.screenOn, voice: settings.voiceMode }),
        () => mesh.numbers(),
      );
      const ptt = await this.syncPtt();
      if (!gaveUp()) this.note("ptt", ptt);
    } catch (e) {
      if (gaveUp()) return;
      console.warn("[call] entrar", e);
      this.error = `Não consegui entrar no canal: ${String(e).replace(/\.$/, "")}. Tente de novo. Se continuar, exporte o diagnóstico em Ajustes › Sobre.`;
      this.mic.release(null);
      await this.disconnect();
    } finally {
      if (!gaveUp()) this.joining = false;
    }
  }

  /** Sai do canal, ou desiste de uma entrada que ainda não terminou. */
  async leave(): Promise<void> {
    if (!this.channel && !this.joining) return;
    this.turn += 1;
    this.joining = false;
    this.mic.release(this.channel ? this.chime("saiu") : null);
    await this.disconnect();
  }

  /** Um comando do Rust por vez: um "sair" não pode passar na frente do "entrar". */
  private inOrder(run: () => Promise<void>): Promise<void> {
    const done = this.orders.then(run);
    this.orders = done.catch(() => {});
    return done;
  }

  /** Guarda um aviso, ou tira (`null`), e mostra os que restarem. */
  private note(about: keyof CallStore["notes"], text: string | null): void {
    if ((this.notes[about] ?? null) === text) return;
    this.notes = { ...this.notes, [about]: text };
    this.error = [this.notes.mic, this.notes.ptt, this.notes.speaker, this.notes.cam].filter(Boolean).join(" ") || null;
  }

  /** Aviso de entrada ou saída, se estiver ligado e com o áudio ligado. Devolve
   * quando ele acaba, ou `null` se não vai tocar. */
  private chime(which: "entrou" | "saiu"): Promise<void> | null {
    return settings.channelSounds && !this.deafened ? playChannelSound(settings.speakerId, which) : null;
  }

  /** Som curto de resposta a um clique, se estiver ligado e com o áudio ligado. */
  touch(which: TouchSound): void {
    if (settings.touchSounds && !this.deafened) void playTouch(settings.speakerId, which);
  }

  /** O microfone padrão do Windows mudou. */
  defaultMicMoved(): void {
    void this.mic.follow({ defaultMoved: true });
  }

  private checkSpeakerNote(): void {
    this.note("speaker", this.channel && settings.speakerMissing ? SPEAKER_GONE : null);
  }

  private async disconnect(): Promise<void> {
    this.teardown();
    this.channel = null;
    void this.syncPtt();
    await this.inOrder(() => commands.channelLeave()).then(
      () => alerts.solved("leave"),
      (e) => {
        console.warn("[call] sair", e);
        alerts.show("leave");
      },
    );
  }

  /** Com o áudio desligado, liga ele. Sem microfone, tenta abrir de novo. */
  async toggleMute(): Promise<void> {
    if (this.deafened) return this.toggleDeafen();
    if (!this.mic.missing) this.touch(this.mic.muted ? "ligou" : "desligou");
    await this.mic.click();
  }

  /** Desligar o áudio também desliga o microfone, como no Discord. */
  async toggleDeafen(): Promise<void> {
    // Desligando, o som vem antes: depois nada mais toca.
    if (!this.deafened) this.touch("desligou");
    this.deafened = !this.deafened;
    this.touch("ligou");
    this.applyMic();
    await this.publishMedia();
  }

  async toggleCam(): Promise<void> {
    const mesh = this.mesh;
    if (!mesh) return;
    if (this.camOn) {
      this.stopCam();
      this.touch("desligou");
    } else {
      this.note("cam", null);
      alerts.solved("camera_gone");
      const stream = await this.capture("cam", mesh, () => getCamera(settings.camId, this.camPreset()), () => {
        this.note("cam", "Não consegui abrir a câmera. Ela está conectada e liberada pro app?");
      });
      if (!stream) return;
      this.useCam(stream);
      this.camOn = true;
      mesh.setVideoBitrate("cam", this.camPreset().maxBitrate);
      mesh.setVideo("cam", stream);
      this.touch("ligou");
    }
    await this.publishMedia();
  }

  async toggleScreen(): Promise<void> {
    const mesh = this.mesh;
    if (!mesh) return;
    if (this.screenOn) {
      this.stopScreen();
      this.touch("desligou");
    } else {
      let silence: Silence | null = null;
      alerts.solved("screen");
      const stream = await this.capture("screen", mesh, async () => {
        const capture = await getScreen(SCREEN_PRESETS[settings.screenQuality]);
        silence = capture.silence;
        return capture.stream;
      }, (e) => {
        if (!changedMind(e)) alerts.show("screen");
      });
      if (!stream) return;
      this.localScreen = stream;
      // Quando a pessoa clica em "Parar de compartilhar" do Windows.
      stream.getVideoTracks()[0]?.addEventListener("ended", () => {
        if (this.localScreen === stream) {
          this.stopScreen();
          void this.publishMedia();
        }
      });
      const sound = stream.getAudioTracks()[0];
      sound?.addEventListener("ended", () => {
        // Fechar a tela também encerra o som, e aí não há o que avisar.
        if (this.localScreen !== stream || stream.getVideoTracks()[0]?.readyState !== "live") return;
        stream.removeTrack(sound);
        this.screenHasSound = false;
        mesh.setVideo("screen", stream);
        this.explainSilence("caiu");
      });
      this.screenHasSound = sound !== undefined;
      this.screenOn = true;
      mesh.setVideoBitrate("screen", SCREEN_PRESETS[settings.screenQuality].maxBitrate);
      mesh.setVideo("screen", stream);
      this.touch("ligou");
      this.explainSilence(silence);
      this.audience.share(true);
    }
    await this.publishMedia();
  }

  private explainSilence(silence: Silence | null): void {
    window.clearTimeout(this.screenNoteTimer);
    this.screenNote = silence && SILENCE_TEXT[silence];
    if (silence === "nao-marcado") {
      this.screenNoteTimer = window.setTimeout(() => (this.screenNote = null), HINT_MS);
    }
  }

  /** Fecha o aviso de tela sem som. */
  dismissScreenNote(): void {
    this.explainSilence(null);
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
    onFail: (e: unknown) => void,
  ): Promise<MediaStream | null> {
    if (this.opening.has(kind)) return null;
    this.opening.add(kind);
    try {
      const stream = await open();
      if (this.mesh === mesh) return stream;
      stopStream(stream);
    } catch (e) {
      console.warn("[call] captura", kind, e);
      if (this.mesh === mesh) onFail(e);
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

    settings.micVolume = next.micVolume;
    settings.noiseSuppression = next.noiseSuppression;
    settings.cutQuiet = next.cutQuiet;
    settings.gateThreshold = next.gateThreshold;
    await this.mic.tune();

    if (next.voiceMode !== settings.voiceMode || next.pttKey !== settings.pttKey) {
      settings.voiceMode = next.voiceMode;
      settings.pttKey = next.pttKey;
      const problem = await this.syncPtt();
      this.applyMic();
      this.note("ptt", null); // O motivo, se houver, aparece em Ajustes.
      if (problem) errors.pttKey = problem;
    }

    settings.videoOnClick = next.videoOnClick;
    this.mesh?.syncWants();
    this.audience.sync();

    settings.channelSounds = next.channelSounds;
    settings.touchSounds = next.touchSounds;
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
    if (this.mic.inCall) {
      await this.mic.pick(deviceId);
    } else {
      const opening = getMicrophone(deviceId, false);
      const stream = await within(opening, MIC_CHECK_MS).catch((e) => {
        opening.then(stopStream, () => {});
        throw e;
      });
      this.mic.label = stream.getAudioTracks()[0]?.label ?? "";
      stopStream(stream);
    }
    settings.micId = deviceId;
  }

  /** Fica com esta câmera, e avisa se ela sumir. Desligar aqui não dispara o `ended`. */
  private useCam(stream: MediaStream): void {
    this.localCam = stream;
    stream.getVideoTracks()[0]?.addEventListener("ended", () => {
      if (this.localCam !== stream) return;
      this.stopCam();
      alerts.show("camera_gone");
      void this.publishMedia();
    });
  }

  /** Troca de câmera, inclusive com ela ligada. */
  private async setCam(deviceId: string | null): Promise<void> {
    const { mesh, localCam } = this;
    if (this.camOn && mesh) {
      const next = await getCamera(deviceId, this.camPreset());
      if (this.mesh === mesh && this.localCam === localCam) {
        stopStream(localCam);
        this.useCam(next);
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

  /** Você está mandando voz agora (sem mudo e, no apertar pra falar, segurando a tecla). */
  get transmitting(): boolean {
    return this.mic.on && !this.muted && (settings.voiceMode === "aberto" || this.pttDown);
  }

  private async setSpeaker(deviceId: string | null): Promise<void> {
    await checkSpeaker(deviceId);
    settings.speakerId = deviceId;
    this.checkSpeakerNote();
  }

  /**
   * Abre e fecha conexões conforme a lista do Rust muda. Quem sumiu da presença
   * com a voz de pé continua no canal (`rtc/whoIsHere.ts`).
   */
  reconcile(members: MemberView[]): void {
    if (!this.mesh || !this.channel) return;
    const { mesh, channel } = this;
    // Canal apagado por alguém: sai dele.
    if (group.channels.length && !group.hasChannel(channel)) {
      void this.leave();
      return;
    }
    const before = this.here;
    const here = whoIsHere(members, channel, before, (id) => mesh.voiceUp(id));
    this.here = here;
    mesh.reconcile([...here.ids]);

    for (const m of members) if (here.ids.has(m.id) && !here.held.has(m.id)) this.lastSeen.set(m.id, m);
    for (const id of this.lastSeen.keys()) if (!here.ids.has(id)) this.lastSeen.delete(id);
    this.showHeld();

    if (before) {
      // Um aviso de cada tipo, mesmo se várias pessoas mudarem juntas.
      if ([...here.ids].some((id) => !before.ids.has(id))) this.chime("entrou");
      if ([...before.ids].some((id) => !here.ids.has(id))) this.chime("saiu");
    }

    const inside = (this.inside = [
      ...members.filter((m) => m.isMe && m.online && m.channel === channel),
      ...this.lastSeen.values(),
    ]);
    // Quem desligou o vídeo sai da lista: se ligar de novo, precisa de outro clique.
    const live = new Set(
      inside.flatMap((m) => [m.cam ? `${m.id}:cam` : "", m.screen ? `${m.id}:screen` : ""]),
    );
    if (this.watched.some((k) => !live.has(k))) {
      this.watched = this.watched.filter((k) => live.has(k));
      this.mesh.syncWants();
    }

    this.audience.sync();
    this.audience.count();

    const crowded = inside.filter((m) => m.cam).length > MAX_HD_CAMS;
    if (crowded !== this.crowded) {
      this.crowded = crowded;
      void this.applyCamPreset();
    }
  }

  /**
   * Conta pras telas quem está segurado. A presença dele parou no tempo, então a
   * câmera e a tela valem pelo que ainda chega.
   */
  private showHeld(): void {
    window.clearTimeout(this.heldTimer);
    const ids = [...(this.here?.held ?? [])];
    for (const id of this.heldVideo.keys()) if (!ids.includes(id)) this.heldVideo.delete(id);
    const next: typeof group.held = {};
    for (const id of ids) {
      const seen = this.lastSeen.get(id);
      if (!seen) continue;
      const video = this.heldVideo.get(id);
      next[id] = {
        ...seen,
        // Não dá pra saber. Ligado é o que as telas mostram sem nenhum sinal.
        mic: true,
        cam: video && this.watching(id, "cam") ? video.cam : seen.cam,
        screen: video && this.watching(id, "screen") ? video.screen : seen.screen,
      };
    }
    const sum = (all: typeof group.held) => JSON.stringify(Object.values(all).map((m) => [m.id, m.cam, m.screen]));
    if (sum(next) !== sum(group.held)) {
      console.info(`[call] sem presença, seguindo pela voz: ${ids.map((id) => id.slice(-4)).join(", ") || "ninguém"}`);
      group.held = next;
    }
    if (ids.length) this.heldTimer = window.setTimeout(() => void this.checkHeld(), HELD_CHECK_MS);
  }

  private async checkHeld(): Promise<void> {
    const { mesh, here } = this;
    if (!mesh || !here) return;
    for (const id of here.held) {
      const video = await mesh.videoArriving(id);
      if (this.mesh !== mesh) return;
      this.heldVideo.set(id, video);
    }
    this.reconcile(group.announced);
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
    this.audience.sync();
    this.touch(on ? "assistir" : "desligou");
  }

  /**
   * Quem está vendo a tela de alguém agora, com você no meio. Assistir é receber a
   * imagem com o Jambo à vista: com "ver só ao clicar" desligado, ela chega pra
   * todo mundo do canal, mas quem está com o app na bandeja não está vendo. Quem usa
   * a 0.1.2 ou mais antiga não conta que vê, então fica de fora.
   */
  viewersOf(id: string): MemberView[] {
    const { channel } = this;
    return channel ? this.audience.of(id, group.inChannel(channel)) : [];
  }

  /** A janela do Jambo apareceu ou sumiu (bandeja, minimizada). */
  setWindowShown(shown: boolean): void {
    this.audience.setWindowShown(shown);
  }

  private setHolding(id: string, on: boolean): void {
    if (!!this.holding[id] === on) return;
    const { [id]: _, ...rest } = this.holding;
    this.holding = on ? { ...rest, [id]: true } : rest;
  }

  /** Como está a sua conexão com cada pessoa do canal, pelo id. */
  async measureLinks(): Promise<Record<string, LinkSample>> {
    return (await this.mesh?.measure()) ?? {};
  }

  /** Os números de cada conexão, pros detalhes de Conexões. */
  async linkNumbers(meters: Map<string, LinkMeter>): Promise<Record<string, LinkNumbers>> {
    return (await this.mesh?.numbers(meters)) ?? {};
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
    const shown = stream && kind === "screen" ? this.pictureOf(stream, this.remoteScreen[id]) : stream;
    this[key] = shown ? { ...rest, [id]: shown } : rest;
    if (kind === "audio") {
      if (stream) this.meter.watch(id, stream);
      else this.meter.unwatch(id);
    }
    if (kind === "screen") this.setScreenSound(id, stream?.getAudioTracks()[0] ?? null);
  }

  /**
   * Só a imagem da tela. O som toca à parte, na saída escolhida: se ele também
   * estivesse no vídeo, mudo mas na saída padrão, o cancelamento de eco poderia
   * escutar o aparelho errado (`rtc/playback.ts`).
   */
  private pictureOf(stream: MediaStream, now: MediaStream | undefined): MediaStream | null {
    const track = stream.getVideoTracks()[0];
    if (!track) return null; // Chegou só o som, por enquanto.
    return now?.getVideoTracks()[0] === track ? now : new MediaStream([track]);
  }

  private setScreenSound(id: string, track: MediaStreamTrack | null): void {
    const { [id]: now, ...rest } = this.remoteScreenSound;
    // O mesmo aviso chega uma vez pela imagem e outra pelo som.
    if (track && now?.getAudioTracks()[0] === track) return;
    this.remoteScreenSound = track ? { ...rest, [id]: new MediaStream([track]) } : rest;
  }

  private async publishMedia(): Promise<void> {
    await this.inOrder(() => {
      const mic = !this.muted && (this.mic.on || !this.mic.inCall);
      return commands.mediaStateSet(mic, this.camOn, this.screenOn);
    }).then(
      () => alerts.solved("state_unsent"),
      (e) => {
        console.warn("[call] avisar o canal", e);
        alerts.show("state_unsent");
      },
    );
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
    this.screenHasSound = false;
    this.audience.share(false);
    this.explainSilence(null);
  }

  private releasePtt: (() => Promise<void>) | null = null;
  private pttWork: Promise<unknown> = Promise.resolve();

  /** Liga o microfone só quando deve: sem mudo e, no apertar pra falar, com a tecla apertada. */
  private applyMic(): void {
    this.mic.transmit(this.transmitting);
    const holding = settings.voiceMode === "apertar" && this.transmitting;
    this.setHolding(profile.id, holding);
    this.mesh?.setPulse({ talking: holding });
  }

  /**
   * Registra a tecla do apertar pra falar enquanto estiver num canal com esse
   * modo ligado, e solta quando não. A tecla fica reservada pro app só nesse
   * tempo, pra não atrapalhar o resto do Windows. Devolve o motivo se falhar.
   *
   * Uma de cada vez, e cada uma olha o estado de agora: quem saiu do canal com a
   * tecla ainda sendo registrada solta ela logo em seguida.
   */
  private syncPtt(): Promise<string | null> {
    const done = this.pttWork.then(() => this.setPtt());
    this.pttWork = done;
    return done;
  }

  private async setPtt(): Promise<string | null> {
    const release = this.releasePtt;
    this.releasePtt = null;
    this.pttDown = false;
    this.applyMic();
    if (release) {
      await release().catch((e) => {
        console.warn("[ptt] soltar", e);
        alerts.show("ptt_stuck");
      });
    }
    if (!this.channel || settings.voiceMode !== "apertar") return null;
    try {
      this.releasePtt = await shortcut.hold(settings.pttKey, (down) => {
        this.pttDown = down && this.channel !== null;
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

  private teardown(): void {
    this.stopLog?.();
    this.stopLog = null;
    this.stopCam();
    this.stopScreen();
    this.mesh?.closeAll();
    this.mesh = null;
    this.meter.clear();
    this.remoteAudio = {};
    this.remoteCam = {};
    this.remoteScreen = {};
    this.remoteScreenSound = {};
    this.here = null;
    this.lastSeen.clear();
    this.inside = [];
    this.showHeld();
    this.loud = {};
    this.holding = {};
    this.audience.clear();
    this.note("speaker", null);
    this.peerState = {};
    this.peerAttempts = {};
    this.watched = [];
    jambos.clear();
  }
}

export const call = new CallStore();
