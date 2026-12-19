<script lang="ts">
  /**
   * Cesta de jambos, no pé da lista de pessoas. Apertar pega um jambo, que
   * segue o mouse; soltar no embalo arremessa.
   */
  import { jambos } from "../stores/jambos.svelte";
  import Jambo from "./Jambo.svelte";

  let basket: HTMLDivElement | undefined = $state();

  /** Jambos à mostra na boca da cesta: posição, giro e tamanho. */
  const PILE = [
    { x: 24, y: 14, turn: -24, size: 34 },
    { x: 78, y: 13, turn: 22, size: 34 },
    { x: 50, y: 3, turn: 6, size: 36 },
    { x: 37, y: 19, turn: -8, size: 38 },
    { x: 65, y: 19, turn: 12, size: 38 },
  ];

  const at = (e: PointerEvent) => ({ x: e.clientX, y: e.clientY });

  function grab(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    basket?.setPointerCapture(e.pointerId);
    jambos.grab(at(e));
  }

  function release(e: PointerEvent) {
    const box = basket?.getBoundingClientRect();
    const over =
      !!box && e.clientX >= box.left && e.clientX <= box.right && e.clientY >= box.top && e.clientY <= box.bottom;
    jambos.release(at(e), over);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && jambos.cancel()} onblur={() => jambos.cancel()} />

<!-- Brincadeira só de mouse: não tem equivalente no teclado. -->
<div
  class="basket"
  class:holding={jambos.held}
  role="img"
  aria-label="Cesta de jambos"
  title="Pegue um jambo e arremesse em alguém do canal"
  bind:this={basket}
  onpointerdown={grab}
  onpointermove={(e) => jambos.move(at(e))}
  onpointerup={release}
  onpointercancel={() => jambos.cancel()}
>
  <div class="pile">
    {#each PILE as j, i (i)}
      <span style:left="{j.x}%" style:top="{j.y}px" style:transform="translateX(-50%) rotate({j.turn}deg)">
        <Jambo size={j.size} />
      </span>
    {/each}
  </div>
  <svg class="wicker" viewBox="0 0 120 56" aria-hidden="true">
    <defs>
      <pattern id="palha" width="16" height="12" patternUnits="userSpaceOnUse">
        <rect width="16" height="12" fill="#8a5a2e" />
        <rect x="0.8" y="0.8" width="6.6" height="4.6" rx="2" fill="#c98f4e" />
        <rect x="8.8" y="6.8" width="6.6" height="4.6" rx="2" fill="#b87d40" />
      </pattern>
    </defs>
    <path d="M8 10h104l-11 38a8 8 0 0 1-7.700 6H26.700a8 8 0 0 1-7.700-6Z" fill="url(#palha)" />
    <rect x="3" y="3" width="114" height="11" rx="5.500" fill="#d9a05c" />
    <path d="M12 8.500h96" stroke="#a66f38" stroke-width="2" stroke-dasharray="7 5" stroke-linecap="round" />
  </svg>
</div>

<style>
  .basket {
    position: relative;
    width: 132px;
    height: 88px;
    margin: 0 auto;
    cursor: grab;
    touch-action: none;
    user-select: none;
  }
  .basket.holding {
    cursor: grabbing;
  }
  .pile span {
    position: absolute;
    display: flex;
    transition: margin-top 0.15s;
  }
  .basket:hover .pile span:nth-child(3) {
    margin-top: -5px;
  }
  .wicker {
    position: absolute;
    left: 6px;
    bottom: 0;
    width: 120px;
    height: 56px;
  }
</style>
