<script lang="ts">
  /**
   * Liga o front ao Rust e escolhe a tela: entrada na primeira vez, canais
   * depois. O áudio de quem está na chamada toca aqui, fora das telas, pra
   * não cortar quando você troca de canal na barra.
   */
  import { onMount } from "svelte";

  import { onSignal } from "./lib/api";
  import Brand from "./lib/components/Brand.svelte";
  import RemoteAudio from "./lib/components/RemoteAudio.svelte";
  import { call } from "./lib/stores/call.svelte";
  import { group } from "./lib/stores/group.svelte";
  import { profile } from "./lib/stores/profile.svelte";
  import Canais from "./screens/Canais.svelte";
  import Entrar from "./screens/Entrar.svelte";

  let ready = $state(false);
  let fatal = $state<string | null>(null);

  onMount(async () => {
    try {
      await onSignal((s) => call.handleSignal(s.from, s.payload));
      await group.init();
      await profile.load();
    } catch (e) {
      fatal = String(e);
    } finally {
      ready = true;
    }
  });

  // Toda vez que a lista de membros muda, abre ou fecha conexões de voz.
  $effect(() => {
    call.reconcile(group.members);
  });
</script>

{#if !ready}
  <div class="splash">
    <Brand size={48} stacked />
    <p>Conectando…</p>
  </div>
{:else if fatal}
  <div class="splash">
    <Brand size={48} stacked />
    <p role="alert">{fatal}</p>
  </div>
{:else if !profile.name}
  <Entrar />
{:else}
  <Canais />
{/if}

{#each Object.entries(call.remote) as [id, stream] (id)}
  <RemoteAudio {stream} muted={call.deafened} />
{/each}

<style>
  .splash {
    height: 100%;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 16px;
    color: var(--muted);
  }
</style>
