<script lang="ts">
  /**
   * Centro da tela dentro do canal: um quadro por pessoa (com a câmera, se
   * estiver ligada), um quadro por tela compartilhada e os controles.
   *
   * Clicar num quadro abre o modo expandido: as colunas somem e o quadro
   * escolhido fica grande, com os outros numa faixa embaixo.
   */
  import type { MemberView } from "../api";
  import { CAM_PRESETS, SCREEN_PRESETS } from "../rtc/media";
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { volumeMenu } from "../stores/volumeMenu.svelte";
  import { shortcutLabel } from "../keys";
  import Avatar from "./Avatar.svelte";
  import Icon from "./Icon.svelte";
  import Loader from "./Loader.svelte";
  import Noise from "./Noise.svelte";
  import QualityMenu from "./QualityMenu.svelte";
  import VideoFrame from "./VideoFrame.svelte";

  let { channel }: { channel: string } = $props();

  type Tile = {
    key: string;
    member: MemberView;
    kind: "cam" | "screen";
    stream: MediaStream | null;
  };

  const inside = $derived(group.inChannel(channel));

  const tiles = $derived.by((): Tile[] => {
    const list: Tile[] = [];
    // Telas primeiro: costumam ser o que todo mundo quer ver.
    for (const m of inside) {
      if (!m.screen) continue;
      const stream = m.isMe ? call.localScreen : (call.remoteScreen[m.id] ?? null);
      list.push({ key: `${m.id}:screen`, member: m, kind: "screen", stream });
    }
    for (const m of inside) {
      const stream = m.cam ? (m.isMe ? call.localCam : (call.remoteCam[m.id] ?? null)) : null;
      list.push({ key: `${m.id}:cam`, member: m, kind: "cam", stream });
    }
    return list;
  });

  const focused = $derived(
    ui.expanded ? (tiles.find((t) => t.key === ui.focus) ?? tiles[0] ?? null) : null,
  );
  const strip = $derived(focused ? tiles.filter((t) => t.key !== focused.key) : tiles);

  function open(tile: Tile) {
    if (ui.expanded && ui.focus === tile.key) ui.collapse();
    else ui.expand(tile.key);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && ui.expanded && ui.collapse()} />

{#snippet frame(tile: Tile, big: boolean)}
  <button
    class="tile"
    class:big
    class:screen={tile.kind === "screen"}
    class:speaking={tile.kind === "cam" && call.speaking[tile.member.id]}
    onclick={() => open(tile)}
    oncontextmenu={(e) => volumeMenu.show(e, tile.member.id, tile.member.name, tile.member.isMe)}
    aria-label={tile.kind === "screen" ? `Tela de ${tile.member.name}` : tile.member.name}
  >
    {#if tile.stream}
      <VideoFrame
        stream={tile.stream}
        mirror={tile.kind === "cam" && tile.member.isMe}
        fit={tile.kind === "screen" || big ? "contain" : "cover"}
      />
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
    {/if}
    {#if tile.kind === "screen"}<span class="live">AO VIVO</span>{/if}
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
      {#if tile.kind === "cam" && !tile.member.mic}<Icon name="mic-off" size={14} />{/if}
    </span>
  </button>
{/snippet}

<div class="call" class:expanded={ui.expanded}>
  <Noise />
  {#if focused}
    <div class="stage">{@render frame(focused, true)}</div>
    {#if strip.length}
      <div class="strip">
        {#each strip as tile (tile.key)}{@render frame(tile, false)}{/each}
      </div>
    {/if}
  {:else}
    <div class="tiles">
      {#each tiles as tile (tile.key)}{@render frame(tile, false)}{/each}
    </div>
  {/if}

  {#if settings.voiceMode === "apertar" && !call.muted}
    <p class="ptt" class:down={call.pttDown}>
      {call.pttDown ? "Falando…" : `Segure ${shortcutLabel(settings.pttKey)} pra falar`}
    </p>
  {/if}

  {#if inside.length === 1 && !ui.expanded}
    <p class="alone">
      Só você por aqui. Quem entrar no {group.channelName(channel)} vai aparecer aqui na hora.
    </p>
  {/if}
  {#if call.error}<p class="error" role="alert">{call.error}</p>{/if}

  <div class="controls">
    <button
      class="ctl"
      class:off={call.muted}
      aria-label={call.muted ? "Ligar microfone" : "Desligar microfone"}
      aria-pressed={call.muted}
      onclick={() => call.toggleMute()}
    >
      <Icon name={call.muted ? "mic-off" : "mic"} size={22} />
    </button>
    <button
      class="ctl"
      class:off={call.deafened}
      aria-label={call.deafened ? "Ligar áudio" : "Desligar áudio"}
      aria-pressed={call.deafened}
      onclick={() => call.toggleDeafen()}
    >
      <Icon name={call.deafened ? "headphones-off" : "headphones"} size={22} />
    </button>
    <div class="split" class:on={call.camOn}>
    <button
      class="ctl"
      class:on={call.camOn}
      aria-label={call.camOn ? "Desligar câmera" : "Ligar câmera"}
      aria-pressed={call.camOn}
      onclick={() => call.toggleCam()}
    >
      <Icon name={call.camOn ? "camera" : "camera-off"} size={22} />
    </button>
    <QualityMenu
      label="câmera"
      presets={CAM_PRESETS}
      value={settings.camQuality}
      inUse={call.camQualityInUse}
      onpick={(q) => call.setCamQuality(q)}
    />
    </div>
    <div class="split" class:on={call.screenOn}>
    <button
      class="ctl"
      class:on={call.screenOn}
      aria-label={call.screenOn ? "Parar de compartilhar a tela" : "Compartilhar a tela"}
      aria-pressed={call.screenOn}
      onclick={() => call.toggleScreen()}
    >
      <Icon name={call.screenOn ? "monitor-off" : "monitor"} size={22} />
    </button>
    <QualityMenu
      label="tela"
      presets={SCREEN_PRESETS}
      value={settings.screenQuality}
      onpick={(q) => call.setScreenQuality(q)}
    />
    </div>
    <button
      class="ctl"
      aria-label={ui.expanded ? "Sair do modo expandido" : "Modo expandido"}
      aria-pressed={ui.expanded}
      onclick={() => (ui.expanded ? ui.collapse() : ui.expand(tiles[0]?.key ?? null))}
    >
      <Icon name={ui.expanded ? "minimize" : "maximize"} size={22} />
    </button>
    <button
      class="leave"
      onclick={() => {
        ui.collapse();
        void call.leave();
      }}
    >
      <Icon name="logout" />
      Sair
    </button>
  </div>
</div>

<style>
  .call {
    position: relative;
    overflow: hidden;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  /* Tudo acima do fundo animado. */
  .call > :not(:global(.noise)) {
    position: relative;
  }
  .tiles {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-content: center;
    justify-content: center;
    gap: 16px;
    padding: 24px;
    overflow-y: auto;
  }
  .stage {
    flex: 1;
    min-height: 0;
    display: flex;
    padding: 16px 16px 8px;
  }
  .strip {
    flex: 0 0 132px;
    display: flex;
    gap: 12px;
    padding: 8px 16px;
    overflow-x: auto;
  }
  .tile {
    position: relative;
    flex: 1 1 300px;
    max-width: 360px;
    aspect-ratio: 16 / 10;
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
  .tile.screen {
    flex-basis: 480px;
    max-width: 640px;
  }
  .tile.big {
    flex: 1;
    max-width: none;
    aspect-ratio: auto;
    height: 100%;
  }
  .strip .tile {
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
  .live {
    white-space: nowrap;
    position: absolute;
    top: 12px;
    left: 12px;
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
  /* Cobre o quadro de quem ainda está conectando. */
  .connecting {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: inherit;
    background: rgba(30, 17, 22, 0.88);
  }
  .waiting {
    color: var(--muted);
  }
  .ptt {
    align-self: center;
    margin: 0 0 8px;
    padding: 4px 12px;
    border-radius: 99px;
    background: var(--raised);
    color: var(--muted);
    font-size: 13px;
    font-weight: 600;
  }
  .ptt.down {
    background: #123524;
    color: var(--leaf);
  }
  .alone,
  .error {
    margin: 0 0 8px;
    text-align: center;
    color: var(--muted);
  }
  .error {
    color: var(--pink-soft);
  }
  .controls {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 12px;
    padding: 16px 24px 28px;
  }
  .expanded .controls {
    padding: 8px 16px 16px;
  }
  .ctl {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 52px;
    height: 52px;
    border: 0;
    border-radius: 12px;
    background: var(--raised);
    color: var(--ink);
  }
  .ctl.off {
    background: var(--mute-bg);
    color: var(--pink-soft);
  }
  .ctl.on {
    background: #123524;
    color: var(--leaf);
  }
  /* Botão dividido: ligar/desligar à esquerda, qualidade à direita. */
  .split {
    display: flex;
    border-radius: 12px;
  }
  .split .ctl {
    border-radius: 12px 0 0 12px;
  }
  .split.on :global(.caret) {
    background: #123524;
    color: var(--leaf);
  }
  .leave {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 52px;
    padding: 0 20px;
    border: 0;
    border-radius: 12px;
    background: var(--jambo-deep);
    color: #fff;
    font-weight: 700;
  }
</style>
