<script lang="ts">
  import { flip } from 'svelte/animate';
  import { store, type Column } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dropColumn } from '../dnd.ts';
  import { focusOnMount } from '../actions.ts';
  import { parse, formatTime } from '$shared/parse.ts';
  import { prettyDate } from '../dates.ts';
  import ItemRow from './ItemRow.svelte';

  let { column, defaults = {} }: { column: Column; defaults?: Record<string, unknown> } = $props();

  let adding = $state(false);
  let draft = $state('');

  const reduced = typeof matchMedia !== 'undefined'
    && matchMedia('(prefers-reduced-motion: reduce)').matches;

  // Inline adding runs the same parse as ⌘K, so "call bank 4pm #admin !urgent"
  // works wherever you type it. The preview shows what it caught before you commit.
  const preview = $derived(draft.trim() ? parse(draft, new Date()) : null);

  async function commit() {
    const text = draft.trim();
    draft = '';
    if (!text) { adding = false; return; }
    await api.post('/capture/commit', {
      text,
      containerType: column.containerType,
      containerId: column.containerId,
      defaults,
    });
    await store.load({ silent: true });
  }
</script>

<div
  class="col"
  use:dropColumn={{ kind: 'column', containerType: column.containerType, containerId: column.containerId }}
  ondblclick={(e) => { if (e.target === e.currentTarget) adding = true; }}
  role="list"
>
  <ul class="rows">
    {#each column.rows as row, i (row.placementId)}
      <li animate:flip={{ duration: reduced ? 0 : 240 }} class="slot">
        <ul class="bare">
          <ItemRow {row} index={i}
            containerType={column.containerType} containerId={column.containerId} />
        </ul>
      </li>
    {/each}
  </ul>

  {#if adding}
    <div class="draft-wrap">
      <input
        class="draft"
        placeholder="Task, 4pm, #tag…"
        bind:value={draft}
        use:focusOnMount
        onblur={() => { commit(); adding = false; }}
        onkeydown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') { e.preventDefault(); commit(); }
          if (e.key === 'Escape') { draft = ''; adding = false; }
        }}
      />
      {#if preview && preview.chips.length}
        <div class="chips">
          {#each preview.chips as c}
            <span class="chip">
              {c.kind === 'date' ? prettyDate(String(c.value))
               : c.kind === 'time' ? formatTime(String(c.value))
               : c.kind === 'tag' ? `#${c.label}` : c.label}
            </span>
          {/each}
        </div>
      {/if}
    </div>
  {:else}
    <button class="add" onclick={() => (adding = true)} aria-label="Add an item">+ add</button>
  {/if}
</div>

<style>
  .col { display: flex; flex-direction: column; min-height: 100%; padding-bottom: 10px; }
  .rows, .bare { list-style: none; margin: 0; padding: 0; }
  .slot { list-style: none; }

  :global(.col.is-over) {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    box-shadow: inset 0 0 0 var(--bw) var(--accent);
  }

  .draft-wrap { margin: 0 var(--gutter); }
  .draft {
    width: 100%; padding: 5px 7px;
    background: var(--surface); color: var(--ink);
    border: var(--bw) solid var(--accent); border-radius: 5px;
    box-shadow: var(--lift) var(--lift) 0 var(--accent);
    font-size: 13.5px; outline: none;
  }
  .chips { display: flex; flex-wrap: wrap; gap: 3px; margin-top: 5px; }
  .chip {
    font-size: 10.5px; padding: 1px 5px; border-radius: 999px;
    background: var(--accent); color: var(--accent-ink); font-weight: 500;
  }

  .add {
    align-self: flex-start; margin: 2px var(--gutter);
    font-family: var(--display); font-weight: 500; font-size: 11.5px;
    padding: 3px 9px; border-radius: 6px;
    color: var(--ink-faint);
    border: 1.5px dashed var(--ink-faint);
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease), background var(--t-fast) var(--ease),
                color var(--t-fast) var(--ease), border-color var(--t-fast) var(--ease);
  }
  .col:hover .add, .add:focus-visible { opacity: 1; }
  .add:hover {
    background: var(--accent); color: var(--accent-ink);
    border-color: var(--accent); border-style: solid;
  }
</style>
