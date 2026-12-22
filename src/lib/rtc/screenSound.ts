/**
 * O som da tela capturado pelo Rust, como uma trilha pro WebRTC.
 *
 * O caminho é: Rust → canal do Tauri → fila no AudioWorklet → trilha. Nada aqui
 * toca neste PC.
 */
import { commands } from "../api";
import { RATE } from "./soundQueue";
// `?worker&url` compila o TypeScript e gera um arquivo de verdade: um `data:` a CSP barra.
import worklet from "./soundWorklet.ts?worker&url";

/** Quanto o áudio do navegador pode ficar parado antes de contar como perdido. */
const STUCK_MS = 3_000;

export type ScreenSound = { track: MediaStreamTrack; close: () => void };

/** Cresce a cada captura: um pedido atrasado não derruba a seguinte. Começa na hora de
 * agora porque o Rust lembra do último número mesmo se a página recarregar. */
let lastId = Date.now();

/**
 * Abre o som de uma janela (pelo número dela no Windows) ou, com `null`, o do PC
 * inteiro menos o do Jambo Talk. Falha se este PC não souber, sem deixar nada aberto. Se
 * a captura cair depois, a trilha dispara `ended`.
 */
export async function openScreenSound(hwnd: number | null): Promise<ScreenSound> {
  const id = ++lastId;
  // Sem `sinkId: { type: "none" }`: com ele o relógio do Chromium anda aos trancos, e quem
  // assiste ouve falhas (medido no Edge em 22/12/2026). Nada é ligado na saída deste.
  const ctx = new AudioContext({ sampleRate: RATE });
  let track: MediaStreamTrack | undefined;
  let closed = false;
  let stuck: ReturnType<typeof setTimeout> | undefined;
  const close = () => {
    if (closed) return;
    closed = true;
    clearTimeout(stuck);
    track?.stop();
    void ctx.close();
    commands.screenSoundStop(id).catch((e) => console.warn("[tela] parar o som", e));
  };
  /** O som parou por conta própria: quem usa a trilha fica sabendo. */
  const die = (why: string) => {
    if (closed) return;
    console.warn("[tela] o som parou:", why);
    close();
    // Parar por conta própria não dispara o evento.
    track?.dispatchEvent(new Event("ended"));
  };
  // Sem isto, um aparelho de som que falha deixaria a trilha viva e muda.
  ctx.onstatechange = () => {
    clearTimeout(stuck);
    if (closed || ctx.state === "running") return;
    void ctx.resume().catch(() => {}); // Se não voltar, o prazo abaixo resolve.
    stuck = setTimeout(() => die(`o áudio ficou em "${ctx.state}"`), STUCK_MS);
  };
  try {
    void ctx.resume();
    await ctx.audioWorklet.addModule(worklet);
    const player = new AudioWorkletNode(ctx, "som-do-rust", { numberOfInputs: 0, outputChannelCount: [2] });
    const out = new MediaStreamAudioDestinationNode(ctx, { channelCount: 2 });
    player.connect(out);
    track = out.stream.getAudioTracks()[0];
    await commands.screenSoundStart(id, hwnd, (pcm) => {
      if (closed) return;
      if (pcm.byteLength > 0) player.port.postMessage(pcm, [pcm]);
      else die("a captura caiu");
    });
    return { track, close };
  } catch (e) {
    close();
    throw e;
  }
}
