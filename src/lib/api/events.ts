/**
 * Eventos que o Rust manda pro front.
 *
 * Os nomes são os mesmos de `src-tauri/src/lib.rs` (`mod event`), `devices.rs`,
 * `problems.rs` e `tray.rs`.
 * Cada função devolve outra que cancela a escuta.
 */
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { GroupView } from "./types/GroupView";
import type { MemberView } from "./types/MemberView";
import type { NetReport } from "./types/NetReport";
import type { NetStatus } from "./types/NetStatus";
import type { SignalFrom } from "./types/SignalFrom";

/** A lista de membros mudou. Chega a lista inteira, já ordenada. */
export const onPresence = (handler: (members: MemberView[]) => void): Promise<UnlistenFn> =>
  listen<MemberView[]>("presence_updated", (e) => handler(e.payload));

/** Chegou uma mensagem do WebRTC de outro membro. */
export const onSignal = (handler: (signal: SignalFrom) => void): Promise<UnlistenFn> =>
  listen<SignalFrom>("signal_received", (e) => handler(e.payload));

/** O estado da conexão com o grupo mudou. */
export const onNetStatus = (handler: (status: NetStatus) => void): Promise<UnlistenFn> =>
  listen<NetStatus>("net_status", (e) => handler(e.payload));

/** O diagnóstico da conexão mudou. */
export const onNetReport = (handler: (report: NetReport) => void): Promise<UnlistenFn> =>
  listen<NetReport>("net_report", (e) => handler(e.payload));

/** O nome do grupo ou os canais mudaram (aqui ou em outro PC). */
export const onGroup = (handler: (group: GroupView) => void): Promise<UnlistenFn> =>
  listen<GroupView>("group_updated", (e) => handler(e.payload));

/** Algo falhou neste PC. O que foi está em `problemsTake`. */
export const onProblem = (handler: () => void): Promise<UnlistenFn> => listen("problem", () => handler());

/** O microfone padrão do Windows mudou. */
export const onDefaultMic = (handler: () => void): Promise<UnlistenFn> =>
  listen("default_mic_changed", () => handler());

/** A janela apareceu (`true`) ou foi pra bandeja ou minimizada (`false`). */
export const onWindowShown = (handler: (shown: boolean) => void): Promise<UnlistenFn> =>
  listen<boolean>("window_shown", (e) => handler(e.payload));
