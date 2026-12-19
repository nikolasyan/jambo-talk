/**
 * Malha de conexões WebRTC: uma por pessoa no mesmo canal.
 *
 * Usa a "negociação perfeita" do WebRTC: os dois lados podem mandar oferta ao
 * mesmo tempo, e o lado "educado" cede quando isso acontece. Quem é educado
 * sai da comparação dos ids, então os dois lados sempre concordam.
 *
 * Ceder só vale antes da primeira resposta. Com a conexão já de pé, desfazer a
 * própria oferta faz o Chromium parar de entregar a voz ou o vídeo que já
 * chegava, sem erro nenhum. Aí os dois lados recomeçam a conexão.
 *
 * Cada PC manda até três coisas: a voz (sempre), a câmera e a tela. Câmera e
 * tela entram com `addTrack` e saem mudando a direção da linha combinada, e a
 * negociação perfeita refaz a oferta sozinha. Ligar de novo usa a mesma linha:
 * uma linha nova a cada vez faria a oferta crescer até não caber numa mensagem
 * do gossip (64 KB). Como os dois chegam como vídeo, antes de mandar a
 * gente avisa o outro lado qual stream é o quê (`media`). O som da tela vai
 * no mesmo stream dela: quem está numa versão sem esse som só não ouve.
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
import { askStereo, audioMids, originOf } from "./sdp";
import type { Hit } from "../stores/jambos.svelte";

export type MediaKind = "audio" | "cam" | "screen";

/** Cada trilha que sai daqui. A tela pode ter duas: a imagem e o som. */
type Slot = MediaKind | "screenSound";

const SLOTS: readonly Slot[] = ["audio", "cam", "screen", "screenSound"];

/** Bitrate da voz no Opus. O padrão do navegador fica perto de 32 kbps. */
const VOICE_BITRATE = 64_000;

/** Som da tela: estéreo, com música e jogo. */
const SCREEN_SOUND_BITRATE = 128_000;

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

/** Conexão aberta há menos que isso já é o recomeço que o outro lado pediu. */
const FRESH_MS = 3000;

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
  /** Acertei um jambo no quadro de alguém do canal. */
  jambo?: Hit;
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
  /** Essa pessoa acertou um jambo em alguém. */
  onJambo?: (from: string, hit: Hit) => void;
};

type Peer = {
  pc: RTCPeerConnection;
  polite: boolean;
  makingOffer: boolean;
  /** A oferta sendo montada agora. */
  offering: Promise<void>;
  ignoreOffer: boolean;
  pendingCandidates: RTCIceCandidateInit[];
  /** A linha combinada de cada trilha. Fica aqui mesmo com a trilha desligada. */
  lines: Partial<Record<Slot, RTCRtpTransceiver>>;
  /** O que o outro lado disse que cada stream é. */
  kinds: Record<string, MediaKind>;
  /** O que cada stream é, mesmo depois que o outro lado para de anunciar. */
  known: Map<string, MediaKind>;
  /** Streams que já chegaram, pelo id. */
  streams: Map<string, MediaStream>;
  /** Quando esta conexão foi aberta. */
  openedAt: number;
  /** Recomeçou pela oferta, antes de chegar o aviso de recomeço. */
  early: boolean;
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

/** Essa linha está mandando a minha trilha (e não só recebendo, ou parada). */
const sends = (line: RTCRtpTransceiver) => line.direction === "sendrecv" || line.direction === "sendonly";

export class Mesh {
  private peers = new Map<string, Peer>();
  /** De que conexão de cada pessoa a gente já desistiu, pra ignorar o que sobrou dela. */
  private gone = new Map<string, string>();
  private local: Partial<Record<Slot, Local>> = {};
  /**
   * Com que stream a câmera e a tela se apresentam. É sempre o mesmo, e só o id
   * importa: assim desligar e ligar rápido não confunde quem recebe.
   */
  private readonly badges = { cam: new MediaStream(), screen: new MediaStream() };
  /** Teto de banda de cada envio, por pessoa. Voz e som da tela são fixos. */
  private bitrate: Record<Slot, number | null> = {
    audio: VOICE_BITRATE,
    cam: null,
    screen: null,
    screenSound: SCREEN_SOUND_BITRATE,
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

  /** Liga, troca ou desliga (`null`) a câmera ou a tela pra todo mundo. A
   * tela leva o som dela junto, se tiver. */
  setVideo(kind: "cam" | "screen", stream: MediaStream | null): void {
    const badge = this.badges[kind];
    this.setLocal(kind, badge, stream?.getVideoTracks()[0]);
    if (kind === "screen") this.setLocal("screenSound", badge, stream?.getAudioTracks()[0]);
    for (const [id, peer] of this.peers) {
      this.announceMedia(id);
      this.applyLocal(peer, kind);
      if (kind === "screen") this.applyLocal(peer, "screenSound");
    }
  }

  private setLocal(slot: Slot, stream: MediaStream, track: MediaStreamTrack | undefined): void {
    if (track) this.local[slot] = { track, stream };
    else delete this.local[slot];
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

  /** Mostra pra todo mundo do canal um jambo que eu acertei. */
  tossJambo(hit: Hit): void {
    for (const id of this.peers.keys()) this.send(id, { jambo: hit });
  }

  /** Trata uma mensagem que chegou de outro membro. */
  async handleSignal(from: string, raw: string): Promise<void> {
    let message: SignalMessage;
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    if (message.jambo) {
      // Só de quem está no canal comigo, e sem passar pela fila da conexão.
      if (this.peers.has(from)) this.hooks.onJambo?.(from, message.jambo);
      return;
    }
    if (message.reset) {
      // Só o lado não educado decide. O educado obedece.
      const polite = this.myId > from;
      if (message.reset === "pedir" && !polite) {
        const peer = this.peers.get(from);
        if (peer && performance.now() - peer.openedAt > FRESH_MS) this.reset(from);
      }
      if (message.reset === "fazer" && polite) {
        const peer = this.peers.get(from);
        // Se a oferta chegou antes deste aviso, já recomeçou.
        if (peer?.early && performance.now() - peer.openedAt < FRESH_MS) peer.early = false;
        else this.reopen(from);
      }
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
    const origin = originOf(message.description?.sdp ?? "");
    // Sobra de antes do recomeço: aplicar na conexão nova estragaria ela.
    if (origin && origin === this.gone.get(from)) return;
    const known = originOf(pc.remoteDescription?.sdp ?? "");
    if (peer.polite && origin && known && origin !== known) {
      // O outro lado recomeçou, e a oferta passou na frente do aviso.
      this.reopen(from);
      const fresh = this.peers.get(from);
      if (!fresh) return;
      fresh.early = true;
      fresh.queue = this.process(from, fresh, message);
      return fresh.queue;
    }
    try {
      if (message.want) {
        peer.theirs = { cam: message.want.cam !== false, screen: message.want.screen !== false };
        this.applyLocal(peer, "cam");
        this.applyLocal(peer, "screen");
        this.applyLocal(peer, "screenSound");
      }
      if (message.media) {
        peer.kinds = message.media;
        // Um stream pode ter chegado antes do aviso: classifica agora.
        for (const stream of peer.streams.values()) this.classify(from, peer, stream);
      }
      if (message.description) {
        const offer = message.description.type === "offer";
        const collision = offer && (peer.makingOffer || pc.signalingState !== "stable");
        const standing = pc.currentRemoteDescription !== null;
        peer.ignoreOffer = collision && (!peer.polite || standing);
        if (collision && standing) {
          console.info(`[rtc] ${from.slice(-4)} as duas ofertas se cruzaram, recomeçando`);
          if (peer.polite) this.send(from, { reset: "pedir" });
          else this.reset(from);
          return;
        }
        if (peer.ignoreOffer) return;
        if (collision) {
          await peer.offering.catch(() => {});
          await new Promise((done) => setTimeout(done, YIELD_MS));
          if (this.peers.get(from) !== peer) return;
        }

        await pc.setRemoteDescription(message.description);
        await this.flushCandidates(peer);
        if (offer) {
          await this.describeMyself(peer, "answer");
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
    const origin = originOf(old.pc.remoteDescription?.sdp ?? "");
    if (origin) this.gone.set(id, origin);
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
    const voice = this.voiceTracks(peer);
    const stats = await peer.pc.getStats().catch(() => null);
    stats?.forEach((s) => {
      if (s.type === "candidate-pair" && s.nominated && s.currentRoundTripTime !== undefined) {
        rttMs = s.currentRoundTripTime * 1000;
      }
      if (s.type === "inbound-rtp" && s.kind === "audio" && voice.has(s.trackIdentifier)) {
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

  /** Trilhas de voz dessa pessoa, sem contar o som da tela dela. */
  private voiceTracks(peer: Peer): Set<string> {
    const tracks = new Set<string>();
    for (const stream of peer.streams.values()) {
      if (this.kindOf(peer, stream) !== "audio") continue;
      for (const track of stream.getAudioTracks()) tracks.add(track.id);
    }
    return tracks;
  }

  /**
   * Monta a minha oferta ou resposta. Se a pessoa manda o som da tela, pede
   * ele em estéreo; sem isso, deixa o navegador montar sozinho.
   */
  private async describeMyself(peer: Peer, type: "offer" | "answer"): Promise<void> {
    const { pc } = peer;
    const mids = audioMids(
      pc.remoteDescription?.sdp ?? "",
      (streamId) => (peer.kinds[streamId] ?? peer.known.get(streamId)) === "screen",
    );
    if (mids.size > 0) {
      try {
        const mine = type === "offer" ? await pc.createOffer() : await pc.createAnswer();
        await pc.setLocalDescription({ type, sdp: askStereo(mine.sdp ?? "", mids) });
        return;
      } catch (err) {
        console.warn("[rtc] som da tela sem estéreo", err);
      }
    }
    await pc.setLocalDescription();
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
      lines: {},
      kinds: {},
      known: new Map(),
      streams: new Map(),
      openedAt: performance.now(),
      early: false,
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
        peer.offering = this.describeMyself(peer, "offer");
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
        if (stream.getTracks().length > 0) {
          // Saiu só o som da tela: a imagem continua.
          this.classify(id, peer, stream);
          return;
        }
        const kind = this.kindOf(peer, stream);
        peer.streams.delete(stream.id);
        // Parou e ligou de novo rápido: o stream novo já pode estar no lugar.
        const replaced = [...peer.streams.values()].some((s) => this.kindOf(peer, s) === kind);
        if (kind && kind !== "audio" && !replaced) this.hooks.onMedia(id, kind, null);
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
        for (const slot of SLOTS) void this.tune(peer, slot);
      }
    };

    this.announceMedia(id);
    for (const slot of SLOTS) this.applyLocal(peer, slot);
    this.syncWants();
    return peer;
  }

  /** Avisa quem chegou de quê é cada stream, pelo `classify` do outro lado. */
  private classify(id: string, peer: Peer, stream: MediaStream): void {
    const kind = this.kindOf(peer, stream);
    if (!kind) return;
    peer.known.set(stream.id, kind);
    this.hooks.onMedia(id, kind, stream);
  }

  /** O que é esse stream: o que a pessoa disse ou, sem aviso e sem vídeo, a voz. */
  private kindOf(peer: Peer, stream: MediaStream): MediaKind | null {
    const told = peer.kinds[stream.id] ?? peer.known.get(stream.id);
    return told ?? (stream.getVideoTracks().length > 0 ? null : "audio");
  }

  /** Põe, troca, esvazia ou tira uma trilha local numa conexão. */
  private applyLocal(peer: Peer, slot: Slot): void {
    const local = this.local[slot];
    const line = peer.lines[slot];
    // Vídeo que a pessoa não quer ver: a trilha fica, mas vazia. O som da
    // tela acompanha a tela.
    const wanted = slot === "audio" || peer.theirs[slot === "screenSound" ? "screen" : slot];
    const track = local && wanted ? local.track : null;
    try {
      if (!line) {
        if (!local) return;
        const sender = peer.pc.addTrack(local.track, local.stream);
        peer.lines[slot] = peer.pc.getTransceivers().find((t) => t.sender === sender);
        if (!track) this.swap(sender, slot, null);
        void this.tune(peer, slot);
        return;
      }
      const receives = line.direction === "sendrecv" || line.direction === "recvonly";
      if (local && !sends(line)) line.direction = receives ? "sendrecv" : "sendonly";
      if (!local && sends(line)) line.direction = receives ? "recvonly" : "inactive";
      this.swap(line.sender, slot, track);
      if (local) void this.tune(peer, slot);
    } catch (err) {
      console.warn("[rtc] trilha", slot, err);
    }
  }

  /** Troca o que vai numa linha. As trocas entram em fila: vale a última. */
  private swap(sender: RTCRtpSender, slot: Slot, track: MediaStreamTrack | null): void {
    sender.replaceTrack(track).catch((err) => console.warn("[rtc] troca de trilha", slot, err));
  }

  /** Aplica o teto de banda: a voz sobe pra 64 kbps no Opus e o som da tela
   * pra 128; câmera e tela ficam no teto da qualidade escolhida. */
  private async tune(peer: Peer, slot: Slot): Promise<void> {
    const sender = peer.lines[slot]?.sender;
    const bps = this.bitrate[slot];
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
    for (const kind of ["audio", "cam", "screen"] as const) {
      const local = this.local[kind];
      if (local) media[local.stream.id] = kind;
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
    for (const candidate of pending) {
      // Um candidato de antes do recomeço não pode impedir a resposta.
      await this.addCandidate(peer, candidate).catch((err) => console.warn("[rtc] candidato", err));
    }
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
