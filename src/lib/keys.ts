/** Teclas do "apertar pra falar": do teclado ou do mouse pro atalho e pro nome. */

const MODIFIER_CODES = new Set([
  "ShiftLeft",
  "ShiftRight",
  "ControlLeft",
  "ControlRight",
  "AltLeft",
  "AltRight",
  "MetaLeft",
  "MetaRight",
]);

/**
 * Monta o atalho a partir da tecla apertada, no formato que o Tauri aceita
 * (`Shift+KeyV`, `F8`). Devolve `null` se só um modificador foi apertado.
 */
export function shortcutFrom(event: KeyboardEvent): string | null {
  if (MODIFIER_CODES.has(event.code) || !event.code) return null;
  const parts: string[] = [];
  if (event.ctrlKey) parts.push("Control");
  if (event.altKey) parts.push("Alt");
  if (event.shiftKey) parts.push("Shift");
  if (event.metaKey) parts.push("Super");
  parts.push(event.code);
  return parts.join("+");
}

/** Botão lateral do mouse: `event.button` 3 é o de trás (Mouse 4), 4 é o da frente (Mouse 5). */
export function shortcutFromMouse(event: MouseEvent): string | null {
  if (event.button === 3) return "Mouse4";
  if (event.button === 4) return "Mouse5";
  return null;
}

const NAMES: Record<string, string> = {
  Mouse4: "Mouse 4 (lateral de trás)",
  Mouse5: "Mouse 5 (lateral da frente)",
  Control: "Ctrl",
  Super: "Win",
  Space: "Espaço",
  Backquote: "`",
  CapsLock: "Caps Lock",
  Tab: "Tab",
  Backslash: "\\",
  BracketLeft: "[",
  BracketRight: "]",
  Minus: "-",
  Equal: "=",
  Semicolon: "Ç",
  Quote: "~",
  Comma: ",",
  Period: ".",
  Slash: ";",
};

/** Nome curto pra mostrar: `Shift+KeyV` vira "Shift + V". */
export function shortcutLabel(shortcut: string): string {
  return shortcut
    .split("+")
    .map((part) => {
      if (NAMES[part]) return NAMES[part];
      if (part.startsWith("Key")) return part.slice(3);
      if (part.startsWith("Digit")) return part.slice(5);
      if (part.startsWith("Numpad")) return `Num ${part.slice(6)}`;
      if (part.startsWith("Arrow")) return `Seta ${part.slice(5)}`;
      return part;
    })
    .join(" + ");
}
