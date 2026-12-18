<script lang="ts">
  /** Foto ou inicial, com anel verde de quem fala e bolinha de online. */
  type Props = {
    id: string;
    name: string;
    avatar?: string | null;
    size?: number;
    speaking?: boolean;
    /** `true` ou `false` mostra a bolinha; `undefined` esconde. */
    online?: boolean;
    /** Cor do fundo atrás da bolinha e do anel. */
    ground?: string;
  };
  let {
    id,
    name,
    avatar = null,
    size = 32,
    speaking = false,
    online,
    ground = "var(--side)",
  }: Props = $props();

  const COLORS = ["#2E5E8C", "#7A3E78", "#8A5A1F", "#2F6E5B", "#5A4A8A", "#3B4552"];

  const color = $derived.by(() => {
    let hash = 0;
    for (const ch of id) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
    return COLORS[hash % COLORS.length];
  });
  const initial = $derived(name.trim().charAt(0).toUpperCase() || "?");
  const ring = $derived(Math.max(2, Math.round(size / 16)));
</script>

<span
  class="avatar"
  style:width="{size}px"
  style:height="{size}px"
  style:background={avatar ? "transparent" : color}
  style:font-size="{Math.round(size * 0.4)}px"
  style:box-shadow={speaking ? `0 0 0 ${ring}px ${ground}, 0 0 0 ${ring * 2}px var(--leaf)` : "none"}
>
  {#if avatar}
    <img src={avatar} alt="" />
  {:else}
    <span aria-hidden="true">{initial}</span>
  {/if}
  {#if online !== undefined}
    <span
      class="dot"
      style:background={online ? "var(--leaf)" : "var(--faint)"}
      style:border-color={ground}
    ></span>
  {/if}
</span>

<style>
  .avatar {
    position: relative;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    border-radius: 50%;
    color: #fff;
    font-weight: 600;
    transition: box-shadow 0.12s;
  }
  img {
    width: 100%;
    height: 100%;
    border-radius: 50%;
    object-fit: cover;
  }
  .dot {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 10px;
    height: 10px;
    border-radius: 50%;
    border: 2px solid;
  }
</style>
