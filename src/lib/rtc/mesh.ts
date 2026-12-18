/**
 * Malha de conexões WebRTC: uma por pessoa no mesmo canal.
 *
 * Usa a "negociação perfeita" do WebRTC: os dois lados podem mandar oferta ao
 * mesmo tempo, e o lado "educado" cede quando isso acontece. Quem é educado
 * sai da comparação dos ids, então os dois lados sempre concordam.
 *
 * As mensagens (ofertas, respostas e candidatos) não saem daqui direto: elas
 * vão pelo Rust, que as entrega pelo gossip do iroh.
 */

type SignalMessage = {
  description?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
};

export type MeshHooks = {
  /** Manda uma mensagem pro outro lado, pelo Rust. */
  send: (to: string, payload: string) => void;
  /** Chegou o áudio de alguém. */
  onStream: (id: string, stream: MediaStream) => void;
  /** A conexão com alguém fechou. */
  onClosed: (id: string) => void;
};

type Peer = {
  pc: RTCPeerConnection;
  polite: boolean;
  makingOffer: boolean;
  ignoreOffer: boolean;
  pendingCandidates: RTCIceCandidateInit[];
};

export class Mesh {
  private peers = new Map<string, Peer>();

  constructor(
    private readonly myId: string,
    private readonly iceServers: RTCIceServer[],
    private readonly local: MediaStream,
    private readonly hooks: MeshHooks,
  ) {}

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

  /** Trata uma mensagem que chegou de outro membro. */
  async handleSignal(from: string, raw: string): Promise<void> {
    let message: SignalMessage;
    try {
      message = JSON.parse(raw);
    } catch {
      return;
    }
    const peer = this.peers.get(from) ?? this.open(from);
    const { pc } = peer;

    try {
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

  closeAll(): void {
    for (const id of [...this.peers.keys()]) this.close(id);
  }

  private open(id: string): Peer {
    const pc = new RTCPeerConnection({ iceServers: this.iceServers });
    const peer: Peer = {
      pc,
      polite: this.myId > id,
      makingOffer: false,
      ignoreOffer: false,
      pendingCandidates: [],
    };
    this.peers.set(id, peer);

    for (const track of this.local.getTracks()) pc.addTrack(track, this.local);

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
      this.hooks.onStream(id, streams[0] ?? new MediaStream([track]));
    };
    pc.onconnectionstatechange = () => {
      if (pc.connectionState === "failed") pc.restartIce();
    };
    return peer;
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
