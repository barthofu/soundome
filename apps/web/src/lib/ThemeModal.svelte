<script lang="ts">
  import { THEMES, setThemePreference, theme, type ThemePreference } from './theme.svelte';

  interface Props {
    open: boolean;
    onClose: () => void;
  }
  let { open, onClose }: Props = $props();

  let dialogEl: HTMLDialogElement | undefined = $state(undefined);

  $effect(() => {
    if (!dialogEl) return;
    if (open) {
      if (!dialogEl.open) dialogEl.showModal();
    } else {
      if (dialogEl.open) dialogEl.close();
    }
  });

  function pick(pref: ThemePreference) {
    setThemePreference(pref);
  }
</script>

<dialog
  bind:this={dialogEl}
  onclose={onClose}
  onclick={(e) => { if (e.target === dialogEl) onClose(); }}
  onkeydown={(e) => { if (e.key === 'Escape') onClose(); }}
  class="theme-dialog"
  aria-labelledby="theme-dialog-title"
>
  <div class="dialog-header">
    <h2 id="theme-dialog-title">Theme</h2>
    <button class="dialog-close" onclick={onClose} aria-label="Close">
      <i class="pxi pxi-close" aria-hidden="true"></i>
    </button>
  </div>

  <div class="dialog-body">
    <button
      class="theme-row auto-row"
      class:active={theme.preference === 'auto'}
      aria-pressed={theme.preference === 'auto'}
      onclick={() => pick('auto')}
    >
      <span class="swatch-pair" aria-hidden="true">
        <span class="swatch" style="background: #ffffff"></span>
        <span class="swatch" style="background: #000000"></span>
        <span class="swatch" style="background: #a86af4"></span>
      </span>
      <span class="theme-meta">
        <span class="theme-name">Auto</span>
        <span class="theme-desc">Light 07:00–19:00, Dark at night</span>
      </span>
      {#if theme.preference === 'auto'}
        <i class="pxi pxi-check check-icon" aria-hidden="true"></i>
      {/if}
    </button>

    <div class="theme-grid" role="group" aria-label="Color themes">
      {#each THEMES as item}
        {@const selected = theme.preference === item.id}
        <button
          class="theme-row"
          class:active={selected}
          aria-pressed={selected}
          onclick={() => pick(item.id)}
        >
          <span class="swatch-pair" aria-hidden="true">
            {#each item.swatches as color}
              <span class="swatch" style="background: {color}"></span>
            {/each}
          </span>
          <span class="theme-meta">
            <span class="theme-name">{item.label}</span>
            <span class="theme-scheme">{item.scheme}</span>
          </span>
          {#if selected}
            <i class="pxi pxi-check check-icon" aria-hidden="true"></i>
          {/if}
        </button>
      {/each}
    </div>
  </div>
</dialog>

<style>
  .theme-dialog {
    position: fixed;
    top: calc(var(--app-top, 0px) + 16px);
    bottom: auto;
    margin: 0 auto;
    width: min(520px, calc(100vw - 32px));
    max-height: calc(var(--app-height, 100dvh) - 32px);
    padding: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    box-sizing: border-box;
    background: var(--float);
    border: 1px solid var(--float-border);
    border-radius: var(--radius-panel);
    box-shadow: var(--float-shadow);
    color: var(--text);
    font-family: var(--font-body);
  }
  .theme-dialog::backdrop { background: var(--overlay); }
  .theme-dialog[open] { animation: theme-in var(--motion-normal) var(--ease-out); }
  .theme-dialog[open]::backdrop { animation: theme-backdrop-in var(--motion-fast) var(--ease-out); }
  @keyframes theme-in {
    from { opacity: 0; translate: 0 8px; }
    to { opacity: 1; translate: 0 0; }
  }
  @keyframes theme-backdrop-in {
    from { opacity: 0; }
    to { opacity: 1; }
  }
  @media (prefers-reduced-motion: reduce) {
    .theme-dialog[open],
    .theme-dialog[open]::backdrop { animation: none; }
  }

  .dialog-header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 16px 16px 14px 20px;
    background: var(--float);
    border-bottom: 1px solid var(--border);
  }
  .dialog-header h2 {
    margin: 0;
    font-size: 18px;
    line-height: 1.3;
  }
  .dialog-close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--radius-control);
    background: none;
    color: var(--muted);
    font-size: 16px;
    cursor: pointer;
  }
  .dialog-close:hover { background: var(--surface-2); color: var(--text-bright); }
  .dialog-close:active { border-color: var(--border-heavy); }

  .dialog-body {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 16px 20px 20px;
  }

  .theme-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  @media (max-width: 480px) {
    .theme-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  .theme-row {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 48px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius-control);
    background: var(--surface);
    color: var(--text);
    font-family: inherit;
    text-align: left;
    cursor: pointer;
    transition: background var(--motion-fast) var(--ease-out), border-color var(--motion-fast) var(--ease-out);
  }
  .theme-row:hover {
    background: var(--surface-2);
    border-color: var(--border-strong);
  }
  .theme-row.active {
    border-color: var(--accent);
    background: var(--accent-muted);
  }

  .swatch-pair {
    display: inline-flex;
    align-items: center;
    flex-shrink: 0;
  }
  .swatch {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid var(--border-heavy);
  }
  .swatch + .swatch {
    margin-left: -4px;
  }

  .theme-meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
  }
  .theme-name {
    font-size: 14px;
    font-weight: 500;
    color: var(--text-bright);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .theme-desc,
  .theme-scheme {
    font-size: 12px;
    color: var(--muted-2);
  }
  .theme-scheme {
    font-family: var(--font-mono);
    text-transform: uppercase;
    font-size: 10px;
    letter-spacing: 0.06em;
  }

  .check-icon {
    flex-shrink: 0;
    font-size: 16px;
    color: var(--accent);
  }

  :global(:root:is([data-theme='glassy'], [data-theme='glassy-light'])) .theme-dialog {
    -webkit-backdrop-filter: blur(28px) saturate(160%);
    backdrop-filter: blur(28px) saturate(160%);
  }
  :global(:root[data-theme='glassy']) .dialog-header {
    background: rgba(16, 16, 16, 0.78);
    -webkit-backdrop-filter: blur(20px) saturate(140%);
    backdrop-filter: blur(20px) saturate(140%);
  }
  :global(:root[data-theme='glassy-light']) .dialog-header {
    background: rgba(255, 255, 255, 0.82);
    -webkit-backdrop-filter: blur(20px) saturate(140%);
    backdrop-filter: blur(20px) saturate(140%);
  }
  :global(:root:is([data-theme='glassy'], [data-theme='glassy-light'])) .theme-row {
    box-shadow: var(--rim);
  }
</style>
