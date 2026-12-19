<script lang="ts">
  /**
   * Carregamento do Jambo: a Terra girando e um jambo em órbita, em 3D.
   *
   * Tudo em CSS 3D, sem imagem nem WebGL:
   * - a Terra é um disco com os continentes correndo de lado por dentro (dá a
   *   ilusão de esfera girando), com luz e sombra por cima;
   * - a órbita é um plano inclinado (`rotateX`) que gira; o jambo anda na
   *   borda dele e passa na frente e por trás da Terra, porque os dois estão
   *   no mesmo espaço 3D;
   * - o jambo gira ao contrário da órbita, pra ficar sempre de frente.
   *
   * Com a "Animação de carregamento" desligada em Ajustes, vira a rodinha
   * simples. Com "reduzir animações" ligado no Windows, fica parado.
   *
   * Surpresa: clicar na Terra chama um meteoro, que faz ela em pedaços. Os
   * cacos somem aos poucos e a animação recomeça.
   */
  import { IMPACT, SHARDS } from "../shards";
  import { settings } from "../stores/settings.svelte";
  import Jambo from "./Jambo.svelte";

  let { size = 72, label = "" }: { size?: number; label?: string } = $props();

  /** Do clique até a Terra voltar. Os tempos de cada parte estão no CSS. */
  const BOOM_MS = 3200;

  /** "volta": a Terra já explodiu uma vez e reaparece aos poucos. */
  let phase = $state<"normal" | "explode" | "volta">("normal");

  function strike(event: MouseEvent) {
    // O carregamento fica dentro do quadro da pessoa, que também é clicável.
    event.stopPropagation();
    if (phase === "explode" || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    phase = "explode";
  }

  $effect(() => {
    if (phase !== "explode") return;
    const timer = window.setTimeout(() => (phase = "volta"), BOOM_MS);
    return () => window.clearTimeout(timer);
  });
</script>

{#snippet map()}
  <svg viewBox="0 0 200 100">
    <path
      d="M14 30c8-10 24-12 30-4 5 7-2 12 4 18 6 7 3 16-6 18-10 2-14-6-22-6-9 0-14-8-11-16 1-4 2-7 5-10Z"
    />
    <path d="M34 66c7-3 14 1 15 8 1 8-4 17-11 18-6 1-9-6-8-12 0-6 0-12 4-14Z" />
    <path
      d="M86 22c10-6 26-6 34 2 6 6 2 12 8 16 7 5 4 14-4 16-9 2-12 10-20 10-9 0-12-8-18-12-7-5-9-13-5-20 1-5 2-9 5-12Z"
    />
    <path d="M104 72c6-2 12 2 12 8 0 7-6 12-12 11-5-1-6-6-5-11 0-4 1-7 5-8Z" />
    <path
      d="M146 28c8-6 22-7 30 0 7 6 4 14 10 20 5 6 0 13-8 13-9 0-13 7-22 5-8-2-10-9-14-14-5-6-4-17 4-24Z"
    />
    <path d="M170 74c5-2 11 1 11 6 0 6-6 9-11 8-4-1-5-5-4-9 0-3 1-4 4-5Z" />
  </svg>
{/snippet}

<div class="loader" role="status" aria-live="polite">
  {#if settings.fancyLoader}
    <div
      class="scene"
      class:boom={phase === "explode"}
      class:reborn={phase === "volta"}
      style:--s="{size}px"
      style:--hit-x="{IMPACT.x}%"
      style:--hit-y="{IMPACT.y}%"
      aria-hidden="true"
    >
      <!-- É uma surpresa, não um controle: sem teclado nem leitor de tela. -->
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="globe" onclick={strike}>
        <div class="land">
          {#each [0, 1] as copy (copy)}{@render map()}{/each}
        </div>
        <div class="shade"></div>
      </div>

      {#if phase === "explode"}
        <div class="blast">
          {#each SHARDS as s, i (i)}
            <div
              class="shard"
              style:clip-path={s.clip}
              style:--x="calc(var(--s) * {s.x.toFixed(2)})"
              style:--y="calc(var(--s) * {s.y.toFixed(2)})"
              style:--spin="{s.spin}deg"
            >
              <div class="land still">{@render map()}</div>
              <div class="shade"></div>
            </div>
          {/each}
          <span class="flash"></span>
          <span class="wave"></span>
          <span class="meteor"></span>
        </div>
      {/if}

      <div class="orbit">
        <div class="ring"></div>
        <div class="moon">
          <Jambo />
        </div>
      </div>
    </div>
  {:else}
    <span class="spin" aria-hidden="true"></span>
  {/if}
  {#if label}<span class="label">{label}</span>{/if}
</div>

<style>
  .loader {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
  }
  .label {
    color: var(--muted);
    font-size: 13px;
    font-weight: 600;
  }

  /* Espaço 3D: Terra e órbita juntos, pra um esconder o outro. */
  .scene {
    --orbit-tilt: 72deg;
    --turn: 3.2s;
    position: relative;
    width: calc(var(--s) * 2);
    height: calc(var(--s) * 1.5);
    perspective: calc(var(--s) * 8);
    transform-style: preserve-3d;
  }

  .globe {
    position: absolute;
    left: 50%;
    top: 50%;
    width: var(--s);
    height: var(--s);
    margin: calc(var(--s) / -2) 0 0 calc(var(--s) / -2);
    border-radius: 50%;
    overflow: hidden;
    background: radial-gradient(circle at 35% 30%, #3f8fd6, #1d4f8f 60%, #0d2547);
    box-shadow:
      0 0 calc(var(--s) * 0.25) rgba(79, 143, 214, 0.35),
      inset 0 0 calc(var(--s) * 0.08) rgba(255, 255, 255, 0.25);
    transform: translateZ(0);
  }
  /* Duas cópias do mapa (cada uma 2× a largura da Terra, como um mapa-múndi)
     lado a lado correndo pra esquerda: gira sem emenda e sem esticar. */
  .land {
    position: absolute;
    inset: 0;
    width: 400%;
    display: flex;
    animation: spin-land calc(var(--turn) * 3) linear infinite;
  }
  .land svg {
    width: 50%;
    height: 100%;
    fill: #4fd98e;
    opacity: 0.85;
  }
  /* Luz de cima à esquerda e sombra na borda: parece esfera. */
  .shade {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    background:
      radial-gradient(circle at 32% 28%, rgba(255, 255, 255, 0.35), transparent 38%),
      radial-gradient(circle at 50% 50%, transparent 52%, rgba(6, 3, 5, 0.75) 100%);
  }

  /* ——— O meteoro ———
     0 s: ele vem de cima à direita. 0,55 s: bate, a Terra some e os cacos
     voam. Até 2,9 s: eles ficam transparentes. 3,2 s: a Terra volta. */
  .scene {
    --hit: 0.55s;
  }
  .boom .globe {
    animation: vanish 1ms linear var(--hit) forwards;
  }
  .boom .ring,
  .boom .moon :global(svg) {
    animation: lost 1.3s ease-in var(--hit) forwards;
  }
  .reborn .globe,
  .reborn .ring,
  .reborn .moon :global(svg) {
    animation: appear 0.7s ease-out;
  }
  .blast {
    position: absolute;
    left: 50%;
    top: 50%;
    width: var(--s);
    height: var(--s);
    margin: calc(var(--s) / -2) 0 0 calc(var(--s) / -2);
    pointer-events: none;
  }
  .shard {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    overflow: hidden;
    background: radial-gradient(circle at 35% 30%, #3f8fd6, #1d4f8f 60%, #0d2547);
    transform-origin: var(--hit-x) var(--hit-y);
    opacity: 0;
    animation: fly 2.35s cubic-bezier(0.12, 0.7, 0.3, 1) var(--hit) forwards;
  }
  .land.still {
    animation: none;
  }
  .meteor,
  .flash,
  .wave {
    position: absolute;
    left: var(--hit-x);
    top: var(--hit-y);
    border-radius: 50%;
  }
  .meteor {
    width: calc(var(--s) * 0.2);
    height: calc(var(--s) * 0.2);
    margin: calc(var(--s) * -0.1);
    background: radial-gradient(circle at 40% 60%, #ffe3a8, #ff9b42 45%, #8a3a1a);
    box-shadow: 0 0 calc(var(--s) * 0.16) #ff9b42;
    animation: fall var(--hit) cubic-bezier(0.5, 0, 0.9, 0.6) both;
  }
  /* Rastro, pro lado de onde ele veio. */
  .meteor::after {
    content: "";
    position: absolute;
    left: 50%;
    top: 50%;
    width: calc(var(--s) * 0.85);
    height: calc(var(--s) * 0.15);
    margin-top: calc(var(--s) * -0.075);
    border-radius: 99px;
    background: linear-gradient(90deg, rgba(255, 170, 80, 0.9), transparent);
    transform-origin: 0 50%;
    transform: rotate(-38deg);
    z-index: -1;
  }
  .flash {
    width: calc(var(--s) * 1.5);
    height: calc(var(--s) * 1.5);
    margin: calc(var(--s) * -0.75);
    background: radial-gradient(circle, #fff, #ffd27a 30%, rgba(255, 110, 50, 0.6) 52%, transparent 70%);
    opacity: 0;
    animation: flash 0.5s ease-out var(--hit);
  }
  .wave {
    width: var(--s);
    height: var(--s);
    margin: calc(var(--s) / -2);
    border: 2px solid #ffd27a;
    opacity: 0;
    animation: wave 0.8s ease-out var(--hit);
  }
  @keyframes vanish {
    to {
      visibility: hidden;
    }
  }
  @keyframes lost {
    to {
      opacity: 0;
      transform: rotate(260deg) scale(0.4);
    }
  }
  @keyframes appear {
    from {
      opacity: 0;
    }
  }
  @keyframes fall {
    from {
      transform: translate(calc(var(--s) * 1.9), calc(var(--s) * -1.48)) scale(0.6);
    }
    99% {
      opacity: 1;
    }
    to {
      opacity: 0;
    }
  }
  @keyframes flash {
    from {
      opacity: 1;
      transform: scale(0.3);
    }
    to {
      opacity: 0;
      transform: scale(1.5);
    }
  }
  @keyframes wave {
    from {
      opacity: 0.9;
      transform: scale(0.3);
    }
    to {
      opacity: 0;
      transform: scale(2.3);
    }
  }
  @keyframes fly {
    from {
      opacity: 1;
    }
    35% {
      opacity: 1;
      /* Só o sumiço é por igual: o voo segue freando. */
      animation-timing-function: linear;
    }
    to {
      opacity: 0;
      transform: translate(var(--x), var(--y)) rotate(var(--spin)) scale(0.8);
    }
  }

  .orbit {
    /* O clique no jambo ou na órbita passa pra Terra. */
    pointer-events: none;
    position: absolute;
    left: 50%;
    top: 50%;
    width: calc(var(--s) * 1.7);
    height: calc(var(--s) * 1.7);
    margin: calc(var(--s) * -0.85) 0 0 calc(var(--s) * -0.85);
    transform-style: preserve-3d;
    animation: spin-orbit var(--turn) linear infinite;
  }
  .ring {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    border: 1px dashed rgba(255, 155, 168, 0.35);
  }
  .moon {
    position: absolute;
    left: 50%;
    top: 0;
    width: calc(var(--s) * 0.42);
    height: calc(var(--s) * 0.42);
    margin: calc(var(--s) * -0.21) 0 0 calc(var(--s) * -0.21);
    animation: face-camera var(--turn) linear infinite;
  }
  .moon :global(svg) {
    width: 100%;
    height: 100%;
    filter: drop-shadow(0 2px 4px rgba(0, 0, 0, 0.5));
  }

  @keyframes spin-land {
    to {
      transform: translateX(-50%);
    }
  }
  @keyframes spin-orbit {
    from {
      transform: rotateX(var(--orbit-tilt)) rotateZ(0deg);
    }
    to {
      transform: rotateX(var(--orbit-tilt)) rotateZ(360deg);
    }
  }
  /* Desfaz o giro e a inclinação da órbita: o jambo fica de pé, de frente. */
  @keyframes face-camera {
    from {
      transform: rotateZ(0deg) rotateX(calc(var(--orbit-tilt) * -1));
    }
    to {
      transform: rotateZ(-360deg) rotateX(calc(var(--orbit-tilt) * -1));
    }
  }

  .spin {
    width: 22px;
    height: 22px;
    border-radius: 50%;
    border: 3px solid var(--faint);
    border-top-color: transparent;
    animation: spin-simple 0.9s linear infinite;
  }
  @keyframes spin-simple {
    to {
      transform: rotate(360deg);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .land,
    .orbit,
    .moon,
    .spin {
      animation: none;
    }
    .orbit {
      transform: rotateX(var(--orbit-tilt));
    }
  }
</style>
