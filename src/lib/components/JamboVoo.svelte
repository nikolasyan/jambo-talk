<script lang="ts">
  /**
   * Jambos no ar. Por cima de tudo: o da mão e os que estão voando. Com
   * `behind`, fica no fundo da chamada e mostra os que erraram despencando por
   * trás dos quadros, cada vez menores, até sumir.
   */
  import { GRAVITY, jambos, position, SPIN, turn, VOID_MS, type Flight, type Lost } from "../stores/jambos.svelte";
  import Jambo from "./Jambo.svelte";

  let { behind = false }: { behind?: boolean } = $props();

  const SIZE = 44;
  /** Tamanho na mão e ao chegar na altura dos quadros. */
  const NEAR = 1.45;
  const FAR = 0.8;
  const STEPS = 18;
  const VOID_STEPS = 48;

  let root: HTMLDivElement | undefined = $state();

  const place = (x: number, y: number, scale: number, turn: number) =>
    `translate(${x}px, ${y}px) scale(${scale}) rotate(${turn}deg)`;

  /** Arco do arremesso: o embalo leva e a gravidade puxa. */
  function fly(node: HTMLElement, f: Flight) {
    const frames = Array.from({ length: STEPS + 1 }, (_, i) => {
      const t = i / STEPS;
      const p = position(f, t * f.ms);
      return { transform: place(p.x, p.y, NEAR + (FAR - NEAR) * t, turn(f.speed) * SPIN * t) };
    });
    const flight = node.animate(frames, { duration: f.ms, fill: "forwards" });
    flight.onfinish = () => jambos.land(f);
    return { destroy: () => flight.cancel() };
  }

  /**
   * Segue com a velocidade que tinha e continua caindo, só que cada vez mais
   * longe: tudo encolhe em direção ao centro do fundo, como em perspectiva.
   */
  function fall(node: HTMLElement, l: Lost) {
    const box = root?.getBoundingClientRect();
    if (!box) return;
    const center = { x: box.width / 2, y: box.height * 0.45 };
    const start = { x: l.at.x - box.left, y: l.at.y - box.top };
    const frames = Array.from({ length: VOID_STEPS + 1 }, (_, i) => {
      const t = i / VOID_STEPS;
      const ms = t * VOID_MS;
      const secs = ms / 1000;
      // A distância começa devagar, pra emendar com o voo sem tranco.
      const depth = 2.6 * secs * secs;
      const x = start.x + l.speed.x * ms;
      const y = start.y + l.speed.y * ms + (GRAVITY * ms * ms) / 2;
      return {
        transform: place(
          center.x + (x - center.x) / (1 + depth),
          center.y + (y - center.y) / (1 + depth),
          FAR / (1 + 1.1 * secs + depth),
          turn(l.speed) * SPIN + l.spin * ms,
        ),
        opacity: t < 0.6 ? 1 : 1 - (t - 0.6) / 0.4,
      };
    });
    const drop = node.animate(frames, { duration: VOID_MS, fill: "forwards" });
    return { destroy: () => drop.cancel() };
  }
</script>

<div class={behind ? "void" : "front"} aria-hidden="true" bind:this={root}>
  {#if root && behind}
    {#each jambos.lost as l (l.id)}
      <span class="jambo" use:fall={l}><Jambo size={SIZE} /></span>
    {/each}
  {/if}
  {#if !behind}
    {#each jambos.flights as f (f.id)}
      <span class="jambo" use:fly={f}><Jambo size={SIZE} /></span>
    {/each}
    {#if jambos.held}
      <span class="jambo" style:transform={place(jambos.held.x, jambos.held.y, NEAR, -8)}><Jambo size={SIZE} /></span>
    {/if}
  {/if}
</div>

<style>
  .front,
  .void {
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  .front {
    position: fixed;
    z-index: 15;
  }
  .void {
    position: absolute;
  }
  .jambo {
    position: absolute;
    left: -22px;
    top: -22px;
    display: flex;
    will-change: transform;
  }
</style>
