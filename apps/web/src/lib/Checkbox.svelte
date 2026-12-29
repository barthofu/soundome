<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    checked?: boolean;
    disabled?: boolean;
    id?: string;
    label?: string;
    ariaLabel?: string;
    class?: string;
    onchange?: (checked: boolean) => void;
    children?: Snippet;
  }

  let {
    checked = $bindable(false),
    disabled = false,
    id = undefined,
    label = undefined,
    ariaLabel = undefined,
    class: className = '',
    onchange = undefined,
    children = undefined,
  }: Props = $props();

  function handleChange(e: Event) {
    const next = (e.currentTarget as HTMLInputElement).checked;
    checked = next;
    onchange?.(next);
  }
</script>

<label class="sd-check {className}" class:disabled>
  <input
    {id}
    type="checkbox"
    class="sd-check-input"
    checked={checked}
    {disabled}
    aria-label={ariaLabel}
    onchange={handleChange}
  />
  <span class="sd-check-box" class:checked aria-hidden="true">
    {#if checked}
      <i class="pxi pxi-check"></i>
    {/if}
  </span>
  {#if children}
    <span class="sd-check-label">{@render children()}</span>
  {:else if label}
    <span class="sd-check-label">{label}</span>
  {/if}
</label>

<style>
  .sd-check {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 8px;
    cursor: pointer;
    user-select: none;
    -webkit-user-select: none;
    color: var(--text);
    font-size: inherit;
    line-height: 1.3;
  }
  .sd-check.disabled {
    opacity: 0.48;
    cursor: not-allowed;
  }

  .sd-check-input {
    position: absolute;
    opacity: 0;
    width: 1px;
    height: 1px;
    margin: 0;
    pointer-events: none;
  }

  .sd-check-box {
    display: inline-grid;
    place-items: center;
    width: 18px;
    height: 18px;
    flex: 0 0 auto;
    border: 1px solid var(--border-heavy);
    border-radius: 5px;
    background: var(--surface);
    color: var(--on-accent);
    font-size: 13px;
    transition:
      background-color var(--motion-fast) var(--ease-out),
      border-color var(--motion-fast) var(--ease-out),
      box-shadow var(--motion-fast) var(--ease-out);
  }

  .sd-check:not(.disabled):hover .sd-check-box:not(.checked) {
    background: var(--surface-2);
    border-color: var(--text-disabled);
  }

  .sd-check-box.checked {
    background: var(--accent);
    border-color: var(--accent);
  }

  .sd-check-input:focus-visible + .sd-check-box {
    border-color: var(--accent);
    box-shadow: var(--focus-ring);
  }

  .sd-check-label {
    min-width: 0;
  }

  @media (prefers-reduced-motion: reduce) {
    .sd-check-box {
      transition: none;
    }
  }
</style>
