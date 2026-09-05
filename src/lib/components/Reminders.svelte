<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';

  let { itemId, reminders = [], onchange }:
    { itemId: string; reminders: any[]; onchange: () => void } = $props();

  // Only live ones are actionable; the rest are history.
  const live = $derived(reminders.filter(r => !r.fired_at && !r.dismissed_at).sort((a, b) => a.fire_at - b.fire_at));
  const past = $derived(reminders.filter(r => r.fired_at || r.dismissed_at));

  let editing = $state<string | null>(null);

  const PRESETS = [
    { label: 'in 1h', at: () => Date.now() + 3600_000 },
    { label: 'this evening', at: () => at(0, 18) },
    { label: 'tomorrow 9am', at: () => at(1, 9) },
    { label: 'next week', at: () => at(7, 9) },
  ];
  function at(days: number, hour: number) {
    const d = new Date();
    d.setDate(d.getDate() + days);
    d.setHours(hour, 0, 0, 0);
    return d.getTime();
  }

  async function add(fireAt: number) {
    await api.post('/reminders', { itemId, fireAt });
    if (typeof Notification !== 'undefined' && Notification.permission === 'default')
      Notification.requestPermission();
    onchange();
  }
  const edit = async (id: string, fireAt: number) => { await api.patch(`/reminders/${id}`, { fireAt }); editing = null; onchange(); };
  const del  = async (id: string) => { await api.del(`/reminders/${id}`); onchange(); };

  const fmt = (t: number) => new Date(t).toLocaleString(undefined,
    { weekday: 'short', day: 'numeric', month: 'short', hour: 'numeric', minute: '2-digit' });
  const forInput = (t: number) => {
    const d = new Date(t - d0(t));
    return d.toISOString().slice(0, 16);
  };
  const d0 = (t: number) => new Date(t).getTimezoneOffset() * 60000;
</script>

<div class="reminders">
  {#if live.length}
    <ul class="list">
      {#each live as r (r.id)}
        <li class="row brut-flat">
          {#if editing === r.id}
            <input type="datetime-local" value={forInput(r.fire_at)}
              onchange={(e) => { const v = (e.target as HTMLInputElement).value; if (v) edit(r.id, new Date(v).getTime()); }}
              onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Escape') editing = null; }} />
            <button class="mini" onclick={() => (editing = null)}>done</button>
          {:else}
            <span class="when">{fmt(r.fire_at)}</span>
            {#if r.snooze_of}<span class="badge">snoozed</span>{/if}
            <button class="mini" onclick={() => (editing = r.id)} title="Change the time">edit</button>
            <button class="mini danger" onclick={() => del(r.id)} title="Remove this reminder">✕</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="presets">
    {#each PRESETS as p}
      <button class="chip brut-flat" onclick={() => add(p.at())}>{p.label}</button>
    {/each}
    <input class="custom" type="datetime-local" aria-label="Custom reminder time"
      onchange={(e) => { const v = (e.target as HTMLInputElement).value; if (v) { add(new Date(v).getTime()); (e.target as HTMLInputElement).value = ''; } }} />
  </div>

  {#if past.length}
    <details class="history">
      <summary>{past.length} past reminder{past.length === 1 ? '' : 's'}</summary>
      <ul>
        {#each past as r (r.id)}
          <li>
            <span>{fmt(r.fire_at)}</span>
            <span class="tag">{r.fired_at ? 'fired' : 'dismissed'}</span>
            <button class="mini danger" onclick={() => del(r.id)} aria-label="Delete">✕</button>
          </li>
        {/each}
      </ul>
    </details>
  {/if}
</div>

<style>
  .reminders { display: flex; flex-direction: column; gap: 6px; }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .row {
    display: flex; align-items: center; gap: 6px;
    padding: 4px 7px; border-radius: 6px; font-size: 12px;
  }
  .when { flex: 1 1 auto; font-weight: 500; }
  .badge {
    font-size: 9.5px; padding: 0 4px; border-radius: 999px;
    background: var(--wont); color: var(--surface); font-weight: 600;
  }
  .mini {
    font-size: 11px; padding: 1px 6px; border-radius: 4px;
    border: 1.5px solid var(--line); color: var(--ink-soft); background: var(--surface);
  }
  .mini:hover { background: var(--accent); color: var(--accent-ink); }
  .mini.danger:hover { background: var(--danger); color: #fff; }

  .presets { display: flex; flex-wrap: wrap; gap: 4px; align-items: center; }
  .chip {
    font-size: 11.5px; padding: 3px 9px; border-radius: 999px;
    font-family: var(--display); font-weight: 500;
  }
  .chip:hover { background: var(--accent); color: var(--accent-ink); }
  .custom, .row input[type='datetime-local'] {
    padding: 2px 6px; font-size: 11.5px;
    border: 1.5px solid var(--line); border-radius: 5px;
    background: var(--surface); outline: none;
  }
  .row input[type='datetime-local'] { flex: 1 1 auto; }

  .history { font-size: 11.5px; color: var(--ink-soft); }
  .history summary { cursor: pointer; padding: 2px 0; }
  .history ul { list-style: none; margin: 4px 0 0; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .history li { display: flex; align-items: center; gap: 6px; }
  .history li span:first-child { flex: 1 1 auto; }
  .tag { font-size: 10px; color: var(--ink-faint); }
</style>
