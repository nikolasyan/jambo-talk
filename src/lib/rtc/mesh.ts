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
 * As mensagens (ofertas, respostas, candidatos e o aviso `media`) não saem
 * daqui direto: elas vão pelo Rust, que as entrega pelo gossip do iroh.
 */

export type MediaKind = "audio" | "cam" | "screen";

/** Bitrate da voz no Opus. O padrão do navegador fica perto de 32 kbps. */
const VOICE_BITRATE = 64_000;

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
};

type Peer = {
  pc: RTCPeerConnection;
  polite: boolean;
  makingOffer: boolean;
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
    const peer = this.peers.get(from) ?? this.open(from);
    const { pc } = peer;

    try {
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

        await pc.setRemoteDescription(message.description);
        await this.flushCandidates(peer);
        if (offer) {
          await pc.setLocalDescription();
          this.send(from, { description: pc.localDescription!.toJSON() });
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
      if (pc.connectionState === "connected") {
        peer.since = now;
        peer.attempts = 0;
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
        this.announceMedia(id);
        this.send(id, { description: pc.localDescription.toJSON() });
      } else {
        this.announceMedia(id);
        pc.restartIce();
      }
    }
  }

  /** Recomeça do zero com alguém, avisando o outro lado pra fazer o mesmo. */
  private reset(id: string): void {
    if (!this.peers.has(id)) return;
    this.send(id, { reset: "fazer" });
    this.reopen(id);
  }

  private reopen(id: string): void {
    const attempts = this.peers.get(id)?.attempts;
    // Não está mais no canal: quem abre é o `reconcile`.
    if (attempts === undefined) return;
    this.close(id);
    this.open(id).attempts = attempts;
  }

  private open(id: string): Peer {
    this.hooks.onState(id, "new");
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    const peer: Peer = {
      pc,
      polite: this.myId > id,
      makingOffer: false,
      ignoreOffer: false,
      pendingCandidates: [],
      senders: {},
      kinds: {},
      streams: new Map(),
      since: performance.now(),
      attempts: 0,
    };
    this.peers.set(id, peer);

    pc.onnegotiationneeded = async () => {
      try {
        peer.makingOffer = true;
        await pc.setLocalDescription();
        this.send(id, { description: pc.localDescription!.toJSON() });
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
      this.hooks.onState(id, pc.connectionState);
      if (pc.connectionState === "failed") pc.restartIce();
      if (pc.connectionState === "connected") {
        for (const kind of ["audio", "cam", "screen"] as const) void this.tune(peer, kind);
      }
    };

    this.announceMedia(id);
    for (const kind of ["audio", "cam", "screen"] as const) this.applyLocal(peer, kind);
    return peer;
  }

  /** Avisa quem chegou de quê é cada stream, pelo `classify` do outro lado. */
  private classify(id: string, peer: Peer, stream: MediaStream): void {
    const hasVideo = stream.getVideoTracks().length > 0;
    const kind = peer.kinds[stream.id] ?? (hasVideo ? null : "audio");
    if (kind) this.hooks.onMedia(id, kind, stream);
  }

  /** Põe, troca ou tira uma trilha local numa conexão. */
  private applyLocal(peer: Peer, kind: MediaKind): void {
    const local = this.local[kind];
    const sender = peer.senders[kind];
    try {
      if (local && !sender) {
        peer.senders[kind] = peer.pc.addTrack(local.track, local.stream);
        void this.tune(peer, kind);
      } else if (local && sender && sender.track !== local.track) {
        void sender.replaceTrack(local.track);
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

  private announceMedia(to: string): void {
    const media: Record<string, MediaKind> = {};
    for (const [kind, local] of Object.entries(this.local) as [MediaKind, Local][]) {
      media[local.stream.id] = kind;
    }
    this.send(to, { media });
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
