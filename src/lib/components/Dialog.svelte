<script lang="ts">
  /**
   * Casca de toda janelinha: fundo escuro, título, botão de fechar e teclado.
   * É o `<dialog>` do navegador aberto com `showModal()`: fica por cima de
   * tudo e trava a tela de trás, então o Tab só anda aqui dentro.
   *
   * Quem usa decide o que fechar quer dizer: `onclose` é só o pedido (Esc, X
   * ou clique fora) e a janelinha continua aberta enquanto estiver na tela.
   */
  import { onMount, type Snippet } from "svelte";

  import Alerts from "./Alerts.svelte";
  import Icon from "./Icon.svelte";

  type Props = {
    title: string;
    /** Explicação curta embaixo do título. */
    subtitle?: string;
    /** Largura em px, se couber na janela. */
    width: number;
    /** Altura fixa em px, se couber. Sem ela, a do conteúdo. */
    height?: number;
    /** Formulário pequeno: sem a linha que separa o título. */
    compact?: boolean;
    onclose: () => void;
    children: Snippet;
  };
  let { title, subtitle, width, height, compact = false, onclose, children }: Props = $props();

  let root: HTMLDialogElement | undefined = $state();

  /** O aperto do mouse começou no fundo. Selecionar um texto e soltar fora
   * também vira um clique no fundo, e isso não é pedir pra fechar. */
  let fromOutside = false;

  onMount(() => {
    const opener = document.activeElement;
    root?.showModal();
    // Começa na janelinha em si, sem marcar botão nenhum. Quem quiser começar
    // num campo, foca nele depois.
    root?.focus();
    return () => {
      if (opener instanceof HTMLElement) opener.focus({ preventScroll: true });
    };
  });

  function onkeydown(e: KeyboardEvent) {
    if (e.key !== "Escape" || e.defaultPrevented) return;
    // Sem isto o navegador fecharia sozinho, sem perguntar nada.
    e.preventDefault();
    onclose();
  }
</script>

<svelte:window {onkeydown} />

<!-- Pelo teclado, quem faz o papel do clique fora é o Esc. -->
<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
<dialog
  bind:this={root}
  aria-label={title}
  tabindex="-1"
  closedby="none"
  onpointerdown={(e) => (fromOutside = e.target === e.currentTarget)}
  onclick={(e) => e.target === e.currentTarget && fromOutside && onclose()}
>
  <div
    class="panel"
    class:compact
    style:width="min({width}px, calc(100% - 32px))"
    style:height={height ? `min(${height}px, calc(100vh - 48px))` : null}
  >
    <header class:tall={subtitle}>
      <div>
        <h2>{title}</h2>
        {#if subtitle}<p>{subtitle}</p>{/if}
      </div>
      <button type="button" class="close" aria-label="Fechar" onclick={onclose}><Icon name="x" /></button>
    </header>
    {@render children()}
  </div>
  <!-- Os da tela de trás ficam travados enquanto esta estiver aberta. -->
  <Alerts />
</dialog>

<style>
  dialog {
    width: 100%;
    height: 100%;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    outline: none;
    background: rgba(6, 3, 5, 0.7);
    color: inherit;
  }
  dialog[open] {
    display: flex;
    align-items: center;
    justify-content: center;
  }
  /* Quem escurece é o próprio dialog, que cobre a janela toda. */
  dialog::backdrop {
    background: none;
  }
  .panel {
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border: 1px solid var(--line);
    border-radius: 14px;
    background: var(--side);
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 20px 24px 16px;
    border-bottom: 1px solid var(--line-soft);
  }
  .compact header {
    padding: 24px 24px 0;
    border-bottom: 0;
  }
  header.tall {
    align-items: flex-start;
  }
  header div {
    flex: 1;
  }
  h2 {
    margin: 0;
    font: 700 20px/1.2 var(--font-title);
  }
  p {
    margin: 6px 0 0;
    color: var(--muted);
    font-size: 13px;
  }
  .close {
    display: flex;
    padding: 6px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--muted);
  }
</style>
