<script lang="ts">
  import { tick } from 'svelte';
  import { contextMenu, type ContextMenuAction } from './contextMenu.svelte';

  let menuEl: HTMLDivElement | undefined = $state();
  let left = $state(0);
  let top = $state(0);
  let positioned = $state(false);

  const EDGE_MARGIN = 8;

  $effect(() => {
    const state = contextMenu.current;
    if (!state) {
      positioned = false;
      return;
    }

    positioned = false;
    left = state.x;
    top = state.y;

    void tick().then(() => {
      if (!menuEl || contextMenu.current !== state) return;
      const rect = menuEl.getBoundingClientRect();
      const vw = window.innerWidth;
      const vh = window.innerHeight;

      let nextLeft = state.x;
      let nextTop = state.y;

      if (nextLeft + rect.width > vw - EDGE_MARGIN) {
        nextLeft = Math.max(EDGE_MARGIN, state.x - rect.width);
        if (nextLeft + rect.width > vw - EDGE_MARGIN) {
          nextLeft = Math.max(EDGE_MARGIN, vw - rect.width - EDGE_MARGIN);
        }
      }
      if (nextTop + rect.height > vh - EDGE_MARGIN) {
        nextTop = Math.max(EDGE_MARGIN, state.y - rect.height);
        if (nextTop + rect.height > vh - EDGE_MARGIN) {
          nextTop = Math.max(EDGE_MARGIN, vh - rect.height - EDGE_MARGIN);
        }
      }

      left = nextLeft;
      top = nextTop;
      positioned = true;
      menuEl.focus({ preventScroll: true });
    });
  });

  $effect(() => {
    if (!contextMenu.current) return;

    function onPointerDown(e: PointerEvent) {
      if (menuEl && menuEl.contains(e.target as Node)) return;
      contextMenu.close();
    }

    function onScroll() {
      contextMenu.close();
    }

    function onResize() {
      contextMenu.close();
    }

    function onBlur() {
      contextMenu.close();
    }

    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onResize);
    window.addEventListener('blur', onBlur);

    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onResize);
      window.removeEventListener('blur', onBlur);
    };
  });

  function choose(action: ContextMenuAction) {
    if (action.disabled) return;
    contextMenu.close();
    action.onSelect();
  }

  function getMenuButtons(): HTMLButtonElement[] {
    if (!menuEl) return [];
    return Array.from(menuEl.querySelectorAll<HTMLButtonElement>('button[role^="menuitem"]:not(:disabled)'));
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      contextMenu.close();
      return;
    }

    const buttons = getMenuButtons();
    if (buttons.length === 0) return;

    const currentIdx = buttons.indexOf(document.activeElement as HTMLButtonElement);

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      const next = currentIdx < 0 ? 0 : (currentIdx + 1) % buttons.length;
      buttons[next].focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      const prev = currentIdx <= 0 ? buttons.length - 1 : currentIdx - 1;
      buttons[prev].focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      buttons[0].focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      buttons[buttons.length - 1].focus();
    }
  }
</script>

{#if contextMenu.current}
  {@const state = contextMenu.current}
  <div
    bind:this={menuEl}
    class="ctx-menu"
    class:ready={positioned}
    role="menu"
    aria-label={state.title ?? 'Context menu'}
    tabindex="-1"
    style:left={`${left}px`}
    style:top={`${top}px`}
    onkeydown={onKeydown}
    oncontextmenu={(e) => e.preventDefault()}
  >
    {#if state.title}
      <div class="ctx-title" title={state.title}>{state.title}</div>
    {/if}
    <div class="ctx-items">
      {#each state.items as item}
        {#if item.type === 'separator'}
          <div class="ctx-sep" role="separator"></div>
        {:else}
          <button
            type="button"
            class="ctx-item"
            class:danger={item.danger}
            class:pressed={item.pressed}
            role={item.pressed !== undefined ? 'menuitemcheckbox' : 'menuitem'}
            aria-checked={item.pressed !== undefined ? item.pressed : undefined}
            disabled={item.disabled}
            onclick={() => choose(item)}
          >
            {#if item.icon}
              <i class="pxi pxi-{item.icon} ctx-icon" aria-hidden="true"></i>
            {/if}
            <span class="ctx-label">{item.label}</span>
            {#if item.pressed}
              <i class="pxi pxi-check ctx-check" aria-hidden="true"></i>
            {/if}
          </button>
        {/if}
      {/each}
    </div>
  </div>
{/if}

<style>
  .ctx-menu {
    position: fixed;
    z-index: 1000;
    min-width: 196px;
    max-width: min(280px, calc(100vw - 16px));
    max-height: calc(100dvh - 16px);
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--float-border);
    border-radius: var(--radius-card);
    background: var(--float);
    color: var(--text);
    box-shadow: var(--float-shadow);
    outline: none;
    opacity: 0;
    transform: scale(0.97);
    transform-origin: top left;
    transition:
      opacity var(--motion-fast) var(--ease-out),
      transform var(--motion-fast) var(--ease-out);
  }
  .ctx-menu.ready {
    opacity: 1;
    transform: scale(1);
  }

  .ctx-title {
    padding: 6px 10px 7px;
    margin-bottom: 4px;
    border-bottom: 1px solid var(--border-soft);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.01em;
    color: var(--muted-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ctx-items {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .ctx-sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border-soft);
  }

  .ctx-item {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 34px;
    padding: 6px 10px;
    border: 0;
    border-radius: var(--radius-chip);
    background: transparent;
    color: var(--text);
    font: inherit;
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out);
  }

  .ctx-item:hover:not(:disabled),
  .ctx-item:focus-visible:not(:disabled) {
    background: var(--surface-2);
    color: var(--text-bright);
    outline: none;
  }

  .ctx-item.pressed {
    color: var(--accent);
  }
  .ctx-item.pressed:hover:not(:disabled),
  .ctx-item.pressed:focus-visible:not(:disabled) {
    color: var(--accent-2);
  }

  .ctx-item.danger {
    color: var(--error);
  }
  .ctx-item.danger:hover:not(:disabled),
  .ctx-item.danger:focus-visible:not(:disabled) {
    background: var(--error-bg);
    color: var(--error);
  }

  .ctx-item:disabled {
    opacity: 0.4;
    cursor: default;
  }

  .ctx-icon {
    font-size: 15px;
    color: var(--muted);
    flex: 0 0 auto;
  }
  .ctx-item:hover:not(:disabled) .ctx-icon,
  .ctx-item:focus-visible:not(:disabled) .ctx-icon {
    color: currentColor;
  }
  .ctx-item.pressed .ctx-icon,
  .ctx-item.danger .ctx-icon {
    color: currentColor;
  }

  .ctx-label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .ctx-check {
    font-size: 14px;
    color: var(--accent);
    flex: 0 0 auto;
  }

  @media (prefers-reduced-motion: reduce) {
    .ctx-menu,
    .ctx-item {
      transition: none;
    }
  }
</style>
