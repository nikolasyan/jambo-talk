/**
 * Comandos do Rust. A única parte do front que chama `invoke`.
 *
 * Cada função tem um comando de mesmo nome em `src-tauri/src/commands.rs`.
 * Os tipos vêm de `./types`, gerados a partir do Rust pelo ts-rs.
 */
import { invoke } from "@tauri-apps/api/core";

import type { GroupInfo } from "./types/GroupInfo";
import type { MemberView } from "./types/MemberView";
import type { NetStatus } from "./types/NetStatus";
import type { ProfileView } from "./types/ProfileView";

export const commands = {
  /** O próprio perfil. `name` vem `null` antes da tela de entrada. */
  profileGet: () => invoke<ProfileView>("profile_get"),

  /** Salva nome e foto (data URL de até 48 KB). */
  profileSave: (name: string, avatar: string | null) =>
    invoke<ProfileView>("profile_save", { name, avatar }),

  /** Nome do grupo, canais e servidores STUN. */
  groupGet: () => invoke<GroupInfo>("group_get"),

  /** A lista de membros agora. Depois ela chega por `onPresence`. */
  presenceGet: () => invoke<MemberView[]>("presence_get"),

  /** O estado da conexão agora. Depois ele chega por `onNetStatus`. */
  netStatusGet: () => invoke<NetStatus>("net_status_get"),

  channelJoin: (channel: string) => invoke<void>("channel_join", { channel }),

  channelLeave: () => invoke<void>("channel_leave"),

  mediaStateSet: (mic: boolean, cam: boolean, screen: boolean) =>
    invoke<void>("media_state_set", { mic, cam, screen }),

  /** Manda uma mensagem do WebRTC pra um membro, pelo Rust. */
  signalSend: (to: string, payload: string) => invoke<void>("signal_send", { to, payload }),
};
