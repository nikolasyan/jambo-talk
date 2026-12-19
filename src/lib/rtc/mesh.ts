/**
 * Malha de conexões WebRTC: uma por pessoa no mesmo canal.
 *
 * Usa a "negociação perfeita" do WebRTC: os dois lados podem mandar oferta ao
 * mesmo tempo, e o lado "educado" cede quando isso acontece. Quem é educado
 * sai da comparação dos ids, então os dois lados sempre concordam.
 *
 * Cada PC manda até três coisas: a voz (sempre), a câmera e a tela. Câmera e
 * tela entram e saem com `addTrack`/`removeTrack`, e a negociação perfeita
 * refaz a oferta sozinha. Como os dois chegam como vídeo, antes de mandar a
 * gente avisa o outro lado qual stream é o quê (`media`).
 *
 * As mensagens passam por uma rede que pode perder alguma, e uma oferta
 * perdida deixaria a dupla parada em "conectando" pra sempre. Por isso um vigia
 * confere cada conexão: se não conectou a tempo, manda a oferta de novo, depois
 * refaz o caminho (ICE) e, na terceira, os dois lados recomeçam do zero. Quem
 * manda recomeçar é sempre o lado "não educado", pra não recomeçarem os dois
 * ao mesmo tempo; o outro só pede (`reset`).
 *
 * Quem assiste pode dizer que não quer a câmera ou a tela de alguém
 * (`want`). Aí quem envia para de codificar e mandar o vídeo só pra essa
 * pessoa, sem renegociar: a trilha continua combinada, só fica vazia.
 *
 * As mensagens (ofertas, respostas, candidatos e o aviso `media`) não saem
 * daqui direto: elas vão pelo Rust, que as entrega pelo gossip do iroh.
 */

import type { LinkSample } from "./linkStatus";

export type MediaKind = "audio" | "cam" | "screen";

/** Bitrate da voz no Opus. O padrão do navegador fica perto de 32 kbps. */
const VOICE_BITRATE = 64_000;

/**
 * Quanto o lado educado espera antes de trocar a própria oferta pela do outro.
 * No Chromium, desfazer a oferta logo depois de criada trava a procura de
 * caminhos de rede (ICE) de vez, e a dupla nunca conecta.
 */
const YIELD_MS = 100;

/** Quantas vezes repetir o `want` depois de mudar, porque ele pode se perder. */
const WANT_REPEATS = 3;

/** Quais vídeos de uma pessoa alguém quer receber. */
export type Wants = { cam: boolean; screen: boolean };

/** De quanto em quanto tempo o vigia confere as conexões. */
const WATCH_MS = 3000;

/** Tempo sem conectar até o vigia agir (e entre uma ação e outra). */
const STUCK_MS = 10_000;

type SignalMessage = {
  description?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
  /** Qual stream é o quê, pelo id do stream. */
  media?: Record<string, MediaKind>;
  /** Recomeçar a conexão do zero: "pedir" (o outro decide) ou "fazer". */
  reset?: "pedir" | "fazer";
  /** Quais vídeos seus eu quero receber. Sem aviso, vale tudo. */
  want?: Partial<Wants>;
};

export type MeshHooks = {
  /** Manda uma mensagem pro outro lado, pelo Rust. */
  send: (to: string, payload: string) => void;
  /** Chegou (ou saiu, com `null`) a voz, a câmera ou a tela de alguém. */
  onMedia: (id: string, kind: MediaKind, stream: MediaStream | null) => void;
  /** A conexão com alguém fechou. */
  onClosed: (id: string) => void;
  /** A conexão com alguém mudou de estado (conectando, conectado, falhou). */
  onState: (id: string, state: RTCPeerConnectionState) => void;
  /** Não conectou a tempo e o vigia está tentando de novo (1, 2, 3…). */
  onRetry?: (id: string, attempt: number) => void;
  /** Quais vídeos dessa pessoa eu quero receber agora. */
  wants?: (id: string) => Wants;
};

type Peer = {
  pc: RTCPeerConnection;
  polite: boolean;
  makingOffer: boolean;
  /** A oferta sendo montada agora. */
  offering: Promise<void>;
  ignoreOffer: boolean;
  pendingCandidates: RTCIceCandidateInit[];
  senders: Partial<Record<MediaKind, RTCRtpSender>>;
  /** O que o outro lado disse que cada stream é. */
  kinds: Record<string, MediaKind>;
  /** Streams que já chegaram, pelo id. */
  streams: Map<string, MediaStream>;
  /** Última vez que estava conectada ou que o vigia agiu. */
  since: number;
  /** Quantas vezes o vigia já tentou desde a última conexão. */
  attempts: number;
  /** Desde quando está conectada, ou tentando. Sobrevive ao recomeço. */
  changedAt: number;
  connected: boolean;
  /** Última medida do som que chega, pra calcular a perda. */
  heard: { received: number; lost: number; at: number } | null;
  /** O que essa pessoa quer receber de mim. */
  theirs: Wants;
  /** O que eu já pedi dela, e quantas vezes ainda repetir. */
  asked: Wants;
  askAgain: number;
  /** Mensagens dessa pessoa, tratadas uma de cada vez, na ordem. */
  queue: Promise<void>;
  /** Desde quando uma negociação espera resposta, com a conexão de pé. */
  unsettledAt: number | null;
};

type Local = { track: MediaStreamTrack; stream: MediaStream };

export class Mesh {
  private peers = new Map<string, Peer>();
  private local: Partial<Record<MediaKind, Local>> = {};
  /** Teto de banda de cada envio, por pessoa. A voz é fixa. */
  private bitrate: Record<MediaKind, number | null> = {
    audio: VOICE_BITRATE,
    cam: null,
    screen: null,
  };
  private readonly watcher = window.setInterval(() => this.watch(), WATCH_MS);

  constructor(
    private readonly myId: string,
    private readonly iceServers: RTCIceServer[],
    audio: MediaStream,
    private readonly hooks: MeshHooks,
  ) {
    const track = audio.getAudioTracks()[0];
    if (track) this.local.audio = { track, stream: audio };
  }

  /** Abre conexão com quem entrou no canal e fecha com quem saiu. */
  reconcile(ids: string[]): void {
    const wanted = new Set(ids);
    for (const id of wanted) {
      if (!this.peers.has(id)) this.open(id);
    }
    for (const id of [...this.peers.keys()]) {
      if (!wanted.has(id)) this.close(id);
    }
  }

  /** Liga, troca ou desliga (`null`) a câmera ou a tela pra todo mundo. */
  setVideo(kind: "cam" | "screen", stream: MediaStream | null): void {
    const track = stream?.getVideoTracks()[0] ?? null;
    if (track && stream) this.local[kind] = { track, stream };
    else delete this.local[kind];
    for (const [id, peer] of this.peers) {
      this.announceMedia(id);
      this.applyLocal(peer, kind);
    }
  }

  /** Muda o teto de banda da câmera ou da tela pra todo mundo. */
  setVideoBitrate(kind: "cam" | "screen", bps: number): void {
    this.bitrate[kind] = bps;
    for (const peer of this.peers.values()) void this.tune(peer, kind);
  }

  /** Conta pra cada pessoa o que mudou no que eu quero receber dela. */
  syncWants(): void {
    if (!this.hooks.wants) return;
    for (const [id, peer] of this.peers) {
      const want = this.hooks.wants(id);
      if (want.cam === peer.asked.cam && want.screen === peer.asked.screen) continue;
      peer.asked = want;
      peer.askAgain = WANT_REPEATS;
      this.send(id, { want });
    }
  }

  /** Trata uma mensagem que chegou de outro membro. */
  async handleSignal(from: string, raw: string): Promise<void> {
    let message: SignalMessage;
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (message.reset) {
      // Só o lado não educado decide. O educado obedece.
      const polite = this.myId > from;
      if (message.reset === "pedir" && !polite) this.reset(from);
      if (message.reset === "fazer" && polite) this.reopen(from);
      return;
    }
    // Uma de cada vez: aplicar uma resposta leva um instante, e uma oferta que
    // chegasse no meio pareceria colisão e seria ignorada. O vídeo dessa
    // pessoa nunca apareceria.
    const peer = this.peers.get(from) ?? this.open(from);
    peer.queue = peer.queue.then(() => this.process(from, peer, message));
    await peer.queue;
  }

  private async process(from: string, peer: Peer, message: SignalMessage): Promise<void> {
    const { pc } = peer;
    if (this.peers.get(from) !== peer) return; // Recomeçou no meio do caminho.
    try {
      if (message.want) {
        peer.theirs = { cam: message.want.cam !== false, screen: message.want.screen !== false };
        this.applyLocal(peer, "cam");
        this.applyLocal(peer, "screen");
      }
      if (message.media) {
        peer.kinds = message.media;
        // Um stream pode ter chegado antes do aviso: classifica agora.
        for (const stream of peer.streams.values()) this.classify(from, peer, stream);
      }
      if (message.description) {
        const offer = message.description.type === "offer";
        const collision = offer && (peer.makingOffer || pc.signalingState !== "stable");
        peer.ignoreOffer = !peer.polite && collision;
        if (peer.ignoreOffer) return;
        if (collision) {
          await peer.offering.catch(() => {});
          await new Promise((done) => setTimeout(done, YIELD_MS));
          if (this.peers.get(from) !== peer) return;
        }

        await pc.setRemoteDescription(message.description);
        await this.flushCandidates(peer);
        if (offer) {
          await pc.setLocalDescription();
          this.describe(from, pc);
        }
      } else if (message.candidate) {
        // O gossip pode entregar o candidato antes da descrição.
        if (!pc.remoteDescription) {
          peer.pendingCandidates.push(message.candidate);
          return;
        }
        await this.addCandidate(peer, message.candidate);
      }
    } catch (err) {
      console.warn("[rtc] sinalização com", from, err);
    }
  }

  close(id: string): void {
    const peer = this.peers.get(id);
    if (!peer) return;
    peer.pc.close();
    this.peers.delete(id);
    this.hooks.onClosed(id);
  }

  /** Fecha tudo de vez. Depois disso a malha não serve mais. */
  closeAll(): void {
    window.clearInterval(this.watcher);
    for (const id of [...this.peers.keys()]) this.close(id);
  }

  /** Confere cada conexão e insiste nas que não conectaram. */
  private watch(): void {
    const now = performance.now();
    for (const [id, peer] of [...this.peers]) {
      const { pc } = peer;
      if (peer.askAgain > 0) {
        peer.askAgain -= 1;
        this.send(id, { want: peer.asked });
      }
      if (pc.connectionState === "connected") {
        peer.since = now;
        peer.attempts = 0;
        this.settle(id, peer, now);
        continue;
      }
      if (now - peer.since < STUCK_MS) continue;
      peer.since = now;
      peer.attempts += 1;
      this.hooks.onRetry?.(id, peer.attempts);
      console.info(
        `[rtc] ${id.slice(-4)} não conectou (${pc.connectionState}, ${pc.signalingState}), tentativa ${peer.attempts}`,
      );
      if (peer.attempts % 3 === 0) {
        if (peer.polite) this.send(id, { reset: "pedir" });
        else this.reset(id);
      } else if (pc.signalingState === "have-local-offer" && pc.localDescription) {
        // A oferta ou a resposta se perdeu: manda de novo, já com os
        // candidatos que apareceram até aqui.
        this.describe(id, pc);
      } else {
        this.announceMedia(id);
        pc.restartIce();
      }
    }
  }

  /** Com a voz de pé, uma oferta de câmera ou tela sem resposta vai de novo. */
  private settle(id: string, peer: Peer, now: number): void {
    const { pc } = peer;
    if (pc.signalingState !== "have-local-offer" || !pc.localDescription) {
      peer.unsettledAt = null;
      return;
    }
    peer.unsettledAt ??= now;
    if (now - peer.unsettledAt < STUCK_MS) return;
    peer.unsettledAt = now;
    console.info(`[rtc] ${id.slice(-4)} não respondeu sobre o vídeo, mandando de novo`);
    this.describe(id, pc);
  }

  /** Recomeça do zero com alguém, avisando o outro lado pra fazer o mesmo. */
  private reset(id: string): void {
    if (!this.peers.has(id)) return;
    this.send(id, { reset: "fazer" });
    this.reopen(id);
  }

  private reopen(id: string): void {
    const old = this.peers.get(id);
    // Não está mais no canal: quem abre é o `reconcile`.
    if (!old) return;
    this.close(id);
    const peer = this.open(id);
    peer.attempts = old.attempts;
    if (!old.connected) peer.changedAt = old.changedAt;
  }

  /** "Tentar de novo" só com uma pessoa, sem esperar o vigia. */
  retry(id: string): void {
    const peer = this.peers.get(id);
    if (!peer) return;
    if (peer.polite) {
      this.send(id, { reset: "pedir" });
      // Se o outro lado não atender (versão antiga), o vigia age logo.
      peer.since = performance.now() - STUCK_MS + WATCH_MS;
    } else {
      this.reset(id);
    }
  }

  /** Mede cada conexão: estado, atraso, perda e se o som está chegando. */
  async measure(): Promise<Record<string, LinkSample>> {
    const entries = await Promise.all(
      [...this.peers].map(async ([id, peer]) => [id, await this.sample(peer)] as const),
    );
    return Object.fromEntries(entries);
  }

  private async sample(peer: Peer): Promise<LinkSample> {
    const now = performance.now();
    let rttMs: number | null = null;
    let received = 0;
    let lost = 0;
    const stats = await peer.pc.getStats().catch(() => null);
    stats?.forEach((s) => {
      if (s.type === "candidate-pair" && s.nominated && s.currentRoundTripTime !== undefined) {
        rttMs = s.currentRoundTripTime * 1000;
      }
      if (s.type === "inbound-rtp" && s.kind === "audio") {
        received += s.packetsReceived ?? 0;
        lost += s.packetsLost ?? 0;
      }
    });

    const before = peer.heard;
    let loss: number | null = null;
    if (before) {
      const got = received - before.received;
      const gone = Math.max(0, lost - before.lost);
      if (got + gone > 0) loss = gone / (got + gone);
    }
    // Só anda quando chega som: a diferença é o tempo em silêncio.
    const fresh = !before || received > before.received;
    peer.heard = { received, lost, at: fresh ? now : before.at };

    return {
      state: peer.pc.connectionState,
      answered: peer.pc.remoteDescription !== null,
      attempts: peer.attempts,
      secs: (now - peer.changedAt) / 1000,
      rttMs,
      loss,
      silentSecs: (now - peer.heard.at) / 1000,
    };
  }

  private open(id: string): Peer {
    this.hooks.onState(id, "new");
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    const peer: Peer = {
      pc,
      polite: this.myId > id,
      makingOffer: false,
      offering: Promise.resolve(),
      ignoreOffer: false,
      pendingCandidates: [],
      senders: {},
      kinds: {},
      streams: new Map(),
      since: performance.now(),
      attempts: 0,
      changedAt: performance.now(),
      connected: false,
      heard: null,
      theirs: { cam: true, screen: true },
      asked: { cam: true, screen: true },
      askAgain: 0,
      queue: Promise.resolve(),
      unsettledAt: null,
    };
    this.peers.set(id, peer);

    pc.onnegotiationneeded = async () => {
      try {
        peer.makingOffer = true;
        peer.offering = pc.setLocalDescription();
        await peer.offering;
        this.describe(id, pc);
      } catch (err) {
        console.warn("[rtc] oferta para", id, err);
      } finally {
        peer.makingOffer = false;
      }
    };
    pc.onicecandidate = ({ candidate }) => {
      if (candidate) this.send(id, { candidate: candidate.toJSON() });
    };
    pc.ontrack = ({ track, streams }) => {
      const stream = streams[0] ?? new MediaStream([track]);
      peer.streams.set(stream.id, stream);
      stream.onremovetrack = () => {
        if (stream.getTracks().length === 0) {
          peer.streams.delete(stream.id);
          const kind = peer.kinds[stream.id];
          if (kind && kind !== "audio") this.hooks.onMedia(id, kind, null);
        }
      };
      this.classify(id, peer, stream);
    };
    pc.onconnectionstatechange = () => {
      console.info(`[rtc] ${id.slice(-4)} ${pc.connectionState}`);
      const connected = pc.connectionState === "connected";
      if (connected !== peer.connected) {
        peer.connected = connected;
        peer.changedAt = performance.now();
        peer.heard = null;
      }
      this.hooks.onState(id, pc.connectionState);
      if (pc.connectionState === "failed") pc.restartIce();
      if (pc.connectionState === "connected") {
        // Reconectou: o outro lado pode ter esquecido o que eu não quero ver.
        if (!peer.asked.cam || !peer.asked.screen) peer.askAgain = Math.max(peer.askAgain, 1);
        for (const kind of ["audio", "cam", "screen"] as const) void this.tune(peer, kind);
      }
    };

    this.announceMedia(id);
    for (const kind of ["audio", "cam", "screen"] as const) this.applyLocal(peer, kind);
    this.syncWants();
    return peer;
  }

  /** Avisa quem chegou de quê é cada stream, pelo `classify` do outro lado. */
  private classify(id: string, peer: Peer, stream: MediaStream): void {
    const hasVideo = stream.getVideoTracks().length > 0;
    const kind = peer.kinds[stream.id] ?? (hasVideo ? null : "audio");
    if (kind) this.hooks.onMedia(id, kind, stream);
  }

  /** Põe, troca, esvazia ou tira uma trilha local numa conexão. */
  private applyLocal(peer: Peer, kind: MediaKind): void {
    const local = this.local[kind];
    const sender = peer.senders[kind];
    // Vídeo que a pessoa não quer ver: a trilha fica, mas vazia.
    const track = local && (kind === "audio" || peer.theirs[kind]) ? local.track : null;
    try {
      if (local && !sender) {
        const added = peer.pc.addTrack(local.track, local.stream);
        peer.senders[kind] = added;
        if (!track) void added.replaceTrack(null);
        void this.tune(peer, kind);
      } else if (local && sender && sender.track !== track) {
        void sender.replaceTrack(track);
      } else if (!local && sender) {
        peer.pc.removeTrack(sender);
        delete peer.senders[kind];
      }
    } catch (err) {
      console.warn("[rtc] trilha", kind, err);
    }
  }

  /** Aplica o teto de banda: a voz sobe pra 64 kbps no Opus; câmera e tela
   * ficam no teto da qualidade escolhida. */
  private async tune(peer: Peer, kind: MediaKind): Promise<void> {
    const sender = peer.senders[kind];
    const bps = this.bitrate[kind];
    if (!sender || !bps) return;
    try {
      const params = sender.getParameters();
      if (!params.encodings?.length) return;
      if (params.encodings[0].maxBitrate === bps) return;
      params.encodings[0].maxBitrate = bps;
      await sender.setParameters(params);
    } catch {
      // Antes da negociação o navegador pode recusar; tenta de novo ao conectar.
    }
  }

  /** Qual stream meu é o quê. */
  private media(): Record<string, MediaKind> {
    const media: Record<string, MediaKind> = {};
    for (const [kind, local] of Object.entries(this.local) as [MediaKind, Local][]) {
      media[local.stream.id] = kind;
    }
    return media;
  }

  private announceMedia(to: string): void {
    this.send(to, { media: this.media() });
  }

  /** Manda a oferta ou a resposta, sempre com o `media` junto: separado, ele
   * poderia se perder e o vídeo chegaria sem ninguém saber o que é. */
  private describe(to: string, pc: RTCPeerConnection): void {
    if (!pc.localDescription) return;
    this.send(to, { media: this.media(), description: pc.localDescription.toJSON() });
  }

  private async flushCandidates(peer: Peer): Promise<void> {
    const pending = peer.pendingCandidates.splice(0);
    for (const candidate of pending) await this.addCandidate(peer, candidate);
  }

  private async addCandidate(peer: Peer, candidate: RTCIceCandidateInit): Promise<void> {
    try {
      await peer.pc.addIceCandidate(candidate);
    } catch (err) {
      if (!peer.ignoreOffer) throw err;
    }
  }

  private send(to: string, message: SignalMessage): void {
    this.hooks.send(to, JSON.stringify(message));
  }
}
