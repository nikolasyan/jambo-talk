<script lang="ts">
  /**
   * Centro da tela dentro do canal: um quadro por pessoa (com a câmera, se
   * estiver ligada), um quadro por tela compartilhada e os controles.
   *
   * Clicar num quadro abre o modo expandido: as colunas somem e o quadro
   * escolhido fica grande, com os outros numa faixa embaixo. Minimizada, a
   * faixa some e fica só a foto de cada um por cima do quadro grande. Com duas
   * telas ou mais, "Dividir telas" põe todas do mesmo tamanho.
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
  import JamboVoo from "./JamboVoo.svelte";
  import LiveVolume from "./LiveVolume.svelte";
  import Loader from "./Loader.svelte";
  import Noise from "./Noise.svelte";
  import QualityMenu from "./QualityMenu.svelte";
  import Respingos from "./Respingos.svelte";
  import VideoFrame from "./VideoFrame.svelte";

  let { channel }: { channel: string } = $props();

  type Tile = {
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

  const inside = $derived(group.inChannel(channel));

  /** Quem está sem câmera e sem tela, escondido por "Só quem compartilha". Se
   * ninguém compartilha nada, todo mundo aparece. */
  const idle = $derived(inside.filter((m) => !m.cam && !m.screen));
  const canHideIdle = $derived(idle.length > 0 && idle.length < inside.length);
  const hidden = $derived(ui.onlySharing && canHideIdle ? idle : []);

  const tiles = $derived.by((): Tile[] => {
    const list: Tile[] = [];
    // Telas primeiro: costumam ser o que todo mundo quer ver.
    for (const m of inside) {
      if (!m.screen) continue;
      const held = !m.isMe && !call.watching(m.id, "screen");
      const stream = m.isMe ? call.localScreen : (call.remoteScreen[m.id] ?? null);
      const voice = ui.onlySharing && canHideIdle && !m.cam;
      list.push({ key: `${m.id}:screen`, member: m, kind: "screen", stream: held ? null : stream, held, voice });
    }
    for (const m of inside) {
      // Quem só compartilha a tela já tem o quadro dela.
      if (ui.onlySharing && canHideIdle && !m.cam) continue;
      const held = m.cam && !m.isMe && !call.watching(m.id, "cam");
      const stream = m.cam ? (m.isMe ? call.localCam : (call.remoteCam[m.id] ?? null)) : null;
      list.push({ key: `${m.id}:cam`, member: m, kind: "cam", stream: held ? null : stream, held, voice: true });
    }
    return list;
  });

  const screens = $derived(tiles.filter((t) => t.kind === "screen"));
  const divided = $derived(ui.expanded && ui.divided && screens.length > 1);

  /** O que ocupa o espaço grande no modo expandido: um quadro ou todas as telas. */
  const stage = $derived.by((): Tile[] => {
    if (!ui.expanded) return [];
    if (divided) return screens;
    const focused = tiles.find((t) => t.key === ui.focus) ?? tiles[0];
    return focused ? [focused] : [];
  });
  const strip = $derived(tiles.filter((t) => !stage.some((s) => s.key === t.key)));
  /** Fotos por cima da imagem: todo mundo com a faixa minimizada, ou só quem
   * ficou sem quadro. */
  const photos = $derived(ui.stripOpen && strip.length ? hidden : inside);

  const GAP = 12;
  let stageWidth = $state(0);
  let stageHeight = $state(0);

  /** Tamanho de cada tela dividida: a arrumação em que um vídeo 16:9 fica maior. */
  const cell = $derived.by(() => {
    const n = stage.length;
    let best = { width: stageWidth, height: stageHeight, video: 0 };
    for (let cols = 1; cols <= n; cols++) {
      const rows = Math.ceil(n / cols);
      const width = Math.floor((stageWidth - GAP * (cols - 1)) / cols);
      const height = Math.floor((stageHeight - GAP * (rows - 1)) / rows);
      const video = Math.min(width, (height * 16) / 9);
      if (video > best.video) best = { width, height, video };
    }
    return best;
  });

  function toggleDivided() {
    if (divided) ui.expand(screens[0]?.key ?? null);
    else ui.divide();
  }

  function toggleExpanded() {
    if (ui.expanded) ui.collapse();
    else if (screens.length > 1) ui.divide();
    else ui.expand(tiles[0]?.key ?? null);
  }

  /** Pela foto, abre a tela da pessoa; sem tela, o quadro dela. */
  function openPerson(id: string) {
    const tile = strip.find((t) => t.member.id === id);
    if (tile) open(tile);
  }

  function open(tile: Tile) {
    if (tile.held) {
      call.setWatching(tile.member.id, tile.kind, true);
      // Fora do modo expandido, o primeiro clique só liga o vídeo ali mesmo.
      // Com as telas divididas também: ela começa ali, no lugar dela.
      if (!ui.expanded || divided || ui.focus === tile.key) return;
    }
    if (ui.expanded && ui.focus === tile.key) ui.collapse();
    else ui.expand(tile.key);
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && ui.expanded && ui.collapse()} />

{#snippet frame(tile: Tile, big: boolean)}
  <div class="slot" class:big class:screen={tile.kind === "screen"} data-tile={tile.key}>
  <button
    class="tile"
    class:speaking={tile.voice && call.speaking[tile.member.id]}
    onclick={() => open(tile)}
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
      {#if tile.voice && !tile.member.mic}<Icon name="mic-off" size={14} />{/if}
      {#if tile.kind === "screen" && tile.member.isMe}· {call.screenHasSound ? "com som" : "sem som"}{/if}
    </span>
  </button>
  {#if tile.stream && !tile.member.isMe}
    <div class="tools">
      {#if tile.kind === "screen" && call.remoteScreenSound[tile.member.id]}
        <LiveVolume id={tile.member.id} name={tile.member.name} compact={ui.expanded && !big} />
      {/if}
      {#if settings.videoOnClick}
        <button class="stop" onclick={() => call.setWatching(tile.member.id, tile.kind, false)}>
          <Icon name="x" size={14} />
          Parar de ver
        </button>
      {/if}
    </div>
  {/if}
  <Respingos id={tile.member.id} kind={tile.kind} />
  </div>
{/snippet}

<div class="call" class:expanded={ui.expanded}>
  <Noise />
  {#if settings.jambos}<JamboVoo behind />{/if}
  {#if stage.length}
    <div class="stage">
      <div class="area" bind:clientWidth={stageWidth} bind:clientHeight={stageHeight}>
        {#each stage as tile (tile.key)}
          <div class="cell" style:width="{cell.width}px" style:height="{cell.height}px">
            {@render frame(tile, true)}
          </div>
        {/each}
      </div>
      {#if strip.length || hidden.length}
        <div class="people">
          {#if photos.length}
            {#each photos as m (m.id)}
              {@const linking = !m.isMe && call.peerState[m.id] !== "connected"}
              <button
                class="person"
                class:linking
                title={`${m.isMe ? "Você" : m.name}${linking ? " · conectando…" : ""}${m.mic ? "" : " · microfone desligado"}`}
                aria-label={`Pôr ${m.isMe ? "você" : m.name} em destaque`}
                disabled={!strip.some((t) => t.member.id === m.id)}
                onclick={() => openPerson(m.id)}
                oncontextmenu={(e) => volumeMenu.show(e, m.id, m.name, m.isMe)}
              >
                <Avatar id={m.id} name={m.name} avatar={m.avatar} size={36} speaking={call.speaking[m.id]} ground="var(--bg)" />
                {#if !m.mic}<span class="badge"><Icon name="mic-off" size={11} /></span>{/if}
                {#if m.screen}<span class="on-air" title="Compartilhando a tela"></span>{/if}
              </button>
            {/each}
          {/if}
          {#if strip.length}
          <button
            class="strip-toggle"
            class:wide={ui.stripOpen}
            aria-expanded={ui.stripOpen}
            aria-label={ui.stripOpen ? "Minimizar quadros" : "Mostrar os quadros"}
            title={ui.stripOpen ? "Deixar só as fotos por cima da imagem" : "Mostrar os quadros"}
            onclick={() => ui.toggleStrip()}
          >
            <Icon name={ui.stripOpen ? "chevron-down" : "chevron-up"} size={20} />
            {#if ui.stripOpen}Minimizar quadros{/if}
          </button>
          {/if}
        </div>
      {/if}
    </div>
    {#if strip.length && ui.stripOpen}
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

  {#if screens.length > 1 || canHideIdle}
    <div class="view">
      {#if screens.length > 1}
        <button
          aria-pressed={divided}
          title="Todas as telas do mesmo tamanho. Clique numa tela pra dar destaque só a ela."
          onclick={toggleDivided}
        >
          <Icon name="grid" size={15} />
          Dividir telas
        </button>
      {/if}
      {#if canHideIdle}
        <button
          aria-pressed={ui.onlySharing}
          title="Esconde o quadro de quem está sem câmera e sem tela"
          onclick={() => ui.toggleOnlySharing()}
        >
          <Icon name="eye-off" size={15} />
          Só quem compartilha
        </button>
      {/if}
    </div>
  {/if}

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
      onclick={toggleExpanded}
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
  .call > :not(:global(.noise), :global(.void)) {
    position: relative;
  }
  .tiles {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    /* `safe`: sem caber, começa do topo em vez de cortar o primeiro quadro. */
    align-content: safe center;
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
  .area {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-wrap: wrap;
    align-content: center;
    justify-content: center;
    gap: 12px;
    overflow: hidden;
  }
  .cell {
    display: flex;
    min-width: 0;
  }
  /* Opções de exibição: linha própria, e no canto no modo expandido. */
  .view {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
    padding-top: 10px;
  }
  .view button {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 30px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: var(--bg);
    color: var(--ink-soft);
    font-size: 13px;
    font-weight: 600;
  }
  .view button[aria-pressed="true"] {
    border-color: transparent;
    background: #123524;
    color: var(--leaf);
  }
  .call.expanded > .view {
    position: absolute;
    left: 16px;
    bottom: 10px;
    z-index: 1;
    flex-direction: column;
    align-items: flex-start;
    gap: 6px;
  }
  /* Por cima do quadro grande: as fotos (faixa minimizada) e o botão. */
  .people {
    position: absolute;
    right: 28px;
    bottom: 20px;
    max-width: 60%;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 6px;
    border-radius: 26px;
    background: rgba(6, 3, 5, 0.72);
  }
  .person {
    position: relative;
    display: flex;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: transparent;
  }
  .person.linking {
    opacity: 0.45;
  }
  .badge {
    position: absolute;
    right: -4px;
    bottom: -4px;
    display: flex;
    padding: 3px;
    border-radius: 50%;
    background: var(--mute-bg);
    color: var(--pink-soft);
  }
  .on-air {
    position: absolute;
    top: -2px;
    right: -2px;
    width: 11px;
    height: 11px;
    border: 2px solid var(--bg);
    border-radius: 50%;
    background: var(--jambo);
  }
  .strip-toggle {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--raised);
    color: var(--ink);
  }
  .strip-toggle.wide {
    width: auto;
    gap: 6px;
    padding: 0 16px 0 10px;
    border-radius: 99px;
    font-size: 13px;
    font-weight: 700;
  }
  .strip-toggle:hover {
    background: var(--selected);
  }
  .strip {
    flex: 0 0 132px;
    display: flex;
    gap: 12px;
    padding: 8px 16px;
    overflow-x: auto;
  }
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
  .strip .slot {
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
  .hint,
  .tools {
    position: absolute;
    top: 12px;
    right: 12px;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .hint,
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
  .stop {
    opacity: 0;
    transition: opacity 0.12s;
  }
  .slot:hover .stop,
  .stop:focus-visible {
    opacity: 1;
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
