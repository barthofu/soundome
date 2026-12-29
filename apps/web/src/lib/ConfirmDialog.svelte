<script lang="ts">
  import { confirmDialog } from './confirmDialog.svelte';

  let dialogEl: HTMLDialogElement | undefined = $state();

  $effect(() => {
    const active = confirmDialog.current;
    if (!dialogEl) return;
    if (active) {
      if (!dialogEl.open) dialogEl.showModal();
    } else if (dialogEl.open) {
      dialogEl.close();
    }
  });

  function onCancel(e: Event) {
    e.preventDefault();
    confirmDialog.settle(false);
  }

  function onBackdropClick(e: MouseEvent) {
    if (e.target !== dialogEl) return;
    const rect = dialogEl.getBoundingClientRect();
    if (
      e.clientX < rect.left ||
      e.clientX > rect.right ||
      e.clientY < rect.top ||
      e.clientY > rect.bottom
    ) {
      confirmDialog.settle(false);
    }
  }
</script>

<dialog
  bind:this={dialogEl}
  class="confirm-dialog"
  aria-labelledby="confirm-dialog-title"
  aria-describedby="confirm-dialog-desc"
  oncancel={onCancel}
  onclick={onBackdropClick}
>
  {#if confirmDialog.current}
    {@const d = confirmDialog.current}
    <div class="confirm-head">
      <div class="confirm-title-row">
        {#if d.danger || d.mode === 'alert'}
          <i
            class="pxi {d.danger ? 'pxi-warning-diamond' : 'pxi-square-alert'} confirm-icon"
            class:danger={d.danger}
            aria-hidden="true"
          ></i>
        {/if}
        <h3 id="confirm-dialog-title">{d.title}</h3>
      </div>
      <button
        type="button"
        class="confirm-close"
        aria-label="Close"
        onclick={() => confirmDialog.settle(false)}
      >
        <i class="pxi pxi-close" aria-hidden="true"></i>
      </button>
    </div>

    <p id="confirm-dialog-desc" class="confirm-msg">{d.message}</p>

    <div class="confirm-actions">
      {#if d.mode === 'confirm'}
        <button
          type="button"
          class="btn-cancel"
          onclick={() => confirmDialog.settle(false)}
        >
          {d.cancelLabel}
        </button>
        <button
          type="button"
          class={d.danger ? 'btn-delete' : 'btn-accent'}
          onclick={() => confirmDialog.settle(true)}
        >
          {d.confirmLabel}
        </button>
      {:else}
        <button
          type="button"
          class="btn-accent"
          onclick={() => confirmDialog.settle(true)}
        >
          {d.confirmLabel}
        </button>
      {/if}
    </div>
  {/if}
</dialog>

<style>
  .confirm-dialog {
    position: fixed;
    inset: auto;
    top: calc(var(--app-top, 0px) + var(--app-height, 100dvh) / 2);
    left: calc((100vw + var(--safe-left, 0px) - var(--safe-right, 0px)) / 2);
    transform: translate(-50%, -50%);
    margin: 0;
    width: min(440px, calc(100vw - var(--safe-left, 0px) - var(--safe-right, 0px) - 32px));
    max-height: calc(var(--app-height, 100dvh) - var(--safe-top, 0px) - var(--safe-bottom, 0px) - 32px);
    box-sizing: border-box;
    padding: 20px;
    border: 1px solid var(--float-border);
    border-radius: var(--radius-panel);
    background: var(--float);
    color: var(--text);
    box-shadow: var(--float-shadow);
  }
  .confirm-dialog::backdrop {
    background: var(--overlay);
  }

  .confirm-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 10px;
  }

  .confirm-title-row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .confirm-icon {
    font-size: 18px;
    color: var(--warning);
    flex: 0 0 auto;
  }
  .confirm-icon.danger {
    color: var(--error);
  }

  h3 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    letter-spacing: -0.015em;
    color: var(--text-bright);
  }

  .confirm-close {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-chip);
    background: transparent;
    color: var(--muted);
    font-size: 18px;
    cursor: pointer;
    flex: 0 0 auto;
  }
  .confirm-close:hover {
    background: var(--surface-2);
    color: var(--text-bright);
  }

  .confirm-msg {
    margin: 0 0 20px;
    font-size: 14px;
    line-height: 1.5;
    color: var(--muted);
    white-space: pre-line;
    overflow-wrap: anywhere;
  }

  .confirm-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
  .confirm-actions button {
    min-height: 36px;
    padding: 0 14px;
    font-size: 13px;
    font-weight: 500;
  }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .confirm-actions button {
      min-height: 44px;
    }
  }
</style>
