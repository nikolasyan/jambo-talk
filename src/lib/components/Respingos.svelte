<script lang="ts">
  /** Jambos estourados num quadro: escorrem e somem em poucos segundos. */
  import { jambos } from "../stores/jambos.svelte";

  let { id, kind }: { id: string; kind: "cam" | "screen" } = $props();

  const mine = $derived(jambos.splats.filter((s) => s.at === id && s.kind === kind));
</script>

{#if mine.length}
  <div class="splats" aria-hidden="true">
    {#each mine as s (s.id)}
      <div class="splat" style:left="{s.x * 100}%" style:top="{s.y * 100}%">
        <i class="drip" style:left="38%" style:--long="1"></i>
        <i class="drip" style:left="57%" style:--long="0.65"></i>
        <svg viewBox="0 0 100 100" style:transform="rotate({(Math.round((s.x * 7 + s.y * 13) * 360) % 120) - 60}deg)">
          <!-- Polpa esparramada, sem forma certa. -->
          <path
            d="M44 20c9-5 15 3 23 3 9 0 18-3 20 5 2 7-7 10-6 17 1 8 13 11 10 20-3 8-13 3-19 8-6 6-3 16-12 18-8 2-11-7-19-8-9 0-17 8-24 3-6-5 1-13-2-20-3-8-12-11-9-19 3-7 12-3 18-7 8-5 11-15 20-20Z"
            fill="#CE1F4D"
          />
          <path
            d="M42 33c8-5 14 1 21 1 7 1 13 2 12 9-1 6-6 8-6 14 0 7-4 11-11 11-7 1-11-4-18-4-7 1-13 0-13-7 0-6 5-8 7-13 1-5 3-8 8-11Z"
            fill="#FF5C7C"
          />
          <!-- Pedaços da fruta: branca por dentro, com um resto de casca. -->
          <path d="M30 44c6-7 15-8 20-3 1 6-4 13-11 14-6 0-10-5-9-11Z" fill="#FFF2EF" />
          <path d="M30 44c-1 6 3 11 9 11 4 0 7-2 9-5" stroke="#A3122E" stroke-width="3" stroke-linecap="round" fill="none" />
          <path d="M58 56c7-3 14 0 15 6-3 6-11 8-16 4-3-3-2-8 1-10Z" fill="#FFF2EF" />
          <path d="M57 66c5 4 13 2 16-4" stroke="#A3122E" stroke-width="3" stroke-linecap="round" fill="none" />
          <path d="M64 33c4-1 8 2 7 6-3 3-8 2-9-1-1-2 0-4 2-5Z" fill="#FFF2EF" />
          <ellipse cx="49" cy="64" rx="5" ry="4" fill="#9A5B33" />
          <path d="M70 17c3-9 12-13 19-12 1 9-5 17-14 18-4 0-6-3-5-6Z" fill="#4FD98E" />
          <circle cx="10" cy="30" r="3.500" fill="#CE1F4D" />
          <circle cx="93" cy="84" r="4.500" fill="#CE1F4D" />
          <circle cx="17" cy="90" r="3" fill="#FF5C7C" />
        </svg>
      </div>
    {/each}
  </div>
{/if}

<style>
  .splats {
    position: absolute;
    inset: 0;
    overflow: hidden;
    border-radius: 14px;
    pointer-events: none;
  }
  .splat {
    position: absolute;
    width: clamp(44px, 26%, 120px);
    aspect-ratio: 1;
    translate: -50% -50%;
    animation:
      burst 0.22s cubic-bezier(0.2, 1.6, 0.5, 1),
      slide 5s ease-in forwards;
  }
  svg {
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
  }
  .drip {
    position: absolute;
    top: 55%;
    width: 8%;
    height: calc(75% * var(--long));
    border-radius: 0 0 99px 99px;
    background: #ce1f4d;
    transform-origin: 50% 0;
    animation: drip 2.6s ease-out 0.15s both;
  }
  @keyframes burst {
    from {
      scale: 0.2;
    }
  }
  @keyframes slide {
    70% {
      opacity: 1;
      transform: translateY(5%);
    }
    to {
      opacity: 0;
      transform: translateY(12%);
    }
  }
  @keyframes drip {
    from {
      transform: scaleY(0.1);
    }
  }
</style>
