<script lang="ts">
  import Select from '../Select.svelte';

  interface Option {
    value: string;
    label: string;
  }

  interface Props {
    value: string;
    direction: 'asc' | 'desc';
    options: Option[];
    onChange?: (value: string) => void;
    onDirectionChange?: (dir: 'asc' | 'desc') => void;
  }

  let { value, direction, options, onChange, onDirectionChange }: Props = $props();

  function toggleDirection() {
    const newDir = direction === 'asc' ? 'desc' : 'asc';
    onDirectionChange?.(newDir);
  }
</script>

<div class="sort-controls">
  <Select
    value={value}
    options={options}
    leadIcon="sort-vertical"
    title="Sort by"
    ariaLabel="Sort by"
    onchange={(val) => onChange?.(val)}
  />

  <button
    class="sort-direction-btn"
    title={direction === 'asc' ? 'Ascending' : 'Descending'}
    onclick={toggleDirection}
    aria-label={direction === 'asc' ? 'Sort ascending' : 'Sort descending'}
  >
    <i class="pxi {direction === 'asc' ? 'pxi-arrow-up' : 'pxi-arrow-down'}" aria-hidden="true"></i>
  </button>
</div>

<style>
  .sort-controls {
    display: flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }

  .sort-direction-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    padding: 0;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius-control);
    background: transparent;
    color: var(--muted);
    font-size: 16px;
    cursor: pointer;
    flex-shrink: 0;
  }
  .sort-direction-btn:hover { background: var(--surface-2); color: var(--text-bright); }
  .sort-direction-btn:active { background: var(--surface-2); border-color: var(--border-heavy); }

  @media (max-width: 860px), (hover: none) and (pointer: coarse) {
    .sort-controls { min-width: 0; max-width: 100%; }
    .sort-direction-btn { width: 44px; height: 44px; }
  }
</style>
