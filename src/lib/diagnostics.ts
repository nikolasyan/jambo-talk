/**
 * "Exportar diagnóstico": a parte do resumo que só o front sabe. O Rust junta com
 * os logs, esconde IPs e o código do grupo e grava o arquivo (ADR 0014).
 */
import { commands } from "./api";
import { call } from "./stores/call.svelte";
import { group } from "./stores/group.svelte";
import { settings } from "./stores/settings.svelte";

const names = (list: MediaDeviceInfo[], chosen: string | null) =>
  list.map((d) => `  ${d.deviceId === chosen ? "*" : "-"} ${d.label || "(sem nome: falta permissão)"}`).join("\n") ||
  "  (nenhum)";

export async function exportDiagnostics(): Promise<string> {
  await settings.refresh();
  const { mics, speakers, cams } = settings.devices;
  // Os volumes são por pessoa e os ids de aparelho não dizem nada a ninguém.
  const { volumes: _, liveVolumes: __, micId, speakerId, camId, ...prefs } = settings.snapshot();
  const details = [
    `Feito em: ${new Date().toISOString()}`,
    `Navegador: ${navigator.userAgent}`,
    `Núcleos do processador: ${navigator.hardwareConcurrency}`,
    "",
    `Na chamada: ${call.channel ? "sim" : "não"}`,
    `Microfone em uso: ${call.micInUse || "nenhum"}`,
    `Saída escolhida está conectada: ${settings.speakerMissing ? "não, usando a padrão" : "sim"}`,
    "",
    "* marca o escolhido em Ajustes. Sem marca, é o padrão do Windows.",
    `Microfones:\n${names(mics, micId)}`,
    `Saídas de som:\n${names(speakers, speakerId)}`,
    `Câmeras:\n${names(cams, camId)}`,
    "",
    `Ajustes: ${JSON.stringify(prefs, null, 2)}`,
    `Conexão: ${JSON.stringify(group.report, null, 2)}`,
  ].join("\n");
  return commands.diagnosticsExport(details);
}
