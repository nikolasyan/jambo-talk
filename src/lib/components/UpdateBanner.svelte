<script lang="ts">
  /** Faixa no topo quando uma versão nova já foi baixada. */
  import { call } from "../stores/call.svelte";
  import { updates } from "../stores/updates.svelte";
  import Icon from "./Icon.svelte";
</script>

{#if updates.ready}
  <div class="banner" role="status">
    <Icon name="download" size={18} />
    <span>
      A versão {updates.version} do Jambo Talk chegou.
      {call.channel ? "Reinicie quando sair da chamada." : "Reinicie pra usar."}
    </span>
    {#if updates.error}<span class="error">{updates.error}</span>{/if}
    <button onclick={() => updates.installNow()} disabled={updates.installing}>
      {updates.installing ? "Instalando…" : "Reiniciar agora"}
    </button>
  </div>
{/if}

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 16px;
    background: var(--jambo-deep);
    color: #fff;
    font-size: 13px;
  }
  span {
    flex: 1;
  }
  .error {
    flex: 0 1 auto;
    color: var(--pink-soft);
  }
  button {
    height: 30px;
    padding: 0 14px;
    border: 0;
    border-radius: 99px;
    background: #fff;
    color: var(--jambo-deep);
    font-weight: 700;
  }
</style>
