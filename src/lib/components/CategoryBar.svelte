<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { focusOnMount } from '../actions.ts';
  import Column from './Column.svelte';
  import EmojiPicker from './EmojiPicker.svelte';
  import { draggable, dropTargetForElements } from '@atlaskit/pragmatic-drag-and-drop/element/adapter';

  const cats = $derived(store.state?.categories ?? []);
  const active = $derived(cats.find(c => c.id === store.activeCategory) ?? cats[0]);

  let addingCat = $state(false);
  let addingList = $state(false);
  let draft = $state('');
  let renamingCat = $state<string | null>(null);
  let renamingList = $state<string | null>(null);
  let picking = $state<{ id: string; x: number; y: number } | null>(null);

  async function addCategory() {
    const name = draft.trim(); draft = ''; addingCat = false;
    if (!name) return;
    await api.post('/categories', { name });
    await store.load({ silent: true });
  }
  async function addSublist() {
    const name = draft.trim(); draft = ''; addingList = false;
    if (!name || !active) return;
    await api.post('/sublists', { categoryId: active.id, name });
    await store.load({ silent: true });
  }
  async function renameCategory(id: string, name: string) {
    renamingCat = null;
    if (name.trim()) { await api.patch(`/categories/${id}`, { name: name.trim() }); await store.load({ silent: true }); }
  }
  async function renameList(id: string, name: string) {
    renamingList = null;
    if (name.trim()) { await api.patch(`/sublists/${id}`, { name: name.trim() }); await store.load({ silent: true }); }
  }
  async function setEmoji(id: string, emoji: string | null) {
    await api.patch(`/sublists/${id}`, { emoji });
    await store.load({ silent: true });
  }
  async function moveList(sublistId: string, categoryId: string) {
    await api.patch(`/sublists/${sublistId}`, { categoryId });
    await store.load({ silent: true });
  }

  /** A whole list can be dragged onto another category's tab to move it there. */
  function listDrag(node: HTMLElement, id: string) {
    const clean = draggable({
      element: node,
      getInitialData: () => ({ kind: 'sublist', sublistId: id }) as any,
      onDragStart: () => node.classList.add('list-dragging'),
      onDrop: () => node.classList.remove('list-dragging'),
    });
    return { destroy: clean };
  }
  function catDrop(node: HTMLElement, categoryId: string) {
    const clean = dropTargetForElements({
      element: node,
      canDrop: ({ source }) => (source.data as any).kind === 'sublist',
      getData: () => ({ categoryId }) as any,
      onDragEnter: () => node.classList.add('tab-over'),
      onDragLeave: () => node.classList.remove('tab-over'),
      onDrop: ({ source }) => {
        node.classList.remove('tab-over');
        moveList((source.data as any).sublistId, categoryId);
      },
    });
    return { destroy: clean };
  }
</script>

<div class="cats">
  <div class="tabs">
    {#each cats as cat (cat.id)}
      {#if renamingCat === cat.id}
        <input class="mini" value={cat.name} use:focusOnMount
          onblur={(e) => renameCategory(cat.id, (e.target as HTMLInputElement).value)}
          onkeydown={(e) => { e.stopPropagation();
            if (e.key === 'Enter') renameCategory(cat.id, (e.currentTarget as HTMLInputElement).value);
            if (e.key === 'Escape') renamingCat = null; }} />
      {:else}
        <button class="tab brut-flat" class:on={cat.id === active?.id}
          use:catDrop={cat.id}
          onclick={() => (store.activeCategory = cat.id)}
          ondblclick={() => (renamingCat = cat.id)}
          title="Double-click to rename · drop a list here to move it">{cat.name}</button>
      {/if}
    {/each}

    {#if addingCat}
      <input class="mini" placeholder="Category…" bind:value={draft} use:focusOnMount
        onblur={addCategory}
        onkeydown={(e) => { e.stopPropagation();
          if (e.key === 'Enter') addCategory();
          if (e.key === 'Escape') { draft = ''; addingCat = false; } }} />
    {:else}
      <button class="tab ghost" onclick={() => (addingCat = true)}>+ category</button>
    {/if}
  </div>

  <div class="lists">
    {#each active?.sublists ?? [] as sl (sl.id)}
      <section class="list" aria-label={sl.name}>
        <div class="head" use:listDrag={sl.id}>
          <button class="emoji brut-flat" title="Choose an emoji"
            onclick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                              picking = { id: sl.id, x: r.left, y: r.bottom + 5 }; }}>
            {sl.emoji ?? '＋'}
          </button>

          {#if renamingList === sl.id}
            <input class="mini grow" value={sl.name} use:focusOnMount
              onblur={(e) => renameList(sl.id, (e.target as HTMLInputElement).value)}
              onkeydown={(e) => { e.stopPropagation();
                if (e.key === 'Enter') renameList(sl.id, (e.currentTarget as HTMLInputElement).value);
                if (e.key === 'Escape') renamingList = null; }} />
          {:else}
            <button class="name" onclick={() => (renamingList = sl.id)} title="Click to rename">{sl.name}</button>
          {/if}

          <span class="n">{sl.rows.length}</span>
        </div>
        <div class="body">
          <!-- Dragging out of here onto a day COPIES: filing and scheduling are
               different statements. Dragging to another list MOVES. -->
          <Column column={sl} defaults={{ sublistId: sl.id }} />
        </div>
      </section>
    {/each}

    {#if active}
      {#if addingList}
        <input class="mini list-add" placeholder="List name…" bind:value={draft} use:focusOnMount
          onblur={addSublist}
          onkeydown={(e) => { e.stopPropagation();
            if (e.key === 'Enter') addSublist();
            if (e.key === 'Escape') { draft = ''; addingList = false; } }} />
      {:else}
        <button class="add-list brut-flat" onclick={() => (addingList = true)}>+ list</button>
      {/if}
    {:else}
      <p class="empty">Add a category to start filing things.</p>
    {/if}
  </div>
</div>

{#if picking}
  <EmojiPicker x={picking.x} y={picking.y}
    onpick={(e) => setEmoji(picking!.id, e)}
    onclose={() => (picking = null)} />
{/if}

<style>
  .cats { flex: 1 1 auto; display: flex; flex-direction: column; min-width: 0; min-height: 0; }

  .tabs {
    display: flex; align-items: center; gap: 6px;
    padding: 7px 12px; flex: 0 0 auto; overflow-x: auto;
    border-bottom: var(--bw) solid var(--line);
    background: var(--surface);
  }
  .tab {
    font-family: var(--display); font-weight: 700; font-size: 12.5px;
    padding: 4px 11px; border-radius: 6px; white-space: nowrap;
    color: var(--ink-soft);
  }
  .tab:hover { background: var(--accent); color: var(--accent-ink); }
  .tab.on {
    background: var(--ink); color: var(--paper);
    box-shadow: var(--lift) var(--lift) 0 var(--accent);
  }
  .tab.ghost {
    border: var(--bw) dashed var(--ink-faint); color: var(--ink-faint);
    font-weight: 500; background: none;
  }
  :global(.tab-over) { background: var(--accent) !important; color: var(--accent-ink) !important; }
  :global(.list-dragging) { opacity: .5; }

  .lists { flex: 1 1 auto; display: flex; overflow-x: auto; min-height: 0; }
  .list {
    flex: 0 0 var(--col); display: flex; flex-direction: column; min-height: 0;
    border-right: var(--bw) solid var(--line);
  }
  .head {
    display: flex; align-items: center; gap: 6px;
    padding: 7px var(--gutter);
    border-bottom: var(--bw) solid var(--line);
    cursor: grab;
  }
  .head:active { cursor: grabbing; }
  .emoji {
    width: 24px; height: 24px; flex: 0 0 auto;
    display: grid; place-items: center; font-size: 13px; border-radius: 6px;
  }
  .emoji:hover { background: var(--accent); }
  .name {
    flex: 1 1 auto; text-align: left; min-width: 0;
    font-family: var(--display); font-weight: 700; font-size: 12.5px;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    padding: 1px 3px; margin: 0 -3px; border-radius: 4px; cursor: text;
  }
  .name:hover { background: color-mix(in srgb, var(--ink) 9%, transparent); }
  .n { font-family: var(--display); font-size: 11px; font-weight: 700; color: var(--ink-faint); }

  .body { flex: 1 1 auto; overflow-y: auto; padding-top: 8px; }

  .mini {
    padding: 3px 7px; width: 150px;
    border: var(--bw) solid var(--accent); border-radius: 6px;
    background: var(--surface); font-size: 12.5px; outline: none;
  }
  .mini.grow { flex: 1 1 auto; width: auto; min-width: 0; }
  .list-add { align-self: flex-start; margin: 10px; }
  .add-list {
    align-self: flex-start; margin: 10px;
    font-family: var(--display); font-weight: 500; font-size: 12px;
    padding: 4px 10px; border-radius: 6px; color: var(--ink-soft);
    border-style: dashed;
  }
  .add-list:hover { background: var(--accent); color: var(--accent-ink); border-style: solid; }
  .empty { margin: 12px; font-size: 12px; color: var(--ink-faint); }
</style>
