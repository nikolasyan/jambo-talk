<script lang="ts">
  /**
   * Volume de uma pessoa (0 a 400%) ou do som da tela dela (0 a 200%), só pra
   * você. Abre com o botão direito em cima da pessoa, na barra de canais ou no
   * quadro da chamada, ou em cima da tela compartilhada.
   */
  import { rememberVolume } from "../liveMute";
  import { MAX_LIVE_VOLUME, MAX_VOLUME } from "../rtc/playback";
  import { settings } from "../stores/settings.svelte";
  import type { VolumeKind } from "../stores/volumeMenu.svelte";
  import Icon from "./Icon.svelte";

  type Props = { id: string; name: string; kind: VolumeKind; x: number; y: number; onclose: () => void };
  let { id, name, kind, x, y, onclose }: Props = $props();

  const title = $derived(kind === "tela" ? `Som da tela de ${name}` : `Volume de ${name}`);
  const max = $derived(kind === "tela" ? MAX_LIVE_VOLUME : MAX_VOLUME);

  let root: HTMLDivElement | undefined = $state();
  const percent = $derived(Math.round((kind === "tela" ? settings.liveVolumeOf(id) : settings.volumeOf(id)) * 100));

  // Não deixa o menu sair da janela.
  const left = $derived(Math.min(x, window.innerWidth - 276));
  const top = $derived(Math.min(y, window.innerHeight - 150));

  /** O botão no quadro religa o som da tela nesse volume. */
  function remember() {
    if (kind === "tela") rememberVolume(id, percent / 100);
  }

  function set(value: number) {
    if (kind === "tela") settings.setLiveVolumeOf(id, value / 100);
    else settings.setVolumeOf(id, value / 100);
  }
</script>

<svelte:window
  onmousedown={(e) => root && !root.contains(e.target as Node) && onclose()}
  onkeydown={(e) => e.key === "Escape" && onclose()}
  onblur={onclose}
/>

<div class="menu" role="dialog" aria-label={title} bind:this={root} style:left="{left}px" style:top="{top}px">
  <p class="title">{title}</p>
  <label class="row">
    <Icon name="volume" size={18} />
    <input
      type="range"
      min="0"
      max={max * 100}
      step="5"
      value={percent}
      onfocus={remember}
      onpointerdown={remember}
      oninput={(e) => set(Number(e.currentTarget.value))}
      aria-label={title}
    />
    <span class="value" class:loud={percent > 100}>{percent}%</span>
  </label>
  <div class="actions">
    <button
      onclick={() => {
        remember();
        set(0);
      }}>Silenciar</button
    >
    <button onclick={() => set(100)} disabled={percent === 100}>Voltar pra 100%</button>
  </div>
  <p class="note">Só muda pra você.</p>
</div>

<style>
  .menu {
    position: fixed;
    z-index: 30;
    width: 260px;
    padding: 12px;
    border-radius: 12px;
    background: var(--side);
    border: 1px solid var(--line);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }
  .title {
    margin: 0 0 10px;
    font-weight: 700;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--muted);
  }
  input {
    flex: 1;
    accent-color: var(--jambo);
  }
  .value {
    width: 44px;
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--ink);
  }
  .value.loud {
    color: var(--amber);
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 10px;
  }
  .actions button {
    flex: 1;
    height: 32px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: transparent;
    font-size: 12px;
    font-weight: 600;
  }
  .actions button:disabled {
    opacity: 0.5;
  }
  .note {
    margin: 8px 0 0;
    color: var(--faint);
    font-size: 12px;
  }
</style>
