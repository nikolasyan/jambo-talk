/**
 * Web Audio de mentira pros testes: guarda quem está ligado em quem.
 * O relógio anda junto com o `performance.now()` (o falso, no teste).
 */

export type FakeParam = { value: number };
const param = (value = 0) => ({
  value,
  setValueAtTime() {},
  linearRampToValueAtTime() {},
  exponentialRampToValueAtTime() {},
  setTargetAtTime() {},
});

export class FakeNode {
  to: FakeNode[] = [];
  gain = param(1);
  threshold = param(-24);
  knee = param(30);
  ratio = param(12);
  attack = param(0.003);
  release = param(0.25);
  fftSize = 2048;
  channelCount = 2;
  channelCountMode = "max";
  stream: FakeStream | null = null;
  constructor(readonly kind: string) {}
  connect(next: FakeNode) {
    this.to.push(next);
    return next;
  }
  disconnect() {
    this.to = [];
  }
}

export class FakeTrack {
  readyState = "live";
  enabled = true;
  private ended: (() => void)[] = [];
  constructor(readonly label: string) {}
  stop() {
    this.readyState = "ended";
  }
  addEventListener(_: string, run: () => void) {
    this.ended.push(run);
  }
  /** O aparelho foi desconectado. */
  unplug() {
    this.readyState = "ended";
    for (const run of this.ended) run();
  }
  async applyConstraints() {}
}

export class FakeStream {
  constructor(readonly track: FakeTrack) {}
  getTracks() {
    return [this.track];
  }
  getAudioTracks() {
    return [this.track];
  }
}

export class FakeAudioContext {
  static all: FakeAudioContext[] = [];
  nodes: FakeNode[] = [];
  state = "running";
  destination = new FakeNode("saída");
  private readonly born = performance.now();
  constructor() {
    FakeAudioContext.all.push(this);
  }
  get currentTime() {
    return (performance.now() - this.born) / 1000;
  }
  private make(kind: string, stream: FakeStream | null = null) {
    const node = new FakeNode(kind);
    node.stream = stream;
    this.nodes.push(node);
    return node;
  }
  createGain = () => this.make("ganho");
  createAnalyser = () => this.make("medidor");
  createDynamicsCompressor = () => this.make("compressor");
  createMediaStreamSource = (stream: FakeStream) => this.make("entrada", stream);
  createMediaStreamDestination = () => this.make("stream", new FakeStream(new FakeTrack("saída")));
  async resume() {
    this.state = "running";
  }
  async close() {
    this.state = "closed";
  }
}
