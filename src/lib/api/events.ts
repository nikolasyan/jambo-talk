/**
 * Eventos que o Rust manda pro front.
 *
 * Os nomes são os mesmos de `src-tauri/src/lib.rs` (`mod event`).
 * Cada função devolve outra que cancela a escuta.
 */
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type { MemberView } from "./types/MemberView";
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
