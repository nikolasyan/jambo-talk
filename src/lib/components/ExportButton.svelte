<script lang="ts">
  /** "Exportar diagnóstico", com o resultado embaixo. */
  import { exportDiagnostics } from "../diagnostics";
  import Icon from "./Icon.svelte";

  let exporting = $state(false);
  let result = $state<{ file?: string; error?: string }>({});

  async function run() {
    exporting = true;
    result = {};
    try {
      result = { file: await exportDiagnostics() };
    } catch (e) {
      console.warn("[diagnóstico] exportar", e);
      result = { error: String(e) };
    } finally {
      exporting = false;
    }
  }
</script>

<button class="export" onclick={run} disabled={exporting}>
  <Icon name="download" size={16} />
  {exporting ? "Juntando…" : "Exportar diagnóstico"}
</button>
{#if result.file}
  <span class="done" role="status">Pronto: {result.file}, na pasta Downloads.</span>
{:else if result.error}
  <span class="error" role="alert">
    {result.error}. Confira se há espaço no disco e se a pasta Downloads existe, e tente de novo.
  </span>
{/if}

<style>
  .export {
    display: inline-flex;
    align-items: center;
    align-self: flex-start;
    gap: 8px;
    height: 34px;
    padding: 0 14px;
    border: 1px solid var(--line);
    border-radius: 99px;
    background: transparent;
    font-size: 13px;
    font-weight: 700;
  }
  .done,
  .error {
    display: block;
    margin-top: 6px;
    font-size: 13px;
  }
  .done {
    color: var(--muted);
  }
  .error {
    color: var(--pink);
  }
</style>
