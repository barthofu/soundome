<script lang="ts">
  let { text, query = '' }: { text: string; query?: string } = $props();

  let parts = $derived.by(() => {
    const q = query.trim();
    if (!q || !text) return [{ value: text, hit: false }];
    const lowerText = text.toLowerCase();
    const lowerQ = q.toLowerCase();
    const out: { value: string; hit: boolean }[] = [];
    let cursor = 0;
    while (cursor < text.length) {
      const idx = lowerText.indexOf(lowerQ, cursor);
      if (idx === -1) {
        out.push({ value: text.slice(cursor), hit: false });
        break;
      }
      if (idx > cursor) {
        out.push({ value: text.slice(cursor, idx), hit: false });
      }
      out.push({ value: text.slice(idx, idx + q.length), hit: true });
      cursor = idx + q.length;
    }
    return out;
  });
</script>

{#each parts as part, i (i + ':' + part.value)}
  {#if part.hit}
    <mark class="search-hl">{part.value}</mark>
  {:else}
    {part.value}
  {/if}
{/each}

<style>
  .search-hl {
    display: inline;
    padding: 0 2px;
    margin: 0 -1px;
    border-radius: 3px;
    background: #ffe047;
    color: #171717;
    font-weight: 600;
    box-shadow: 0 0 0 1px rgba(255, 224, 71, 0.35);
    transform-origin: center;
    animation: hl-pop 260ms cubic-bezier(0.22, 1.35, 0.36, 1) both;
  }

  @keyframes hl-pop {
    0% {
      opacity: 0.25;
      transform: scale(0.84);
      filter: brightness(1.18);
    }
    55% {
      opacity: 1;
      transform: scale(1.08);
    }
    100% {
      opacity: 1;
      transform: scale(1);
      filter: brightness(1);
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .search-hl {
      animation: none;
    }
  }
</style>
