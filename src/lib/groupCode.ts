/**
 * Código do grupo: quem cria o grupo gera um aqui e manda pra galera.
 *
 * 16 letras de um alfabeto sem letras parecidas (sem 0/O, 1/I/L), em blocos
 * de 4: 80 bits de sorte, impossível de adivinhar.
 */
const ALPHABET = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";

export function newGroupCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  const chars = [...bytes].map((b) => ALPHABET[b % ALPHABET.length]);
  const blocks = [0, 4, 8, 12].map((i) => chars.slice(i, i + 4).join(""));
  return `jambo-${blocks.join("-")}`;
}

/** Mínimo aceito pelo núcleo (`MIN_GROUP_CODE_CHARS`). */
export const MIN_GROUP_CODE = 12;
