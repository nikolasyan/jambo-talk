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
   */
  import { settings } from "../stores/settings.svelte";

  let { size = 72, label = "" }: { size?: number; label?: string } = $props();
</script>

<div class="loader" role="status" aria-live="polite">
  {#if settings.fancyLoader}
    <div class="scene" style:--s="{size}px" aria-hidden="true">
      <div class="globe">
        <div class="land">
          {#each [0, 1] as copy (copy)}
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
          {/each}
        </div>
        <div class="shade"></div>
      </div>

      <div class="orbit">
        <div class="ring"></div>
        <div class="moon">
          <svg viewBox="0 0 32 32">
            <path
              d="M16 9.6c4.9 0 8.2 3.7 8.2 8.9 0 5.4-3.6 9.5-8.2 9.5s-8.2-4.1-8.2-9.5c0-5.2 3.3-8.9 8.2-8.9Z"
              fill="#FF5C7C"
            />
            <path d="M16 9.6V5.2" stroke="#FF5C7C" stroke-width="2.2" stroke-linecap="round" />
            <path
              d="M16.8 5.4c1.5-2.1 4.2-2.6 5.8-2.1.1 2.1-1.6 4.3-3.8 4.7-1.4.3-2.3-.3-2.4-1.1-.1-.6.1-1.1.4-1.5Z"
              fill="#4FD98E"
            />
          </svg>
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

  .orbit {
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
  .moon svg {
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
