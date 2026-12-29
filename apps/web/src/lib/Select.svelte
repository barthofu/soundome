<script lang="ts">
  import { tick } from 'svelte';

  export interface SelectOption {
    value: string;
    label: string;
    disabled?: boolean;
  }

  interface Props {
    value?: string;
    options: SelectOption[];
    id?: string;
    ariaLabel?: string;
    title?: string;
    disabled?: boolean;
    active?: boolean;
    leadIcon?: string;
    fullWidth?: boolean;
    placeholder?: string;
    class?: string;
    onchange?: (value: string) => void;
  }

  let {
    value = $bindable(''),
    options,
    id = undefined,
    ariaLabel = undefined,
    title = undefined,
    disabled = false,
    active = false,
    leadIcon = undefined,
    fullWidth = false,
    placeholder = 'Select…',
    class: className = '',
    onchange = undefined,
  }: Props = $props();

  let open = $state(false);
  let triggerEl: HTMLButtonElement | undefined = $state();
  let menuEl: HTMLDivElement | undefined = $state();
  let menuLeft = $state(0);
  let menuTop = $state(0);
  let menuMinWidth = $state(0);
  let menuPositioned = $state(false);

  const listId = $props.id();

  let selectedOption = $derived(options.find((o) => o.value === value) ?? null);
  let displayLabel = $derived(selectedOption?.label ?? placeholder);

  function positionMenu() {
    if (!triggerEl || !menuEl) return;
    const tRect = triggerEl.getBoundingClientRect();
    const mRect = menuEl.getBoundingClientRect();
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const margin = 8;
    const gap = 4;

    menuMinWidth = Math.max(tRect.width, 140);

    let nextLeft = tRect.left;
    const width = Math.max(mRect.width, menuMinWidth);
    if (nextLeft + width > vw - margin) {
      nextLeft = Math.max(margin, tRect.right - width);
      if (nextLeft + width > vw - margin) {
        nextLeft = Math.max(margin, vw - width - margin);
      }
    }

    let nextTop = tRect.bottom + gap;
    if (nextTop + mRect.height > vh - margin && tRect.top - gap - mRect.height >= margin) {
      nextTop = tRect.top - gap - mRect.height;
    } else if (nextTop + mRect.height > vh - margin) {
      nextTop = Math.max(margin, vh - mRect.height - margin);
    }

    menuLeft = nextLeft;
    menuTop = nextTop;
    menuPositioned = true;
  }

  $effect(() => {
    if (!open) {
      menuPositioned = false;
      return;
    }
    void tick().then(() => {
      positionMenu();
      const selectedBtn = menuEl?.querySelector<HTMLButtonElement>('[aria-selected="true"]');
      const firstBtn = menuEl?.querySelector<HTMLButtonElement>('[role="option"]:not(:disabled)');
      (selectedBtn ?? firstBtn)?.focus({ preventScroll: true });
    });
  });

  $effect(() => {
    if (!open) return;

    function onPointerDown(e: PointerEvent) {
      const target = e.target as Node;
      if (triggerEl?.contains(target) || menuEl?.contains(target)) return;
      open = false;
    }

    function onScroll(e: Event) {
      if (menuEl && e.target instanceof Node && menuEl.contains(e.target)) return;
      open = false;
    }

    function onResize() {
      open = false;
    }

    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('scroll', onScroll, true);
    window.addEventListener('resize', onResize);

    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('scroll', onScroll, true);
      window.removeEventListener('resize', onResize);
    };
  });

  function toggle() {
    if (disabled) return;
    open = !open;
  }

  function selectValue(next: string) {
    value = next;
    open = false;
    onchange?.(next);
    triggerEl?.focus({ preventScroll: true });
  }

  function onTriggerKeydown(e: KeyboardEvent) {
    if (disabled) return;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      open = true;
    }
  }

  function onMenuKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape' || e.key === 'Tab') {
      e.preventDefault();
      e.stopPropagation();
      open = false;
      triggerEl?.focus({ preventScroll: true });
      return;
    }

    const buttons = menuEl
      ? Array.from(menuEl.querySelectorAll<HTMLButtonElement>('[role="option"]:not(:disabled)'))
      : [];
    if (buttons.length === 0) return;

    const idx = buttons.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      buttons[idx < 0 ? 0 : (idx + 1) % buttons.length].focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      buttons[idx <= 0 ? buttons.length - 1 : idx - 1].focus();
    } else if (e.key === 'Home') {
      e.preventDefault();
      buttons[0].focus();
    } else if (e.key === 'End') {
      e.preventDefault();
      buttons[buttons.length - 1].focus();
    }
  }
</script>

<div class="sd-select {className}" class:full-width={fullWidth}>
  <button
    {id}
    bind:this={triggerEl}
    type="button"
    class="sd-select-trigger"
    class:active
    class:open
    class:has-lead={!!leadIcon}
    role="combobox"
    aria-haspopup="listbox"
    aria-expanded={open}
    aria-controls={open ? listId : undefined}
    aria-label={ariaLabel}
    {title}
    {disabled}
    onclick={toggle}
    onkeydown={onTriggerKeydown}
  >
    {#if leadIcon}
      <i class="pxi pxi-{leadIcon} sd-select-lead" aria-hidden="true"></i>
    {/if}
    <span class="sd-select-label">{displayLabel}</span>
    <i class="pxi pxi-chevron-down sd-select-trail" class:rotated={open} aria-hidden="true"></i>
  </button>

  {#if open}
    <div
      id={listId}
      bind:this={menuEl}
      class="sd-select-menu"
      class:ready={menuPositioned}
      role="listbox"
      aria-label={ariaLabel ?? title ?? 'Options'}
      tabindex="-1"
      style:left={`${menuLeft}px`}
      style:top={`${menuTop}px`}
      style:min-width={`${menuMinWidth}px`}
      onkeydown={onMenuKeydown}
    >
      {#each options as opt (opt.value)}
        {@const selected = opt.value === value}
        <button
          type="button"
          class="sd-select-opt"
          class:selected
          role="option"
          aria-selected={selected}
          disabled={opt.disabled}
          onclick={() => selectValue(opt.value)}
        >
          <span class="sd-select-opt-label">{opt.label}</span>
          {#if selected}
            <i class="pxi pxi-check sd-select-check" aria-hidden="true"></i>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .sd-select {
    position: relative;
    display: inline-flex;
    min-width: 0;
  }
  .sd-select.full-width {
    display: flex;
    width: 100%;
  }

  .sd-select-trigger {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 36px;
    padding: 0 10px 0 12px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--text);
    font-family: inherit;
    font-size: 13px;
    font-weight: 500;
    text-align: left;
    cursor: pointer;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      border-color var(--motion-fast) var(--ease-out),
      color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
  }
  .sd-select.full-width .sd-select-trigger {
    background: var(--surface);
  }
  .sd-select-trigger.has-lead {
    padding-left: 10px;
  }
  .sd-select-trigger:hover:not(:disabled),
  .sd-select-trigger.open:not(:disabled) {
    background: var(--surface-2);
    border-color: var(--border-heavy);
  }
  .sd-select-trigger.active {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 45%, transparent);
    background: var(--accent-muted);
  }
  .sd-select-trigger:focus-visible {
    outline: none;
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }
  .sd-select-trigger:disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }

  .sd-select-lead {
    font-size: 16px;
    color: var(--muted-2);
    flex: 0 0 auto;
  }
  .sd-select-label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sd-select-trail {
    font-size: 15px;
    color: var(--muted-2);
    flex: 0 0 auto;
    transition: transform var(--motion-fast) var(--ease-out);
  }
  .sd-select-trail.rotated {
    transform: rotate(180deg);
  }

  .sd-select-menu {
    position: fixed;
    z-index: 1000;
    max-width: min(320px, calc(100vw - 16px));
    max-height: min(280px, calc(100dvh - 16px));
    overflow-y: auto;
    padding: 4px;
    border: 1px solid var(--float-border);
    border-radius: var(--radius-card);
    background: var(--float);
    color: var(--text);
    box-shadow: var(--float-shadow);
    outline: none;
    opacity: 0;
    transform: translateY(-2px);
    transition:
      opacity var(--motion-fast) var(--ease-out),
      transform var(--motion-fast) var(--ease-out);
  }
  .sd-select-menu.ready {
    opacity: 1;
    transform: translateY(0);
  }

  .sd-select-opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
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
  .sd-select-opt:hover:not(:disabled),
  .sd-select-opt:focus-visible:not(:disabled) {
    background: var(--surface-2);
    color: var(--text-bright);
    outline: none;
  }
  .sd-select-opt.selected {
    color: var(--accent);
  }
  .sd-select-opt:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }
  .sd-select-opt-label {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sd-select-check {
    font-size: 14px;
    color: var(--accent);
    flex: 0 0 auto;
  }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .sd-select-trigger {
      min-height: 44px;
      font-size: 15px;
    }
    .sd-select-opt {
      min-height: 40px;
      font-size: 14px;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .sd-select-trigger,
    .sd-select-trail,
    .sd-select-menu,
    .sd-select-opt {
      transition: none;
    }
  }
</style>
