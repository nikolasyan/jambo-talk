<script lang="ts">
  /**
   * Toca a voz de uma pessoa, ou o som da tela dela, no volume escolhido e na
   * saída de som escolhida. Fica escondido.
   */
  import { createPlayback, routeTo, type Playback } from "../rtc/playback";

  let {
    stream,
    muted,
    volume = 1,
    sinkId = null,
  }: { stream: MediaStream; muted: boolean; volume?: number; sinkId?: string | null } = $props();

  let raw: HTMLAudioElement | undefined = $state();
  let out: HTMLAudioElement | undefined = $state();
  let playback = $state.raw<Playback | null>(null);

  $effect(() => {
    const p = createPlayback(stream);
    playback = p;
    return () => p.close();
  });

  $effect(() => {
    playback?.setVolume(volume);
  });

  // Antes de tocar: o mudo também vai pra saída escolhida, senão o cancelamento de
  // eco escuta o aparelho errado (`playback.ts`).
  $effect(() => {
    if (raw) void routeTo(raw, sinkId);
    if (out) void routeTo(out, sinkId);
  });

  $effect(() => {
    // O original só fica tocando (mudo) pro Chromium entregar o áudio.
    if (raw && raw.srcObject !== stream) raw.srcObject = stream;
    if (out && playback && out.srcObject !== playback.stream) out.srcObject = playback.stream;
  });
</script>

<audio bind:this={raw} autoplay muted></audio>
<audio bind:this={out} autoplay {muted}></audio>
