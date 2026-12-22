/**
 * Saída de som escolhida: conferir, testar e tocar os avisos do canal.
 *
 * Os sons daqui saem pelo Rust (`sound.rs`): durante a chamada, o Windows filtra
 * o som da tela como conversa e apaga notas musicais (ADR 0013).
 */
import { alerts } from "../alerts.svelte";
import { commands, type TouchSound } from "../api";
import { within } from "./media";

type Sink = HTMLAudioElement & { setSinkId(id: string): Promise<void> };

/** Quanto esperar a lista de aparelhos. */
const LIST_WAIT_MS = 1_000;

/**
 * O máximo que um aviso do canal segura quem espera por ele. Um aviso normal
 * leva menos de 1 s; isto é pra uma saída de som lenta ou travada.
 */
export const CHIME_WAIT_MS = 3_000;

/** Dá erro se a saída escolhida não existe mais. `null` é a padrão do Windows. */
export async function checkSpeaker(deviceId: string | null): Promise<void> {
  await (new Audio() as Sink).setSinkId(deviceId ?? "");
}

/** Toca três notinhas na saída escolhida. Termina quando o som acaba, e dá erro
 * se ela não tocar. */
export async function playTestSound(deviceId: string | null): Promise<void> {
  const name = await speakerName(deviceId);
  if (name === undefined) throw new Error("a saída escolhida não está na lista");
  if (!(await commands.soundPlay("teste", name))) throw new Error("a saída de som está muda");
}

/** O último aviso pedido. O Rust corta o anterior quando chega um novo. */
let newest: Promise<void> = Promise.resolve();

/**
 * Aviso de que alguém entrou ou saiu do canal. Nunca dá erro: aviso que falha
 * só vai pro log. Termina quando não há mais aviso nenhum tocando, pra quem for
 * mexer no microfone não atropelar o que veio depois.
 */
export async function playChannelSound(deviceId: string | null, which: "entrou" | "saiu"): Promise<void> {
  newest = chime(deviceId, which);
  let last: Promise<void>;
  do {
    last = newest;
    await last;
  } while (last !== newest);
}

/** Som curto de resposta a um clique. Ninguém espera por ele. */
export async function playTouch(deviceId: string | null, which: TouchSound): Promise<void> {
  try {
    await commands.soundPlay(which, (await speakerName(deviceId)) ?? null);
  } catch (e) {
    console.warn("[som] interação", which, e);
    alerts.show("sounds");
  }
}

async function chime(deviceId: string | null, which: "entrou" | "saiu"): Promise<void> {
  try {
    const heard = await commands.soundPlay(which, (await speakerName(deviceId)) ?? null);
    console.info(`[som] aviso ${heard ? "ouvido na saída" : "cortado ou mudo"}: ${which}`);
  } catch (e) {
    console.warn("[som] aviso do canal", which, e);
    alerts.show("sounds");
  }
}

/** O Rust não conhece os ids do navegador, só o nome do aparelho: `null` é a
 * saída padrão, `undefined` é que ela não está mais na lista. */
async function speakerName(deviceId: string | null): Promise<string | null | undefined> {
  if (!deviceId || deviceId === "default") return null;
  try {
    const all = await within(navigator.mediaDevices.enumerateDevices(), LIST_WAIT_MS);
    return all.find((d) => d.kind === "audiooutput" && d.deviceId === deviceId)?.label || undefined;
  } catch {
    return undefined;
  }
}
