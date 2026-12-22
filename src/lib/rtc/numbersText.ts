/** Os números de uma conexão em palavras curtas, pros detalhes de Conexões. */
import type { LinkNumbers, VideoIn, VideoOut } from "./metrics";

export type NumberRow = { label: string; text: string };

/** Abaixo disso o som da tela é silêncio, e abaixo do outro, baixo. Em dB, na média. */
const SILENT_DB = -70;
const QUIET_DB = -40;

const PATHS: Record<string, string> = {
  host: "direto, na mesma rede",
  srflx: "direto, pela internet",
  prflx: "direto, pela internet",
  relay: "por servidor",
};
const LIMITS: Record<string, string> = {
  cpu: "qualidade reduzida: processador no limite",
  bandwidth: "qualidade reduzida: internet no limite",
  other: "qualidade reduzida",
};

const decimal = (v: number) => String(v).replace(".", ",");
const join = (parts: (string | null)[]) => parts.filter(Boolean).join(" · ");

function rate(kbps: number): string {
  return kbps < 1000 ? `${kbps} kbps` : `${decimal(Math.round(kbps / 100) / 10)} Mbps`;
}

const volume = (db: number) => (db <= SILENT_DB ? "em silêncio" : `volume de ${db} dB`);

const picture = (v: VideoIn | VideoOut) =>
  join([
    v.size?.replace("x", " × ") ?? null,
    v.fps === null ? null : `${Math.round(v.fps)} quadros/s`,
    v.kbps === null ? null : rate(v.kbps),
  ]);

export function describeNumbers(n: LinkNumbers): NumberRow[] {
  if (n.state !== "connected") return [];
  const rows: NumberRow[] = [
    {
      label: "Conexão",
      text: join([
        n.path && (PATHS[n.path] ?? null),
        n.downKbps === null ? null : `recebe ${rate(n.downKbps)}`,
        n.upKbps === null ? null : `envia ${rate(n.upKbps)}`,
      ]),
    },
    {
      label: "Voz",
      text: join([
        n.voiceDb === null ? null : volume(n.voiceDb),
        n.jitterMs === null ? null : `variação de ${n.jitterMs} ms`,
      ]),
    },
  ];
  for (const v of n.in) {
    rows.push({
      label: v.what === "screen" ? "Tela que chega" : "Câmera que chega",
      text: join([picture(v), v.freezes ? `travou ${decimal(v.frozenSecs)} s` : null]),
    });
  }
  if (n.screenDb !== null) {
    // Só aqui dá pra dizer "baixo": na voz, as pausas da fala derrubam a média.
    const quiet = n.screenDb > SILENT_DB && n.screenDb < QUIET_DB;
    rows.push({ label: "Som da tela", text: join([volume(n.screenDb), quiet ? "já chega baixo" : null]) });
  }
  for (const v of n.out) {
    rows.push({
      label: v.what === "screen" ? "Sua tela" : "Sua câmera",
      text: join([picture(v), (v.limitedBy && LIMITS[v.limitedBy]) ?? null]),
    });
  }
  return rows.filter((r) => r.text);
}
