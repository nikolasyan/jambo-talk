/**
 * Tecla do "apertar pra falar": uma tecla do teclado ou um botão lateral do
 * mouse. Vale mesmo com outro app (um jogo, por exemplo) na frente.
 *
 * Teclado: atalho global do plugin do Tauri. A tecla fica reservada pro
 * Jambo Talk enquanto estiver registrada, então só existe enquanto você está
 * num canal com o modo ligado.
 *
 * Mouse ("Mouse4" ou "Mouse5"): um gancho do Windows no Rust (`mouse.rs`)
 * que só observa, então o clique continua chegando no jogo.
 */
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { register, unregister } from "@tauri-apps/plugin-global-shortcut";

/** Botões laterais aceitos: o de trás (4) e o da frente (5). */
const MOUSE: Record<string, number> = { Mouse4: 4, Mouse5: 5 };

async function holdMouse(button: number, onChange: (down: boolean) => void) {
  const unlisten = await listen<boolean>("ptt_mouse", (e) => onChange(e.payload));
  try {
    await invoke("ptt_mouse_start", { button });
  } catch (e) {
    unlisten();
    throw e;
  }
  return async () => {
    unlisten();
    await invoke("ptt_mouse_stop");
  };
}

async function holdKey(accelerator: string, onChange: (down: boolean) => void) {
  await register(accelerator, (event) => onChange(event.state === "Pressed"));
  return () => unregister(accelerator);
}

export const shortcut = {
  /**
   * Fica de olho numa tecla que se segura: `F8`, `Shift+KeyV` (o formato do
   * `KeyboardEvent.code`) ou `Mouse4`/`Mouse5`. Devolve a função que solta.
   */
  hold: (key: string, onChange: (down: boolean) => void): Promise<() => Promise<void>> =>
    key in MOUSE ? holdMouse(MOUSE[key], onChange) : holdKey(key, onChange),
};
