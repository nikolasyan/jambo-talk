<script lang="ts">
  /** Mostra um vídeo (câmera ou tela). O próprio vídeo fica sem som. */
  let {
    stream,
    mirror = false,
    fit = "cover",
  }: { stream: MediaStream; mirror?: boolean; fit?: "cover" | "contain" } = $props();

  let el: HTMLVideoElement | undefined = $state();

  $effect(() => {
    if (el && el.srcObject !== stream) el.srcObject = stream;
  });
</script>

<video bind:this={el} autoplay playsinline muted class:mirror style:object-fit={fit}></video>

<style>
  video {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    border-radius: inherit;
    background: #000;
  }
  .mirror {
    transform: scaleX(-1);
  }
</style>
