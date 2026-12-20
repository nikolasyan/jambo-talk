<script lang="ts">
  /**
   * Toca a voz de uma pessoa, ou o som da tela dela, no volume escolhido e na
   * saída de som escolhida. Fica escondido.
   */
  import { createPlayback, type Playback } from "../rtc/playback";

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

  $effect(() => {
    // O original só fica tocando (mudo) pro Chromium entregar o áudio.
    if (raw && raw.srcObject !== stream) raw.srcObject = stream;
    if (out && playback && out.srcObject !== playback.stream) out.srcObject = playback.stream;
  });

  $effect(() => {
    // `setSinkId` troca a saída (fone, caixa de som). "" é a padrão do Windows.
    const target = sinkId ?? "";
    if (out && "setSinkId" in out && (out as HTMLAudioElement & { sinkId: string }).sinkId !== target) {
      (out as HTMLAudioElement & { setSinkId(id: string): Promise<void> })
        .setSinkId(target)
        .catch((e) => console.warn("[audio] saída", e));
    }
  });
</script>

<audio bind:this={raw} autoplay muted></audio>
<audio bind:this={out} autoplay {muted}></audio>
