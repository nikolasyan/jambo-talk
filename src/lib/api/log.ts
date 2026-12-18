/**
 * Manda os avisos e erros do front pro log em arquivo do Rust, pra ficar
 * tudo num lugar só quando alguém mandar o log.
 */
import { invoke } from "@tauri-apps/api/core";

type Level = "info" | "warn" | "error";

function text(value: unknown): string {
  if (value instanceof Error) return `${value.name}: ${value.message}`;
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

function send(level: Level, args: unknown[]): void {
  const message = args.map(text).join(" ");
  // Sem console aqui: um erro ao mandar não pode virar outro log.
  invoke("log_write", { level, message }).catch(() => {});
}

/** Liga o envio. Chamar uma vez, antes de montar as telas. */
export function forwardLogs(): void {
  for (const level of ["info", "warn", "error"] as const) {
    const original = console[level].bind(console);
    console[level] = (...args: unknown[]) => {
      original(...args);
      send(level, args);
    };
  }
  window.addEventListener("error", (e) => {
    send("error", [`${e.message} (${e.filename}:${e.lineno})`]);
  });
  window.addEventListener("unhandledrejection", (e) => {
    send("error", ["promessa rejeitada:", e.reason]);
  });
  // A CSP (tauri.conf.json) barrou algo: no log, pra ajustar se for legítimo.
  document.addEventListener("securitypolicyviolation", (e) => {
    send("warn", [`CSP barrou ${e.blockedURI || "inline"} em ${e.effectiveDirective}`]);
  });
}
