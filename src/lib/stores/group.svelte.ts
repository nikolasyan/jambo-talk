/** O grupo: canais, membros e o estado da conexão. */
import { commands, onNetStatus, onPresence, type MemberView, type NetStatus } from "../api";

class GroupStore {
  name = $state("Nosso grupo");
  channels = $state<string[]>([]);
  iceServers = $state.raw<RTCIceServer[]>([]);
  members = $state.raw<MemberView[]>([]);
  net = $state<NetStatus>("starting");

  online = $derived(this.members.filter((m) => m.online));
  offline = $derived(this.members.filter((m) => !m.online));

  /** Quem está online num canal, com você primeiro. */
  inChannel(channel: string): MemberView[] {
    return this.members.filter((m) => m.online && m.channel === channel);
  }

  async init(): Promise<void> {
    const info = await commands.groupGet();
    this.name = info.name;
    this.channels = info.channels;
    this.iceServers = info.stunServers.map((urls) => ({ urls }));

    // Escuta primeiro e pede o estado depois, pra não perder nada no meio.
    await onPresence((members) => (this.members = members));
    await onNetStatus((status) => (this.net = status));
    this.members = await commands.presenceGet();
    this.net = await commands.netStatusGet();
  }
}

export const group = new GroupStore();
