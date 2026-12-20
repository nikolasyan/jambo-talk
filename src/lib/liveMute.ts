/**
 * O volume que o som da tela de cada pessoa tinha antes de você silenciar, pra
 * religar no mesmo lugar. Fica salvo no PC, como o próprio silêncio: o quadro
 * remonta ao expandir e o app pode reabrir com a tela ainda silenciada.
 */
const KEY = "jambo.volumeAntesDoSilencio";

function load(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

/** Chame antes de qualquer coisa que possa zerar o volume. Zero não conta. */
export function rememberVolume(id: string, volume: number): void {
  if (volume > 0) localStorage.setItem(KEY, JSON.stringify({ ...load(), [id]: volume }));
}

/** Volume pra voltar ao religar: o de antes, ou o normal. */
export function volumeBefore(id: string): number {
  return load()[id] || 1;
}
