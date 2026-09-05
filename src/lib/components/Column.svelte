<script lang="ts">
  import { flip } from 'svelte/animate';
  import { store, type Column, type ContainerType } from '../store.svelte.ts';
  import { dropColumn } from '../dnd.ts';
  import { focusOnMount } from '../actions.ts';
  import ItemRow from './ItemRow.svelte';

  let { column, defaults = {} }:
    { column: Column; defaults?: Record<string, unknown> } = $props();

  let adding = $state(false);
  let draft = $state('');

  const reduced = typeof matchMedia !== 'undefined'
    && matchMedia('(prefers-reduced-motion: reduce)').matches;

  async function commit() {
    const title = draft.trim();
    draft = '';
    if (!title) { adding = false; return; }
    await store.create({
      title,
      containerType: column.containerType,
      containerId: column.containerId,
      ...defaults,
    });
    // stay open so a run of items can be typed without reaching for the mouse
  }
</script>

<!-- Double-click empty space to add, or use the + that sits where the list ends. -->
<div
  class="col"
  use:dropColumn={{ kind: 'column', containerType: column.containerType, containerId: column.containerId }}
  ondblclick={(e) => { if (e.target === e.currentTarget) adding = true; }}
  role="list"
>
  <ul class="rows">
    {#each column.rows as row, i (row.placementId)}
      <li animate:flip={{ duration: reduced ? 0 : 220 }} class="slot">
        <ul class="bare">
          <ItemRow {row} index={i}
            containerType={column.containerType} containerId={column.containerId} />
        </ul>
      </li>
    {/each}
  </ul>

  {#if adding}
    <input
      class="draft"
      placeholder="What needs doing?"
      bind:value={draft}
      use:focusOnMount
      onblur={() => { commit(); adding = false; }}
      onkeydown={(e) => {
        if (e.key === 'Enter') { e.preventDefault(); commit(); }
        if (e.key === 'Escape') { draft = ''; adding = false; }
      }}
    />
  {:else}
    <button class="add" onclick={() => (adding = true)} aria-label="Add an item">+</button>
  {/if}
</div>

<style>
  .col { display: flex; flex-direction: column; min-height: 100%; padding-bottom: 6px; }
  .rows, .bare { list-style: none; margin: 0; padding: 0; }
  .slot { list-style: none; }

  :global(.col.is-over) { background: var(--accent-wash); }

  .draft {
    margin: 2px var(--gutter) 0;
    padding: 2px 4px;
    background: var(--surface);
    border: 1px solid var(--accent);
    border-radius: 3px;
    outline: none;
  }

  .add {
    align-self: flex-start;
    margin: 1px var(--gutter);
    padding: 1px 5px;
    color: var(--ink-faint);
    font-size: 14px; line-height: 1.2;
    border-radius: 3px;
    opacity: 0;
    transition: opacity var(--t-fast) var(--ease);
  }
  /* The + sits where the list ends and appears on approach, so it never
     competes with the items themselves. */
  .col:hover .add, .add:focus-visible { opacity: 1; }
</style>
