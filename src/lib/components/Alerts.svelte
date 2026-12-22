<script lang="ts">
  /**
   * Os avisos de erro: o que houve, por quê e o que fazer. Ficam no alto à direita,
   * longe dos botões da chamada. Uma janelinha aberta trava o resto da tela, então ela
   * mostra os avisos dentro dela (`Dialog.svelte`), longe do X e do Salvar.
   */
  import { alerts } from "../alerts.svelte";
  import { PROBLEMS } from "../problems";
  import ExportButton from "./ExportButton.svelte";
  import Icon from "./Icon.svelte";

  /** Mais que isso taparia a chamada. Fechando um, aparece o seguinte. */
  const MAX = 2;
</script>

{#if alerts.list.length}
  <div class="alerts">
    {#each alerts.list.slice(0, MAX) as id (id)}
      {@const problem = PROBLEMS[id]}
      <div class="alert" role="alert">
        <span class="icon"><Icon name="alert" size={18} /></span>
        <div class="body">
          <strong>{problem.title}</strong>
          <p>{problem.why}</p>
          <p class="fix">{problem.fix}</p>
          {#if problem.report}<div class="action"><ExportButton /></div>{/if}
        </div>
        <button class="close" aria-label="Fechar aviso" title="Fechar aviso" onclick={() => alerts.close(id)}>
          <Icon name="x" size={16} />
        </button>
      </div>
    {/each}
    {#if alerts.list.length > MAX}
      <span class="more">E mais {alerts.list.length - MAX}: feche um pra ver.</span>
    {/if}
  </div>
{/if}

<style>
  .alerts {
    position: fixed;
    top: 72px;
    right: 16px;
    z-index: 40;
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(380px, calc(100vw - 32px));
  }
  :global(dialog) > .alerts {
    top: auto;
    right: auto;
    bottom: 16px;
    left: 16px;
  }
  .alert {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 12px;
    border: 1px solid #7a2338;
    border-radius: 12px;
    background: #2a0f17;
    color: var(--ink);
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
    text-align: left;
  }
  .icon {
    display: flex;
    color: var(--pink);
  }
  .body {
    flex: 1;
    min-width: 0;
  }
  strong {
    display: block;
    font-size: 14px;
  }
  p {
    margin: 4px 0 0;
    color: var(--muted);
    font-size: 13px;
  }
  .fix {
    color: var(--ink);
  }
  .action {
    margin-top: 10px;
  }
  .close {
    display: flex;
    padding: 4px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
  }
  .more {
    align-self: flex-end;
    padding: 2px 10px;
    border-radius: 99px;
    background: #2a0f17;
    color: var(--muted);
    font-size: 12px;
  }
</style>
