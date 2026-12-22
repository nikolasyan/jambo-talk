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
  import { call } from "../stores/call.svelte";
  import { group } from "../stores/group.svelte";
  import { settings } from "../stores/settings.svelte";
  import { ui } from "../stores/ui.svelte";
  import { volumeMenu } from "../stores/volumeMenu.svelte";
  import { shortcutLabel } from "../keys";
  import Avatar from "./Avatar.svelte";
  import Controles from "./Controles.svelte";
  import Icon from "./Icon.svelte";
  import JamboVoo from "./JamboVoo.svelte";
  import Noise from "./Noise.svelte";
  import Quadro, { type Tile } from "./Quadro.svelte";

  let { channel }: { channel: string } = $props();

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
    else {
      ui.expand(tile.key);
      // Se estava parada, o `setWatching` já tocou.
      if (tile.kind === "screen" && !tile.member.isMe && !tile.held) call.touch("assistir");
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && ui.expanded && ui.collapse()} />

<div class="call" class:expanded={ui.expanded}>
  <Noise />
  {#if settings.jambos}<JamboVoo behind />{/if}
  {#if stage.length}
    <div class="stage">
      <div class="area" bind:clientWidth={stageWidth} bind:clientHeight={stageHeight}>
        {#each stage as tile (tile.key)}
          <div class="cell" style:width="{cell.width}px" style:height="{cell.height}px">
            <Quadro {tile} big onopen={() => open(tile)} />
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
        {#each strip as tile (tile.key)}<Quadro {tile} strip onopen={() => open(tile)} />{/each}
      </div>
    {/if}
  {:else}
    <div class="tiles">
      {#each tiles as tile (tile.key)}<Quadro {tile} onopen={() => open(tile)} />{/each}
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
  {#if call.screenNote}
    <p class="note" role="status">
      {call.screenNote}
      <button aria-label="Fechar aviso" title="Fechar aviso" onclick={() => call.dismissScreenNote()}>
        <Icon name="x" size={14} />
      </button>
    </p>
  {/if}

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

  <Controles onexpand={toggleExpanded} />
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
  .note {
    align-self: center;
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 640px;
    margin: 0 16px 8px;
    padding: 8px 8px 8px 14px;
    border-radius: 10px;
    background: var(--raised);
    color: var(--ink-soft);
    font-size: 13px;
  }
  .note button {
    flex-shrink: 0;
    display: flex;
    padding: 6px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--muted);
  }
  .note button:hover {
    background: var(--selected);
  }
</style>
