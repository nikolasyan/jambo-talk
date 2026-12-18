<script lang="ts">
  /**
   * Fundo animado que segue o mouse, se estiver ligado em Ajustes. Desligado,
   * fica só o fundo escuro, sem animação nenhuma.
   */
  import { settings } from "../stores/settings.svelte";
  import NoiseCanvas from "./NoiseCanvas.svelte";
</script>

{#if settings.animatedBackground}<NoiseCanvas />{/if}
