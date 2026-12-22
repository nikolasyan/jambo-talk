<script lang="ts">
  /**
   * Liga o front ao Rust e escolhe a tela: entrada na primeira vez, depois o
   * diagnóstico de conexão e então os canais. O áudio de quem está na
   * chamada toca aqui, fora das telas, pra não cortar quando você troca de
   * canal na barra.
   */
  import { onMount, untrack } from "svelte";

  import { onDefaultMic, onSignal, onWindowShown } from "./lib/api";
  import Ajustes from "./lib/components/Ajustes.svelte";
  import Brand from "./lib/components/Brand.svelte";
  import JamboVoo from "./lib/components/JamboVoo.svelte";
  import Loader from "./lib/components/Loader.svelte";
  import Notices from "./lib/components/Notices.svelte";
  import RemoteAudio from "./lib/components/RemoteAudio.svelte";
  import UpdateBanner from "./lib/components/UpdateBanner.svelte";
  import VolumeMenu from "./lib/components/VolumeMenu.svelte";
  import { call } from "./lib/stores/call.svelte";
  import { group } from "./lib/stores/group.svelte";
  import { profile } from "./lib/stores/profile.svelte";
  import { settings } from "./lib/stores/settings.svelte";
  import { ui } from "./lib/stores/ui.svelte";
  import { updates } from "./lib/stores/updates.svelte";
  import { volumeMenu } from "./lib/stores/volumeMenu.svelte";
  import Canais from "./screens/Canais.svelte";
  import Diagnostico from "./screens/Diagnostico.svelte";
  import Entrar from "./screens/Entrar.svelte";

  let ready = $state(false);
  let fatal = $state<string | null>(null);

  onMount(async () => {
    try {
      await onSignal((s) => call.handleSignal(s.from, s.payload));
      await onDefaultMic(() => call.defaultMicMoved());
      await onWindowShown((shown) => call.setWindowShown(shown));
      await group.init();
      await profile.load();
      updates.start();
    } catch (e) {
      fatal = String(e);
    } finally {
      ready = true;
    }
  });

  // Toda vez que a lista de membros ou os canais mudam, abre ou fecha conexões.
  $effect(() => {
    void group.channels;
    const members = group.announced;
    untrack(() => call.reconcile(members));
  });
</script>

<div class="app">
  <UpdateBanner />
  {#if !ready}
    <div class="splash">
      <Brand size={48} stacked />
      <Loader size={64} label="Conectando…" />
    </div>
  {:else if fatal}
    <div class="splash">
      <Brand size={48} stacked />
      <p role="alert">{fatal}</p>
    </div>
  {:else if !profile.name || !profile.groupCode || ui.view === "inicio"}
    <Entrar />
  {:else if ui.view === "diagnostico"}
    <Diagnostico />
  {:else}
    <Canais />
    <Notices />
  {/if}
</div>

{#each Object.entries(call.remoteAudio) as [id, stream] (id)}
  <RemoteAudio
    {stream}
    muted={call.deafened}
    volume={settings.volumeOf(id)}
    sinkId={settings.speakerInUse}
  />
{/each}

{#each Object.entries(call.remoteScreenSound) as [id, stream] (id)}
  <!-- "Parar de ver" cala já, sem esperar o outro lado parar de mandar. -->
  <RemoteAudio
    {stream}
    muted={call.deafened || !call.watching(id, "screen")}
    volume={settings.liveVolumeOf(id)}
    sinkId={settings.speakerInUse}
  />
{/each}

{#if settings.jambos && call.channel}<JamboVoo />{/if}

{#if settings.open}<Ajustes onclose={() => (settings.open = false)} />{/if}

{#if volumeMenu.open}
  {@const m = volumeMenu.open}
  <VolumeMenu id={m.id} name={m.name} kind={m.kind} x={m.x} y={m.y} onclose={() => volumeMenu.close()} />
{/if}

<style>
  .app {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .app > :global(*:not(.banner)) {
    flex: 1;
    min-height: 0;
  }
  .splash {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 16px;
    color: var(--muted);
  }
</style>
