<script lang="ts">
  /**
   * Setinha ao lado do botão de câmera ou de tela: abre a lista de qualidades.
   * Dá pra trocar antes de ligar ou no meio, sem cortar o vídeo.
   */
  import { QUALITIES, type Quality, type VideoPreset } from "../rtc/media";
  import Icon from "./Icon.svelte";

  type Props = {
    label: string;
    presets: Record<Quality, VideoPreset>;
    value: Quality;
    /** Quando o app baixou a qualidade sozinho (mais de 3 câmeras). */
    inUse?: Quality;
    onpick: (quality: Quality) => void;
  };
  let { label, presets, value, inUse, onpick }: Props = $props();

  let open = $state(false);
  let root: HTMLDivElement | undefined = $state();

  function pick(q: Quality) {
    open = false;
    onpick(q);
  }
</script>

<svelte:window
  onclick={(e) => open && root && !root.contains(e.target as Node) && (open = false)}
  onkeydown={(e) => open && e.key === "Escape" && (open = false)}
/>

<div class="wrap" bind:this={root}>
  <button
    class="caret"
    aria-label={`Qualidade da ${label}`}
    aria-haspopup="menu"
    aria-expanded={open}
    title={`Qualidade da ${label}`}
    onclick={() => (open = !open)}
  >
    <Icon name="chevron-up" size={16} />
  </button>
  {#if open}
    <div class="menu" role="menu" aria-label={`Qualidade da ${label}`}>
      <p class="title">Qualidade da {label}</p>
      {#each QUALITIES as q (q)}
        <button role="menuitemradio" aria-checked={q === value} class:on={q === value} onclick={() => pick(q)}>
          <span class="check">{#if q === value}<Icon name="check" size={14} />{/if}</span>
          <span class="text">
            <strong>{presets[q].label}</strong>
            <small>{presets[q].hint}</small>
          </span>
        </button>
      {/each}
      {#if inUse && inUse !== value}
        <p class="note">Com mais de 3 câmeras no canal, a sua está em {presets[inUse].label.toLowerCase()}.</p>
      {/if}
    </div>
  {/if}
</div>

<style>
  .wrap {
    position: relative;
    display: flex;
  }
  .caret {
    width: 30px;
    height: 52px;
    padding: 0;
    border: 0;
    border-left: 1px solid var(--bg);
    border-radius: 0 12px 12px 0;
    background: var(--raised);
    color: var(--ink-soft);
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .caret:hover,
  .caret[aria-expanded="true"] {
    background: var(--selected);
    color: var(--ink);
  }
  .caret :global(svg) {
    flex-shrink: 0;
    transition: transform 0.12s;
  }
  .caret[aria-expanded="true"] :global(svg) {
    transform: rotate(180deg);
  }
  .menu {
    position: absolute;
    bottom: calc(100% + 8px);
    left: 50%;
    transform: translateX(-50%);
    z-index: 10;
    width: 260px;
    padding: 8px;
    border-radius: 12px;
    background: var(--side);
    border: 1px solid var(--line);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
  }
  .title {
    margin: 4px 8px 8px;
    color: var(--faint);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .menu button {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    text-align: left;
  }
  .menu button:hover,
  .menu button.on {
    background: var(--raised);
  }
  .check {
    width: 16px;
    color: var(--leaf);
    display: flex;
  }
  .text {
    display: flex;
    flex-direction: column;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .note {
    margin: 8px;
    color: var(--amber);
    font-size: 12px;
  }
</style>
