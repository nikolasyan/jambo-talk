<script module lang="ts">
  import type { MemberView } from "../api";

  export type Tile = {
    key: string;
    member: MemberView;
    kind: "cam" | "screen";
    stream: MediaStream | null;
    /** Tem vídeo, mas você ainda não clicou pra ver (opção em Ajustes). */
    held: boolean;
    /** É o quadro que mostra se a pessoa fala ou está muda: o da câmera ou, com
     * ele escondido, o da tela. */
    voice: boolean;
  };
</script>

<script lang="ts">
  /**
   * Um quadro da chamada: a pessoa (com a câmera, se estiver ligada) ou a tela
   * que ela compartilha, com nome, estado da conexão e os jambos que levou.
   */
  import { call } from "../stores/call.svelte";
  import { settings } from "../stores/settings.svelte";
  import { volumeMenu } from "../stores/volumeMenu.svelte";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import LiveVolume from "./LiveVolume.svelte";
  import Loader from "./Loader.svelte";
  import Respingos from "./Respingos.svelte";
  import VideoFrame from "./VideoFrame.svelte";

  type Props = {
    tile: Tile;
    /** Em destaque no modo expandido: enche o espaço. */
    big?: boolean;
    /** Na faixa de baixo do modo expandido. */
    strip?: boolean;
    onopen: () => void;
  };
  let { tile, big = false, strip = false, onopen }: Props = $props();

  /** Fotos de quem assiste que cabem no quadro; o resto vira número. */
  const MAX_FACES = 5;

  const viewers = $derived(tile.kind === "screen" ? call.viewersOf(tile.member.id) : []);
  const viewerNames = $derived(viewers.map((m) => (m.isMe ? "você" : m.name)).join(", "));
</script>

<!-- O data-tile é por onde os jambos acham o quadro (stores/jambos.svelte.ts). -->
<div class="slot" class:big class:strip class:screen={tile.kind === "screen"} data-tile={tile.key}>
  <button
    class="tile"
    class:speaking={tile.voice && call.speaking[tile.member.id]}
    onclick={onopen}
    oncontextmenu={(e) =>
      volumeMenu.show(
        e,
        tile.member.id,
        tile.member.name,
        tile.member.isMe,
        tile.kind === "screen" && call.remoteScreenSound[tile.member.id] ? "tela" : "voz",
      )}
    aria-label={tile.kind === "screen" ? `Tela de ${tile.member.name}` : tile.member.name}
  >
    {#if tile.stream}
      <VideoFrame
        stream={tile.stream}
        mirror={tile.kind === "cam" && tile.member.isMe}
        fit={tile.kind === "screen" || big ? "contain" : "cover"}
      />
    {:else if tile.kind === "screen" && tile.held}
      <span class="held"><Icon name="monitor" size={big ? 48 : 32} />Clique pra ver a tela</span>
    {:else if tile.kind === "screen"}
      <span class="waiting">Carregando a tela…</span>
    {:else}
      <Avatar
        id={tile.member.id}
        name={tile.member.name}
        avatar={tile.member.avatar}
        size={big ? 120 : 88}
        ground="var(--tile)"
      />
      {#if tile.held}
        <span class="hint"><Icon name="camera" size={14} />Clique pra ver</span>
      {/if}
    {/if}
    {#if tile.kind === "screen"}
      <span class="top">
        <span class="live">AO VIVO</span>
        {#if viewers.length}
          <span class="viewers" title={`Assistindo: ${viewerNames}`} aria-label={`Assistindo: ${viewerNames}`}>
            <Icon name="eye" size={14} />
            {viewers.length}
            {#if big}
              {#each viewers.slice(0, MAX_FACES) as m (m.id)}
                <Avatar id={m.id} name={m.name} avatar={m.avatar} size={20} ground="var(--bg)" />
              {/each}
            {/if}
          </span>
        {/if}
      </span>
    {/if}
    {#if !tile.member.isMe}
      {@const state = call.peerState[tile.member.id]}
      {@const attempts = call.peerAttempts[tile.member.id] ?? 0}
      {#if state === "failed"}
        <span class="link-state failed">Não conectou · tentando de novo</span>
      {:else if state !== "connected" && tile.kind === "cam"}
        <span class="connecting"><Loader size={big ? 72 : 44} label={attempts ? `Tentando de novo (${attempts})…` : "Conectando…"} /></span>
      {/if}
    {/if}
    <span class="tag">
      {tile.kind === "screen"
        ? `Tela de ${tile.member.isMe ? "você" : tile.member.name}`
        : tile.member.isMe
          ? "Você"
          : tile.member.name}
      {#if tile.voice && !tile.member.mic}<Icon name="mic-off" size={14} />{/if}
      {#if tile.kind === "screen" && tile.member.isMe}· {call.screenHasSound ? "com som" : "sem som"}{/if}
    </span>
  </button>
  {#if tile.stream && !tile.member.isMe && settings.videoOnClick}
    <button class="stop" onclick={() => call.setWatching(tile.member.id, tile.kind, false)}>
      <Icon name="x" size={14} />
      Parar de ver
    </button>
  {/if}
  {#if tile.stream && !tile.member.isMe && tile.kind === "screen"}
    <div class="sound">
      {#if call.remoteScreenSound[tile.member.id]}
        <LiveVolume id={tile.member.id} name={tile.member.name} compact={strip} />
      {:else}
        <span class="no-sound" title={`${tile.member.name} está compartilhando a tela sem som`}>
          <Icon name="volume-off" size={14} />
          {#if !strip}Sem som{/if}
        </span>
      {/if}
    </div>
  {/if}
  <Respingos id={tile.member.id} kind={tile.kind} />
</div>

<style>
  .slot {
    position: relative;
    flex: 1 1 300px;
    max-width: 360px;
    aspect-ratio: 16 / 10;
  }
  .tile {
    position: relative;
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border-radius: 14px;
    background: var(--tile);
    border: 2px solid var(--tile);
    transition: border-color 0.12s;
    overflow: hidden;
  }
  .slot.screen {
    flex-basis: 480px;
    max-width: 640px;
  }
  .slot.big {
    flex: 1;
    max-width: none;
    aspect-ratio: auto;
    height: 100%;
  }
  .slot.strip {
    flex: 0 0 auto;
    height: 100%;
    max-width: none;
  }
  .tile.speaking {
    border-color: var(--leaf);
  }
  .tag {
    position: absolute;
    left: 12px;
    bottom: 12px;
    max-width: calc(100% - 24px);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-radius: 6px;
    background: var(--bg);
    font-size: 13px;
    font-weight: 600;
    color: var(--ink);
  }
  .tag :global(svg) {
    color: var(--pink-soft);
  }
  .top {
    position: absolute;
    top: 12px;
    left: 12px;
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .viewers {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 26px;
    padding: 0 9px;
    border-radius: 99px;
    background: var(--bg);
    color: var(--ink-soft);
    font-size: 12px;
    font-weight: 700;
  }
  .live {
    white-space: nowrap;
    padding: 3px 8px;
    border-radius: 6px;
    background: var(--jambo);
    color: #fff;
    font-size: 11px;
    font-weight: 800;
    letter-spacing: 0.06em;
  }
  /* Selo no canto do quadro enquanto a conexão com a pessoa não fecha. */
  .link-state {
    position: absolute;
    top: 12px;
    right: 12px;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    padding: 4px 10px;
    border-radius: 99px;
    background: var(--bg);
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  .link-state.failed {
    color: var(--pink-soft);
  }
  /* Cobre o quadro de quem ainda está conectando, foto inclusive. */
  .connecting {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: inherit;
    background: var(--tile);
  }
  .waiting {
    color: var(--muted);
  }
  .held {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    color: var(--ink-soft);
    font-weight: 600;
  }
  .sound {
    position: absolute;
    right: 12px;
    bottom: 12px;
  }
  /* O nome divide a linha com o volume. */
  .slot:not(.big):has(.sound) .tag {
    max-width: calc(100% - 228px);
  }
  .strip:has(.sound) .tag {
    max-width: calc(100% - 60px);
  }
  .hint,
  .stop {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  /* Em destaque, o pé do quadro é das fotos e do botão da faixa (`CallView`). */
  .big .sound {
    top: 12px;
    bottom: auto;
  }
  .big:has(.sound) .stop {
    top: 52px;
  }
  .hint,
  .no-sound,
  .stop {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border: 0;
    border-radius: 99px;
    background: var(--bg);
    color: var(--ink-soft);
    font-size: 12px;
    font-weight: 600;
  }
  /* O som chega um instante depois da imagem: espera antes de dizer que não tem. */
  .no-sound {
    animation: show 0s 2s backwards;
  }
  @keyframes show {
    from {
      visibility: hidden;
    }
  }
  .stop {
    opacity: 0;
    transition: opacity 0.12s;
  }
  .slot:hover .stop,
  .stop:focus-visible {
    opacity: 1;
  }
</style>
