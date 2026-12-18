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

class GroupStore {
  name = $state("Nosso grupo");
  channels = $state.raw<ChannelView[]>([]);
  iceServers = $state.raw<RTCIceServer[]>([]);
  members = $state.raw<MemberView[]>([]);
  net = $state<NetStatus>("starting");
  report = $state.raw<NetReport | null>(null);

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
    await onPresence((members) => (this.members = members));
    await onNetStatus((status) => (this.net = status));
    await onNetReport((report) => {
      this.report = report;
      this.net = report.status;
    });
    await onGroup((group) => this.apply(group));

    const info = await commands.groupGet();
    this.apply(info);
    this.iceServers = info.stunServers.map((urls) => ({ urls }));
    this.members = await commands.presenceGet();
    this.report = await commands.netReportGet();
    this.net = this.report.status;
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

  /** Refaz os testes de conexão e tenta reconectar na hora. */
  recheck(): Promise<void> {
    return commands.netRecheck();
  }

  private apply(group: GroupView): void {
    this.name = group.name;
    this.channels = group.channels;
  }
}

export const group = new GroupStore();
