<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { focusOnMount } from '../actions.ts';
  import Column from './Column.svelte';
  import EmojiPicker from './EmojiPicker.svelte';
  import ColorPicker from './ColorPicker.svelte';
  import { texClass } from '../textures.ts';
  import { draggable, dropTargetForElements } from '@atlaskit/pragmatic-drag-and-drop/element/adapter';
  import { attachClosestEdge, extractClosestEdge } from '@atlaskit/pragmatic-drag-and-drop-hitbox/closest-edge';

  const ALL = '__all__';
  const cats = $derived(store.state?.categories ?? []);
  const active = $derived(
    store.activeCategory === ALL ? null : (cats.find(c => c.id === store.activeCategory) ?? cats[0]));
  const showingAll = $derived(store.activeCategory === ALL);
  const sortMode = $derived(store.settings['lists.sort'] ?? 'custom');

  /** "All" gathers every list across every category, ordered by the chosen mode. */
  const shown = $derived.by(() => {
    const lists = showingAll
      ? cats.flatMap(c => c.sublists.map(sl => ({ ...sl, category: c.name, categoryColor: c.color })))
      : (active?.sublists ?? []).map(sl => ({ ...sl, category: active!.name, categoryColor: active!.color }));
    if (sortMode === 'recent')
      return [...lists].sort((a, b) => (b.last_added_at ?? 0) - (a.last_added_at ?? 0));
    if (sortMode === 'open')
      return [...lists].sort((a, b) => (b.open_count ?? 0) - (a.open_count ?? 0));
    return lists;                       // custom: their own order
  });

  let addingCat = $state(false);
  let addingList = $state(false);
  let draft = $state('');
  let renamingCat = $state<string | null>(null);
  let renamingList = $state<string | null>(null);
  let picking = $state<{ id: string; x: number; y: number } | null>(null);
  let coloring = $state<{ kind: 'list' | 'category'; id: string; value: string | null;
                          texture?: string | null; scope?: 'card' | 'tag';
                          x: number; y: number } | null>(null);
  // Svelte only keeps CSS whose selectors it can see in the markup, so the reorder
  // indicator's edge has to live in state rather than being poked onto the DOM.
  let edges = $state<Record<string, string>>({});

  async function addCategory() {
    const name = draft.trim(); draft = ''; addingCat = false;
    if (!name) return;
    await api.post('/categories', { name });
    await store.load({ silent: true });
  }
  async function addSublist() {
    const name = draft.trim(); draft = ''; addingList = false;
    const cat = active ?? cats[0];
    if (!name || !cat) return;
    await api.post('/sublists', { categoryId: cat.id, name });
    await store.load({ silent: true });
  }
  const renameCategory = async (id: string, name: string) => {
    renamingCat = null;
    if (name.trim()) { await api.patch(`/categories/${id}`, { name: name.trim() }); await store.load({ silent: true }); }
  };
  const renameList = async (id: string, name: string) => {
    renamingList = null;
    if (name.trim()) { await api.patch(`/sublists/${id}`, { name: name.trim() }); await store.load({ silent: true }); }
  };
  const setEmoji = async (id: string, emoji: string | null) => {
    await api.patch(`/sublists/${id}`, { emoji }); await store.load({ silent: true });
  };
  async function setColor(kind: 'list' | 'category', id: string, color: string | null) {
    await api.patch(kind === 'list' ? `/sublists/${id}` : `/categories/${id}`, { color });
    await store.load({ silent: true });
  }
  async function setTexture(id: string, texture: string | null) {
    await api.patch(`/sublists/${id}`, { texture });
    await store.load({ silent: true });
  }
  async function setScope(id: string, color_scope: 'card' | 'tag') {
    await api.patch(`/sublists/${id}`, { color_scope });
    await store.load({ silent: true });
  }
  async function deleteList(id: string, name: string) {
    await api.del(`/sublists/${id}`);
    await store.load({ silent: true });
    store.showToast(`Deleted list “${name}”`, async () => {
      await api.patch(`/sublists/${id}`, { restore: true });
      await store.load({ silent: true });
    });
  }
  async function deleteCategory(id: string, name: string) {
    await api.del(`/categories/${id}`);
    store.activeCategory = null;
    await store.load({ silent: true });
    store.showToast(`Deleted category “${name}”`);
  }

  /** Lists drag onto a category tab to move, or onto each other to reorder. */
  function listDrag(node: HTMLElement, id: string) {
    return { destroy: draggable({
      element: node,
      getInitialData: () => ({ kind: 'sublist', sublistId: id }) as any,
      onDragStart: () => node.closest('.list')?.classList.add('list-dragging'),
      onDrop: () => node.closest('.list')?.classList.remove('list-dragging'),
    }) };
  }
  function listDrop(node: HTMLElement, id: string) {
    let current = id;
    const clean = dropTargetForElements({
      element: node,
      canDrop: ({ source }) => (source.data as any).kind === 'sublist'
        && (source.data as any).sublistId !== current,
      getData: ({ input, element }) =>
        attachClosestEdge({ kind: 'sublist-slot', sublistId: current } as any,
          { input, element, allowedEdges: ['left', 'right'] }),
      onDrag: ({ self }) => { edges = { ...edges, [current]: extractClosestEdge(self.data) ?? '' }; },
      onDragLeave: () => { edges = { ...edges, [current]: '' }; },
      onDrop: async ({ self, source }) => {
        const edge = extractClosestEdge(self.data);
        edges = { ...edges, [current]: '' };
        const order = shown.map(s => s.id).filter(x => x !== (source.data as any).sublistId);
        const at = order.indexOf(current) + (edge === 'right' ? 1 : 0);
        await api.patch(`/sublists/${(source.data as any).sublistId}`, {
          beforeId: order[at - 1] ?? null,
          afterId: order[at] ?? null,
          ...(showingAll ? {} : { categoryId: (active ?? cats[0])?.id }),
        });
        await store.load({ silent: true });
      },
    });
    return { update(next: string) { current = next; }, destroy: clean };
  }
  function catDrop(node: HTMLElement, categoryId: string) {
    return { destroy: dropTargetForElements({
      element: node,
      canDrop: ({ source }) => (source.data as any).kind === 'sublist',
      getData: () => ({ categoryId }) as any,
      onDragEnter: () => node.classList.add('tab-over'),
      onDragLeave: () => node.classList.remove('tab-over'),
      onDrop: async ({ source }) => {
        node.classList.remove('tab-over');
        await api.patch(`/sublists/${(source.data as any).sublistId}`, { categoryId });
        await store.load({ silent: true });
      },
    }) };
  }
</script>

<div class="cats">
  <div class="tabs">
    <button class="tab brut-flat" class:on={showingAll}
      onclick={() => (store.activeCategory = ALL)} title="Every list, across all categories">All</button>

    {#each cats as cat (cat.id)}
      {#if renamingCat === cat.id}
        <input class="mini" value={cat.name} use:focusOnMount
          onblur={(e) => renameCategory(cat.id, (e.target as HTMLInputElement).value)}
          onkeydown={(e) => { e.stopPropagation();
            if (e.key === 'Enter') renameCategory(cat.id, (e.currentTarget as HTMLInputElement).value);
            if (e.key === 'Escape') renamingCat = null; }} />
      {:else}
        <button class="tab brut-flat" class:on={!showingAll && cat.id === active?.id}
          class:tinted={!!cat.color}
          style:--cat={cat.color ? `var(--c-${cat.color})` : 'transparent'}
          use:catDrop={cat.id}
          onclick={() => (store.activeCategory = cat.id)}
          ondblclick={() => (renamingCat = cat.id)}
          oncontextmenu={(e) => {
            e.preventDefault();
            const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
            coloring = { kind: 'category', id: cat.id, value: cat.color, x: r.left, y: r.bottom + 5 };
          }}
          title="Double-click to rename · right-click for colour · drop a list here to move it"
          >{cat.name}</button>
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

    <div class="sort">
      <label for="lists-sort">sort</label>
      <select id="lists-sort" value={sortMode}
        onchange={(e) => store.setSetting('lists.sort', (e.target as HTMLSelectElement).value)}>
        <option value="custom">custom order</option>
        <option value="recent">recently added to</option>
        <option value="open">most unfinished</option>
      </select>
    </div>
  </div>

  <div class="lists">
    {#each shown as sl (sl.id)}
      <section class="list" aria-label={sl.name} class:tinted={!!sl.color}
        style:--list={sl.color ? `var(--c-${sl.color})` : 'transparent'}>
        <div class="head" use:listDrag={sl.id} use:listDrop={sl.id} data-edge={edges[sl.id] ?? ''}>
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

          {#if showingAll}
            <span class="from" class:tinted={!!sl.categoryColor}
              style:--cat={sl.categoryColor ? `var(--c-${sl.categoryColor})` : 'transparent'}>{sl.category}</span>
          {/if}
          <button class="swatch {texClass(sl.texture)}" title="Colour and texture — both flow to every item filed here"
            aria-label={`Colour for ${sl.name}`}
            style:background={sl.color ? `var(--c-${sl.color})` : 'transparent'}
            onclick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                              coloring = { kind: 'list', id: sl.id, value: sl.color,
                                           texture: sl.texture, scope: sl.color_scope,
                                           x: r.left - 70, y: r.bottom + 5 }; }}
          ></button>
          <span class="n">{sortMode === 'open' ? sl.open_count ?? 0 : sl.rows.length}</span>
          <button class="kill" title="Delete this list" aria-label={`Delete ${sl.name}`}
            onclick={() => deleteList(sl.id, sl.name)}>✕</button>
        </div>
        <div class="body">
          <Column column={sl} defaults={{ sublistId: sl.id }} />
        </div>
      </section>
    {/each}

    {#if cats.length}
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

{#if coloring}
  <ColorPicker x={coloring.x} y={coloring.y} value={coloring.value} texture={coloring.texture}
    scope={coloring.scope}
    title={coloring.kind === 'list' ? 'List colour' : 'Category badge'}
    onpick={(c) => setColor(coloring!.kind, coloring!.id, c)}
    onpicktexture={coloring.kind === 'list' ? (t) => setTexture(coloring!.id, t) : undefined}
    onpickscope={coloring.kind === 'list' ? (sc) => setScope(coloring!.id, sc) : undefined}
    onclose={() => (coloring = null)} />
{/if}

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
    padding: 5px 12px; border-radius: 6px; white-space: nowrap; color: var(--ink-soft);
  }
  .tab:hover { background: var(--accent); color: var(--accent-ink); }
  .tab.on { background: var(--ink); color: var(--paper); box-shadow: var(--lift) var(--lift) 0 var(--accent); }
  /* A category's colour marks the tab only. It deliberately does not reach the cards:
     lists already tint those, and two levels of tint would leave no signal. */
  .tab.tinted { background: var(--cat); color: var(--ink); }
  .tab.tinted.on { background: var(--ink); color: var(--paper); box-shadow: var(--lift) var(--lift) 0 var(--cat); }
  .tab.ghost { border: var(--bw) dashed var(--ink-faint); color: var(--ink-faint); font-weight: 500; background: none; }
  :global(.tab-over) { background: var(--accent) !important; color: var(--accent-ink) !important; }
  :global(.list-dragging) { opacity: .45; }

  .sort { margin-left: auto; display: flex; align-items: center; gap: 5px; }
  .sort label {
    font-family: var(--display); font-weight: 700; font-size: 10px;
    letter-spacing: .06em; text-transform: uppercase; color: var(--ink-faint);
  }
  .sort select {
    padding: 3px 6px; border: var(--bw) solid var(--line); border-radius: 6px;
    background: var(--surface); font-size: 11.5px; outline: none;
  }

  .lists { flex: 1 1 auto; display: flex; overflow-x: auto; min-height: 0; }
  .list {
    flex: 0 0 var(--col); min-width: 0;
    display: flex; flex-direction: column; min-height: 0;
    border-right: var(--bw) solid var(--line);
  }
  .head {
    position: relative;
    display: flex; align-items: center; gap: 6px;
    padding: 7px var(--gutter);
    border-bottom: var(--bw) solid var(--line);
    background: var(--surface);      /* the grid must not run behind a heading */
    cursor: grab;
  }
  .head:active { cursor: grabbing; }
  .head[data-edge='left']::before,
  .head[data-edge='right']::after {
    content: ''; position: absolute; top: 0; bottom: 0; width: 4px; background: var(--accent);
  }
  .head[data-edge='left']::before { left: -2px; }
  .head[data-edge='right']::after { right: -2px; }

  .emoji { width: 25px; height: 25px; flex: 0 0 auto; display: grid; place-items: center; font-size: 14px; border-radius: 6px; }
  .emoji:hover { background: var(--accent); }
  .name {
    flex: 1 1 auto; text-align: left; min-width: 0;
    font-family: var(--display); font-weight: 700; font-size: 13px;
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    padding: 1px 3px; margin: 0 -3px; border-radius: 4px; cursor: text;
  }
  .name:hover { background: color-mix(in srgb, var(--ink) 9%, transparent); }
  .from {
    font-family: var(--display); font-size: 9.5px; font-weight: 700;
    letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint);
    border: 1.5px solid var(--ink-faint); border-radius: 999px; padding: 0 5px;
  }
  .from.tinted { background: var(--cat); color: var(--ink); border-color: var(--line); }

  .swatch {
    width: 15px; height: 15px; flex: 0 0 auto;
    border: 1.5px solid var(--line); border-radius: 4px;
    transition: transform var(--t-fast) var(--spring);
  }
  .swatch:hover { transform: scale(1.2) rotate(-6deg); }

  /* A tinted list carries a spine down its edge, so the column is identifiable
     even when scrolled past its header. */
  .list.tinted { box-shadow: inset 4px 0 0 var(--list); }
  .n { font-family: var(--display); font-size: 11px; font-weight: 700; color: var(--ink-faint); }
  .kill {
    width: 18px; height: 18px; flex: 0 0 auto; display: grid; place-items: center;
    font-size: 11px; color: var(--ink-faint); border-radius: 4px;
    opacity: 0; transition: opacity var(--t-fast) var(--ease);
    pointer-events: none;
  }
  .head:hover .kill { opacity: 1; pointer-events: auto; }
  .kill:hover { background: var(--danger); color: #fff; }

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
    padding: 5px 11px; border-radius: 6px; color: var(--ink-soft); border-style: dashed;
  }
  .add-list:hover { background: var(--accent); color: var(--accent-ink); border-style: solid; }
  .empty { margin: 12px; font-size: 12px; color: var(--ink-faint); }
</style>
