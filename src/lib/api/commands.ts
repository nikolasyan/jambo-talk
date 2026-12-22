/**
 * Comandos do Rust. A única parte do front que chama `invoke`.
 *
 * Cada função tem um comando de mesmo nome em `src-tauri/src/commands.rs`.
 * Os tipos vêm de `./types`, gerados a partir do Rust pelo ts-rs.
 */
import { Channel, invoke } from "@tauri-apps/api/core";

import type { GroupInfo } from "./types/GroupInfo";
import type { GroupView } from "./types/GroupView";
import type { MemberView } from "./types/MemberView";
import type { NetReport } from "./types/NetReport";
import type { NetStatus } from "./types/NetStatus";
import type { Problem } from "./types/Problem";
import type { ProfileView } from "./types/ProfileView";

/** Os sons de `src-tauri/src/sound.rs`: avisos do canal, o teste e os de interação. */
export type SoundName = "entrou" | "saiu" | "teste" | TouchSound;
export type TouchSound = "ligou" | "desligou" | "assistir" | "plateia_entrou" | "plateia_saiu";

/** O gasto do app com os processos do WebView2 (`AppUsage`, em `metrics.rs`). */
export type AppUsage = { cpu: number | null; memoriaMb: number; processos: number };

export const commands = {
  /** O próprio perfil. `name` vem `null` antes da tela de entrada. */
  profileGet: () => invoke<ProfileView>("profile_get"),

  /** Salva nome e foto (data URL de até 48 KB). */
  profileSave: (name: string, avatar: string | null) =>
    invoke<ProfileView>("profile_save", { name, avatar }),

  /** Guarda o código do grupo e entra nele. Trocar de código troca de grupo. */
  groupCodeSet: (code: string) => invoke<ProfileView>("group_code_set", { code }),

  /** Nome do grupo, canais e servidores STUN. Depois chega por `onGroup`. */
  groupGet: () => invoke<GroupInfo>("group_get"),

  /** Cria um canal de voz pra todo mundo. Devolve o id do canal. */
  channelCreate: (name: string) => invoke<string>("channel_create", { name }),

  /** Troca o nome de um canal, pra todo mundo. */
  channelRename: (id: string, name: string) => invoke<void>("channel_rename", { id, name }),

  /** Apaga um canal, pra todo mundo. O Geral não pode. */
  channelDelete: (id: string) => invoke<void>("channel_delete", { id }),

  /** Troca o nome do grupo, pra todo mundo. */
  groupRename: (name: string) => invoke<GroupView>("group_rename", { name }),

  /** A lista de membros agora. Depois ela chega por `onPresence`. */
  presenceGet: () => invoke<MemberView[]>("presence_get"),

  /** O estado da conexão agora. Depois ele chega por `onNetStatus`. */
  netStatusGet: () => invoke<NetStatus>("net_status_get"),

  /** O diagnóstico da conexão agora. Depois ele chega por `onNetReport`. */
  netReportGet: () => invoke<NetReport>("net_report_get"),

  /** Refaz os testes de conexão e, se não há ninguém conectado, recomeça a busca. */
  netRecheck: () => invoke<void>("net_recheck"),

  /** Entra num canal de voz, pelo id. */
  channelJoin: (channel: string) => invoke<void>("channel_join", { channel }),

  channelLeave: () => invoke<void>("channel_leave"),

  mediaStateSet: (mic: boolean, cam: boolean, screen: boolean) =>
    invoke<void>("media_state_set", { mic, cam, screen }),

  /** Toca um som na saída de som com esse nome (`null` é a padrão).
   * Termina quando o som acaba e devolve se ele saiu mesmo. */
  soundPlay: (which: SoundName, speaker: string | null) =>
    invoke<boolean>("sound_play", { which, speaker }),

  /** Abre a pasta dos logs no Explorador de Arquivos. */
  logsOpen: () => invoke<void>("logs_open"),

  /** Grava uma linha no registro de desempenho deste PC. */
  metricsWrite: (line: Record<string, unknown>) => invoke<void>("metrics_write", { line }),

  /** CPU (em % do PC, desde a última pergunta) e memória do app agora. */
  appUsage: () => invoke<AppUsage>("app_usage"),

  /** Junta os logs num `.zip` em Downloads, sem IPs nem o código do grupo, e
   * mostra ele no Explorador. Devolve o nome do arquivo. */
  diagnosticsExport: (details: string) => invoke<string>("diagnostics_export", { details }),

  /** O que falhou neste PC desde a última pergunta. */
  problemsTake: () => invoke<Problem[]>("problems_take"),

  /** Compartilhar o som dessa janela mandaria a voz da galera junto? */
  windowHasAppSound: (window: number) => invoke<boolean>("window_has_app_sound", { window }),

  /**
   * Captura o som de uma janela ou, com `null`, o do PC menos o do app. Termina quando
   * a captura abriu; falha se este PC não souber. Cada pedaço é estéreo intercalado, 16
   * bits, 48 kHz; um vazio avisa que a captura caiu de vez. `id` é escolhido aqui, sempre
   * maior que os de antes, e uma captura nova encerra a anterior.
   */
  screenSoundStart: (id: number, window: number | null, onChunk: (pcm: ArrayBuffer) => void) => {
    // Um pedaço pequeno pode chegar como lista de números.
    const sound = new Channel<ArrayBuffer | number[]>((pcm) =>
      onChunk(pcm instanceof ArrayBuffer ? pcm : new Uint8Array(pcm).buffer),
    );
    return invoke<void>("screen_sound_start", { id, window, sound });
  },

  /** Encerra a captura de som com esse `id`, se ainda for a atual. */
  screenSoundStop: (id: number) => invoke<void>("screen_sound_stop", { id }),

  /** Abre uma página das Configurações do Windows. */
  windowsSettingsOpen: (page: "relogio" | "microfone") =>
    invoke<void>("windows_settings_open", { page }),

  /** Manda uma mensagem do WebRTC pra um membro, pelo Rust. */
  signalSend: (to: string, payload: string) => invoke<void>("signal_send", { to, payload }),
};
