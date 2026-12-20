<script lang="ts">
  import Jambo from "./Jambo.svelte";

  /**
   * A fruta do Jambo com o nome e "TALK" embaixo ou do lado. Com `onfruit`, a
   * fruta vira um botão.
   */
  type Props = { size?: number; stacked?: boolean; onfruit?: () => void; fruitLabel?: string; pressed?: boolean };
  let { size = 24, stacked = false, onfruit, fruitLabel, pressed }: Props = $props();
</script>

{#snippet fruit()}
  <Jambo {size} />
{/snippet}

<div class="brand" class:stacked>
  {#if onfruit}
    <button class="fruit" aria-label={fruitLabel} aria-pressed={pressed} onclick={onfruit}>{@render fruit()}</button>
  {:else}
    {@render fruit()}
  {/if}
  <div class="words">
    <span class="name" style:font-size="{Math.round(size * 0.66)}px">Jambo</span>
    <span class="talk">TALK</span>
  </div>
</div>

<style>
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  /* Parece só o logo; balança ao passar o mouse, pra dar a dica. */
  .fruit {
    display: flex;
    margin: -6px;
    padding: 6px;
    border: 0;
    border-radius: 50%;
    background: transparent;
  }
  .fruit:hover :global(svg) {
    animation: wiggle 0.5s ease-in-out;
  }
  .fruit:active :global(svg) {
    scale: 0.85;
  }
  .fruit :global(svg) {
    transform-origin: 50% 15%;
  }
  @keyframes wiggle {
    25% {
      transform: rotate(-16deg);
    }
    60% {
      transform: rotate(13deg);
    }
    85% {
      transform: rotate(-6deg);
    }
  }
  .words {
    display: flex;
    align-items: baseline;
    gap: 6px;
  }
  .stacked .words {
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
  }
  .name {
    font: 800 16px/1 var(--font-title);
    letter-spacing: -0.03em;
  }
  .talk {
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.16em;
    color: var(--faint);
  }
</style>
