<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dismissable, focusOnMount } from '../actions.ts';
  import { parse, formatTime } from '$shared/parse.ts';
  import { prettyDate } from '../dates.ts';

  let { x, y, itemId, onclose }: { x: number; y: number; itemId: string; onclose: () => void } = $props();

  let q = $state('');

  // The same parser as ⌘K and inline add. Typing "tonight" or "5pm" here should set
  // the time, not create a tag called "5pm" — parsing belongs everywhere text is typed.
  const parsed = $derived(q.trim() ? parse(q, new Date()) : null);
  const schedules = $derived(!!(parsed && (parsed.dueDate || parsed.dueTime || parsed.daypart)));
  // What's left after the parser has eaten the date bits is the tag name.
  const tagText = $derived(parsed ? parsed.title.trim() : '');

  const all = $derived(store.state?.categories.flatMap(c =>
    c.sublists.map(sl => ({ id: sl.id, name: sl.name, emoji: sl.emoji, category: c.name }))) ?? []);
  const mine = $derived(new Set(
    (store.state?.appearances[itemId] ?? []).filter(a => a.type === 'sublist').map(a => a.id)));

  const matches = $derived(all.filter(t => t.name.toLowerCase().includes(tagText.toLowerCase())));
  const exact = $derived(all.some(t => t.name.toLowerCase() === tagText.toLowerCase()));

  async function toggle(id: string) {
    if (mine.has(id)) {
      const d = await api.get(`/items/${itemId}`);
      const p = d.placements.find((x: any) => x.container_type === 'sublist' && x.container_id === id);
      if (p) await store.unplace(p.id);
    } else {
      await store.placeItem(itemId, 'sublist', id);
    }
  }

  /** Apply whatever the input actually meant: a schedule, a tag, or both. */
  async function apply() {
    if (!parsed) return;
    if (schedules) {
      await store.update(itemId, {
        ...(parsed.dueDate ? { due_date: parsed.dueDate } : {}),
        ...(parsed.dueTime ? { due_time: parsed.dueTime, daypart: null } : {}),
        ...(parsed.daypart && !parsed.dueTime ? { daypart: parsed.daypart } : {}),
        ...(parsed.isUrgent ? { is_urgent: true } : {}),
        ...(parsed.isImportant ? { is_important: true } : {}),
      });
      // A date means it belongs on that day, not just that it has one.
      if (parsed.dueDate) await store.placeItem(itemId, 'day', parsed.dueDate);
    }
    for (const tag of parsed.tags) await addTag(tag);
    if (!schedules && !parsed.tags.length && tagText) await addTag(tagText);
    q = '';
    onclose();
  }

  async function addTag(name: string) {
    const found = all.find(t => t.name.toLowerCase() === name.toLowerCase());
    if (found) return store.placeItem(itemId, 'sublist', found.id);
    const cats = store.state?.categories ?? [];
    let catId = cats[0]?.id;
    if (!catId) catId = (await api.post('/categories', { name: 'Inbox' }))[0].id;
    const tree = await api.post('/sublists', { categoryId: catId, name });
    const created = tree.flatMap((c: any) => c.sublists).find((sl: any) => sl.name === name);
    if (created) await store.placeItem(itemId, 'sublist', created.id);
  }

  const style = $derived(`left:${Math.min(x, innerWidth - 250)}px; top:${Math.min(y, innerHeight - 280)}px`);
</script>

<div class="picker brut" {style} use:dismissable={onclose} role="dialog" aria-label="Tag or schedule">
  <input
    class="q" placeholder="Tag, or “tomorrow 5pm”…" bind:value={q} use:focusOnMount
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === 'Escape') onclose();
      if (e.key === 'Enter') {
        e.preventDefault();
        if (schedules || !exact) apply();
        else if (matches[0]) { toggle(matches[0].id); onclose(); }
      }
    }}
  />

  {#if parsed && parsed.chips.length}
    <div class="parsed">
      {#each parsed.chips as c}
        <span class="pchip">
          {c.kind === 'date' ? prettyDate(String(c.value))
           : c.kind === 'time' ? formatTime(String(c.value))
           : c.kind === 'tag' ? `#${c.label}` : c.label}
        </span>
      {/each}
      <button class="apply" onclick={apply}>apply</button>
    </div>
  {/if}

  {#if !schedules}
    <ul>
      {#each matches as t (t.id)}
        <li>
          <button class:on={mine.has(t.id)} onclick={() => { toggle(t.id); onclose(); }}>
            <span class="e">{t.emoji ?? '·'}</span>
            <span class="n">{t.name}</span>
            <span class="cat">{t.category}</span>
            {#if mine.has(t.id)}<span class="tick">✓</span>{/if}
          </button>
        </li>
      {/each}
      {#if tagText && !exact}
        <li><button class="new" onclick={apply}>
          <span class="e">+</span><span class="n">Create “{tagText}”</span>
        </button></li>
      {/if}
      {#if !matches.length && !tagText}
        <li class="empty">No tags yet — type to create one, or type a date.</li>
      {/if}
    </ul>
  {/if}
</div>

<style>
  .picker {
    position: fixed; z-index: 65;
    width: 246px; max-height: 280px; display: flex; flex-direction: column;
    border-radius: 8px; padding: 6px;
    animation: pop var(--t-fast) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) scale(.97) } }

  .q {
    width: 100%; padding: 5px 8px; margin-bottom: 5px;
    border: var(--bw) solid var(--line); border-radius: 6px;
    background: var(--paper); font-size: 13px; outline: none;
  }
  .q:focus { border-color: var(--accent); }

  .parsed {
    display: flex; flex-wrap: wrap; align-items: center; gap: 4px;
    padding: 0 2px 6px; margin-bottom: 5px;
    border-bottom: var(--bw) solid var(--line);
  }
  .pchip {
    font-size: 10.5px; font-weight: 600; padding: 2px 6px; border-radius: 999px;
    background: var(--accent); color: var(--accent-ink);
  }
  .apply {
    margin-left: auto; font-family: var(--display); font-weight: 700; font-size: 10.5px;
    padding: 2px 8px; border: 1.5px solid var(--line); border-radius: 5px;
  }
  .apply:hover { background: var(--ink); color: var(--paper); }

  ul { list-style: none; margin: 0; padding: 0; overflow-y: auto; }
  li button {
    display: flex; align-items: center; gap: 7px; width: 100%;
    padding: 5px 6px; border-radius: 5px; font-size: 12.5px; text-align: left;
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
