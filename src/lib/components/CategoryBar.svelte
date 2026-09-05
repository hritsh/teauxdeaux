<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { focusOnMount } from '../actions.ts';
  import Column from './Column.svelte';

  const cats = $derived(store.state?.categories ?? []);
  const active = $derived(cats.find(c => c.id === store.activeCategory) ?? cats[0]);

  let collapsed = $state(false);
  let addingCat = $state(false);
  let addingList = $state(false);
  let draft = $state('');

  async function addCategory() {
    const name = draft.trim(); draft = ''; addingCat = false;
    if (!name) return;
    await api.post('/categories', { name });
    await store.load({ silent: true });
  }
  async function addSublist() {
    const raw = draft.trim(); draft = ''; addingList = false;
    if (!raw || !active) return;
    // leading emoji becomes the list's tag: "📕 Reading"
    const m = raw.match(/^(\p{Extended_Pictographic}️?)\s*(.*)$/u);
    await api.post('/sublists', {
      categoryId: active.id,
      emoji: m?.[1] ?? null,
      name: (m?.[2] || raw).trim(),
    });
    await store.load({ silent: true });
  }
</script>

<footer class:collapsed>
  <div class="tabs">
    {#each cats as cat}
      <button
        class="tab" class:on={cat.id === active?.id}
        onclick={() => { store.activeCategory = cat.id; collapsed = false; }}
      >{cat.name}</button>
    {/each}

    {#if addingCat}
      <input class="mini" placeholder="Category…" bind:value={draft} use:focusOnMount
        onblur={addCategory}
        onkeydown={(e) => { if (e.key === 'Enter') addCategory(); if (e.key === 'Escape') { draft=''; addingCat=false; } }} />
    {:else}
      <button class="tab quiet" onclick={() => (addingCat = true)}>+ category</button>
    {/if}

    <button class="tab quiet chevron" onclick={() => (collapsed = !collapsed)}
      aria-expanded={!collapsed} aria-label={collapsed ? 'Show lists' : 'Hide lists'}>
      {collapsed ? '⌃' : '⌄'}
    </button>
  </div>

  {#if !collapsed}
    <div class="lists">
      {#each active?.sublists ?? [] as sl (sl.id)}
        <section class="list" aria-label={sl.name}>
          <div class="head">
            {#if sl.emoji}<span class="emoji">{sl.emoji}</span>{/if}
            <span class="name">{sl.name}</span>
            <span class="count">{sl.rows.length}</span>
          </div>
          <div class="body">
            <!-- Dragging out of here to a day does NOT remove it from the list:
                 place() only ever adds an appearance. -->
            <Column column={sl} defaults={{ sublistId: sl.id }} />
          </div>
        </section>
      {/each}

      {#if active}
        {#if addingList}
          <input class="mini list-add" placeholder="📕 List name…" bind:value={draft} use:focusOnMount
            onblur={addSublist}
            onkeydown={(e) => { if (e.key === 'Enter') addSublist(); if (e.key === 'Escape') { draft=''; addingList=false; } }} />
        {:else}
          <button class="add-list" onclick={() => (addingList = true)}>+ list</button>
        {/if}
      {:else}
        <p class="empty">Add a category to start filing things.</p>
      {/if}
    </div>
  {/if}
</footer>

<style>
  footer {
    flex: 0 0 auto;
    display: flex; flex-direction: column;
    border-top: 1px solid var(--rule);
    background: var(--paper);
    max-height: 42vh;
  }
  footer.collapsed { max-height: none; }

  .tabs {
    display: flex; align-items: center; gap: 2px;
    padding: 4px 12px; flex: 0 0 auto;
    overflow-x: auto;
  }
  .tab {
    padding: 2px 8px; border-radius: 5px;
    font-size: 12.5px; color: var(--ink-soft); white-space: nowrap;
  }
  .tab:hover { color: var(--ink); }
  /* Active category marked by weight and a rule, not a coloured pill. */
  .tab.on { color: var(--ink); font-weight: 600; box-shadow: inset 0 -2px 0 var(--accent); border-radius: 0; }
  .tab.quiet { color: var(--ink-faint); font-size: 11.5px; }
  .chevron { margin-left: auto; }

  .lists { display: flex; gap: 0; overflow-x: auto; padding: 0 6px 6px; min-height: 0; }
  .list {
    flex: 0 0 var(--col); display: flex; flex-direction: column;
    border-right: 1px solid var(--rule-soft); min-height: 0;
  }
  .head {
    display: flex; align-items: baseline; gap: 5px;
    padding: 4px var(--gutter) 4px;
  }
  .emoji { font-size: 12px; }
  .name { font-size: 12px; font-weight: 500; }
  .count { margin-left: auto; font-size: 11px; color: var(--ink-faint); }
  .body { overflow-y: auto; min-height: 60px; max-height: 30vh; }

  .mini {
    padding: 2px 6px; border: 1px solid var(--accent); border-radius: 4px;
    background: var(--surface); font-size: 12.5px; outline: none; width: 140px;
  }
  .list-add { align-self: flex-start; margin: 6px; }
  .add-list {
    align-self: flex-start; margin: 6px 10px;
    font-size: 11.5px; color: var(--ink-faint); padding: 2px 4px; border-radius: 4px;
  }
  .add-list:hover { color: var(--ink); }
  .empty { margin: 10px 12px; font-size: 12px; color: var(--ink-faint); }
</style>
