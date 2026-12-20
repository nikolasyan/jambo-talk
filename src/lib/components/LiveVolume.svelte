<script lang="ts">
  /**
   * Volume do som da tela de alguém, no canto do quadro. O botão silencia e
   * volta ao volume de antes; a barra aparece ao passar o mouse. Só muda pra você.
   */
  import { rememberVolume, volumeBefore } from "../liveMute";
  import { MAX_LIVE_VOLUME } from "../rtc/playback";
  import { settings } from "../stores/settings.svelte";
  import Icon from "./Icon.svelte";

  let { id, name, compact = false }: { id: string; name: string; compact?: boolean } = $props();

  const volume = $derived(settings.liveVolumeOf(id));
  const percent = $derived(Math.round(volume * 100));

  function toggle() {
    if (volume > 0) {
      rememberVolume(id, volume);
      settings.setLiveVolumeOf(id, 0);
    } else {
      settings.setLiveVolumeOf(id, volumeBefore(id));
    }
  }
</script>

<div class="volume" class:compact class:silent={volume === 0}>
  <button
    onclick={toggle}
    aria-label={volume > 0 ? `Silenciar a tela de ${name}` : `Ligar o som da tela de ${name}`}
    title={volume > 0 ? "Silenciar a tela" : "Ligar o som da tela"}
  >
    <Icon name={volume > 0 ? "volume" : "volume-off"} size={18} />
  </button>
  {#if !compact}
    <div class="slider">
      <input
        type="range"
        min="0"
        max={MAX_LIVE_VOLUME * 100}
        step="5"
        value={percent}
        onfocus={() => rememberVolume(id, volume)}
        onpointerdown={() => rememberVolume(id, volume)}
        oninput={(e) => settings.setLiveVolumeOf(id, Number(e.currentTarget.value) / 100)}
        aria-label={`Volume da tela de ${name}`}
      />
      <span>{percent}%</span>
    </div>
  {/if}
</div>

<style>
  .volume {
    display: flex;
    align-items: center;
    border-radius: 99px;
    background: var(--bg);
    color: var(--ink-soft);
  }
  .silent {
    color: var(--pink-soft);
  }
  button {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
    color: inherit;
  }
  .compact button {
    width: 26px;
    height: 26px;
  }
  .slider {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 0;
    overflow: hidden;
    transition: width 0.15s;
  }
  .volume:hover .slider,
  .volume:focus-within .slider {
    width: 158px;
  }
  input {
    flex: 0 0 96px;
    width: 96px;
    accent-color: var(--jambo);
  }
  span {
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
</style>
