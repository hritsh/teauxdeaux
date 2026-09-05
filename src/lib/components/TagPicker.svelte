<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dismissable, focusOnMount } from '../actions.ts';

  let { x, y, itemId, onclose }: { x: number; y: number; itemId: string; onclose: () => void } = $props();

  let q = $state('');

  const all = $derived(store.state?.categories.flatMap(c =>
    c.sublists.map(sl => ({ id: sl.id, name: sl.name, emoji: sl.emoji, category: c.name }))) ?? []);

  const mine = $derived(new Set(
    (store.state?.appearances[itemId] ?? []).filter(a => a.type === 'sublist').map(a => a.id)));

  const matches = $derived(all.filter(t => t.name.toLowerCase().includes(q.trim().toLowerCase())));
  const exact = $derived(all.some(t => t.name.toLowerCase() === q.trim().toLowerCase()));

  async function toggle(id: string) {
    if (mine.has(id)) {
      const d = await api.get(`/items/${itemId}`);
      const p = d.placements.find((x: any) => x.container_type === 'sublist' && x.container_id === id);
      if (p) await store.unplace(p.id);
    } else {
      await store.placeItem(itemId, 'sublist', id);
    }
  }

  async function createAndTag() {
    const name = q.trim();
    if (!name) return;
    const cats = store.state?.categories ?? [];
    let catId = cats[0]?.id;
    if (!catId) catId = (await api.post('/categories', { name: 'Inbox' }))[0].id;
    const tree = await api.post('/sublists', { categoryId: catId, name });
    const created = tree.flatMap((c: any) => c.sublists).find((sl: any) => sl.name === name);
    if (created) await store.placeItem(itemId, 'sublist', created.id);
    q = '';
    onclose();
  }

  const style = $derived(`left:${Math.min(x, innerWidth - 236)}px; top:${Math.min(y, innerHeight - 260)}px`);
</script>

<div class="picker brut" {style} use:dismissable={onclose} role="dialog" aria-label="Tags">
  <input
    class="q" placeholder="Find or create a tag…" bind:value={q} use:focusOnMount
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === 'Escape') onclose();
      if (e.key === 'Enter') { e.preventDefault(); if (!exact && q.trim()) createAndTag(); else if (matches[0]) toggle(matches[0].id); }
    }}
  />
  <ul>
    {#each matches as t (t.id)}
      <li>
        <button class:on={mine.has(t.id)} onclick={() => toggle(t.id)}>
          <span class="e">{t.emoji ?? '·'}</span>
          <span class="n">{t.name}</span>
          <span class="cat">{t.category}</span>
          {#if mine.has(t.id)}<span class="tick">✓</span>{/if}
        </button>
      </li>
    {/each}
    {#if q.trim() && !exact}
      <li><button class="new" onclick={createAndTag}>
        <span class="e">+</span><span class="n">Create “{q.trim()}”</span>
      </button></li>
    {/if}
    {#if !matches.length && !q.trim()}
      <li class="empty">No tags yet — type to create one.</li>
    {/if}
  </ul>
</div>

<style>
  .picker {
    position: fixed; z-index: 65;
    width: 232px; max-height: 250px; display: flex; flex-direction: column;
    border-radius: 8px; padding: 6px;
    animation: pop var(--t-fast) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) scale(.97) } }

  .q {
    width: 100%; padding: 4px 7px; margin-bottom: 5px;
    border: var(--bw) solid var(--line); border-radius: 5px;
    background: var(--paper); font-size: 12.5px; outline: none;
  }
  .q:focus { border-color: var(--accent); }

  ul { list-style: none; margin: 0; padding: 0; overflow-y: auto; }
  li button {
    display: flex; align-items: center; gap: 7px; width: 100%;
    padding: 4px 6px; border-radius: 5px; font-size: 12.5px; text-align: left;
  }
  li button:hover { background: var(--accent); color: var(--accent-ink); }
  li button.on { font-weight: 600; }
  .e { width: 15px; text-align: center; }
  .n { flex: 1 1 auto; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cat { font-size: 10.5px; opacity: .6; }
  .tick { font-size: 11px; }
  .new { font-style: italic; }
  .empty { padding: 6px; font-size: 11.5px; color: var(--ink-faint); }
</style>
