/** O grupo: nome, canais, membros e o estado da conexão. */
import {
  commands,
  onGroup,
  onNetReport,
  onNetStatus,
  onPresence,
  type ChannelView,
  type GroupView,
  type MemberView,
  type NetReport,
  type NetStatus,
} from "../api";

/** Depois desse tempo procurando sem achar ninguém, o app avisa. */
const LONG_SEARCH_MS = 60_000;

class GroupStore {
  name = $state("Nosso grupo");
  channels = $state.raw<ChannelView[]>([]);
  iceServers = $state.raw<RTCIceServer[]>([]);
  /** A lista como veio do Rust. Quem decide conexão olha esta. */
  announced = $state.raw<MemberView[]>([]);
  /**
   * Quem a presença perdeu, mas a chamada segura no seu canal porque a voz
   * continua de pé (`rtc/whoIsHere.ts`). Vale como a pessoa estava por último.
   */
  held = $state.raw<Record<string, MemberView>>({});
  /** Os membros pra mostrar: a lista do Rust com os segurados no lugar. */
  members = $derived(withHeld(this.announced, this.held));
  net = $state<NetStatus>("starting");
  report = $state.raw<NetReport | null>(null);
  /** O Windows diz que tem internet. */
  internet = $state(navigator.onLine);
  /** Faz tempo que procura e ainda não achou ninguém. */
  searchingLong = $state(false);
  private searchTimer: number | null = null;

  /**
   * Chegou uma lista nova. Roda antes de ela aparecer, pra quem for segurado
   * não piscar como offline na tela. Quem liga é a chamada.
   */
  onAnnounced: (members: MemberView[]) => void = () => {};

  online = $derived(this.members.filter((m) => m.online));
  offline = $derived(this.members.filter((m) => !m.online));

  /** Quem está online num canal (pelo id), com você primeiro. */
  inChannel(channel: string): MemberView[] {
    return this.members.filter((m) => m.online && m.channel === channel);
  }

  /** Nome do canal pelo id. Canal apagado vira "canal apagado". */
  channelName(id: string | null | undefined): string {
    if (!id) return "";
    return this.channels.find((c) => c.id === id)?.name ?? "canal apagado";
  }

  hasChannel(id: string | null | undefined): boolean {
    return !!id && this.channels.some((c) => c.id === id);
  }

  async init(): Promise<void> {
    // Escuta primeiro e pede o estado depois, pra não perder nada no meio.
    await onPresence((members) => this.announce(members));
    await onNetStatus((status) => (this.net = status));
    await onNetReport((report) => this.applyReport(report));
    await onGroup((group) => this.apply(group));

    const info = await commands.groupGet();
    this.apply(info);
    this.iceServers = info.stunServers.map((urls) => ({ urls }));
    this.announce(await commands.presenceGet());
    this.applyReport(await commands.netReportGet());

    window.addEventListener("offline", () => (this.internet = false));
    window.addEventListener("online", () => {
      this.internet = true;
      // A internet voltou: procura agora, sem esperar a próxima tentativa.
      void this.recheck().catch(() => {});
    });
  }

  private announce(members: MemberView[]): void {
    try {
      this.onAnnounced(members);
    } finally {
      this.announced = members;
    }
  }

  createChannel(name: string): Promise<string> {
    return commands.channelCreate(name);
  }

  renameChannel(id: string, name: string): Promise<void> {
    return commands.channelRename(id, name);
  }

  deleteChannel(id: string): Promise<void> {
    return commands.channelDelete(id);
  }

  async rename(name: string): Promise<void> {
    this.apply(await commands.groupRename(name));
  }

  /** Refaz os testes de conexão e recomeça a busca na hora. */
  recheck(): Promise<void> {
    this.restartSearchTimer();
    return commands.netRecheck();
  }

  private applyReport(report: NetReport): void {
    this.report = report;
    this.net = report.status;
    const searching = report.status === "searching" && report.neighbors === 0;
    if (!searching) this.stopSearchTimer();
    else if (this.searchTimer === null) this.restartSearchTimer();
  }

  private restartSearchTimer(): void {
    this.stopSearchTimer();
    this.searchTimer = window.setTimeout(() => {
      this.searchingLong = this.net === "searching";
    }, LONG_SEARCH_MS);
  }

  private stopSearchTimer(): void {
    if (this.searchTimer !== null) window.clearTimeout(this.searchTimer);
    this.searchTimer = null;
    this.searchingLong = false;
  }

  private apply(group: GroupView): void {
    this.name = group.name;
    this.channels = group.channels;
  }
}

/** Troca os segurados pelo que eram, na mesma ordem do Rust: você, quem está
 * online e quem está offline, cada parte por nome. */
function withHeld(announced: MemberView[], held: Record<string, MemberView>): MemberView[] {
  if (Object.keys(held).length === 0) return announced;
  const rank = (m: MemberView) => (m.isMe ? 0 : m.online ? 1 : 2);
  const key = (m: MemberView) => m.name.toLowerCase();
  return announced
    .map((m) => (held[m.id] ? { ...held[m.id], name: m.name, avatar: m.avatar } : m))
    .sort((a, b) => rank(a) - rank(b) || (key(a) < key(b) ? -1 : key(a) > key(b) ? 1 : 0));
}

export const group = new GroupStore();
