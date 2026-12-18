<script lang="ts">
  /** Toca o áudio de uma pessoa. Fica escondido. */
  let { stream, muted }: { stream: MediaStream; muted: boolean } = $props();

  let el: HTMLAudioElement | undefined = $state();

  $effect(() => {
    if (el && el.srcObject !== stream) el.srcObject = stream;
  });
</script>

<audio bind:this={el} autoplay {muted}></audio>
