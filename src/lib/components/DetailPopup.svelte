<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dismissable } from '../actions.ts';
  import { prettyDate, todayISO, addDays } from '../dates.ts';
  import { formatTime } from '$shared/parse.ts';
  import NotesEditor from './NotesEditor.svelte';

  let { id }: { id: string } = $props();

  const item = $derived(store.item(id));
  const children = $derived(item ? store.children(id) : []);
  const appearances = $derived(store.otherAppearances(id));

  let detail = $state<any>(null);
  $effect(() => { api.get(`/items/${id}`).then(d => (detail = d)).catch(() => {}); });

  const close = () => (store.openItemId = null);
  const set = (patch: Record<string, unknown>) => store.update(id, patch);

  const BG = [null, '#FFE9D6', '#FFF6C9', '#DFF3E0', '#DAEBFF', '#EFE2FF', '#FFE1EC'];
  const MARK = [null, '#C2410C', '#B45309', '#15803D', '#1D4ED8', '#6D28D9', '#BE185D'];

  const SNOOZE = [
    { label: 'in 1 hour', at: () => Date.now() + 3600_000 },
    { label: 'this evening', at: () => atTime(0, 18) },
    { label: 'tomorrow morning', at: () => atTime(1, 9) },
    { label: 'next week', at: () => atTime(7, 9) },
  ];
  function atTime(daysAhead: number, hour: number) {
    const d = new Date();
    d.setDate(d.getDate() + daysAhead);
    d.setHours(hour, 0, 0, 0);
    return d.getTime();
  }
  async function remind(at: number) {
    await api.post('/reminders', { itemId: id, fireAt: at });
    await store.load({ silent: true });
    detail = await api.get(`/items/${id}`);
    // Path 3 needs permission; paths 1 and 2 do not.
    if (typeof Notification !== 'undefined' && Notification.permission === 'default')
      Notification.requestPermission();
  }
</script>

<div class="scrim" onclick={close} role="presentation"></div>

{#if item}
  <div class="popup" role="dialog" aria-label="Item details" aria-modal="true" use:dismissable={close}>
    <header>
      <input
        class="title"
        value={item.title}
        onchange={(e) => set({ title: (e.target as HTMLInputElement).value })}
        aria-label="Title"
      />
      <button class="x" onclick={close} aria-label="Close">×</button>
    </header>

    <div class="scroll">
      <!-- state -->
      <div class="field">
        <span class="k">State</span>
        <div class="states">
          {#each [['open', 'Open'], ['done', 'Done'], ['wont_do', "Won't do"]] as [value, label]}
            <button class="seg" class:on={item.status === value} class:wont={value === 'wont_do'}
              onclick={() => store.setStatus(id, value as any)}>{label}</button>
          {/each}
        </div>
      </div>

      <!-- when -->
      <div class="field">
        <span class="k">Date</span>
        <div class="row">
          <input type="date" value={item.due_date ?? ''}
            onchange={(e) => set({ due_date: (e.target as HTMLInputElement).value || null })} />
          <button class="ghost" onclick={() => set({ due_date: todayISO() })}>today</button>
          <button class="ghost" onclick={() => set({ due_date: addDays(todayISO(), 1) })}>tomorrow</button>
          {#if item.due_date}
            <button class="ghost" onclick={() => set({ due_date: null })}>clear</button>
          {/if}
        </div>
      </div>

      <div class="field">
        <span class="k">Time</span>
        <div class="row">
          <input type="time" value={item.due_time ?? ''}
            onchange={(e) => set({ due_time: (e.target as HTMLInputElement).value || null, daypart: null })} />
          <span class="or">or</span>
          {#each ['morning', 'afternoon', 'evening', 'night'] as dp}
            <button class="ghost" class:on={item.daypart === dp}
              onclick={() => set({ daypart: item.daypart === dp ? null : dp, due_time: null })}>{dp}</button>
          {/each}
        </div>
      </div>

      <!-- priority: the same two flags the Eisenhower view will use -->
      <div class="field">
        <span class="k">Priority</span>
        <div class="row">
          <button class="ghost" class:on={!!item.is_urgent}
            onclick={() => set({ is_urgent: !item.is_urgent })}>urgent</button>
          <button class="ghost" class:on={!!item.is_important}
            onclick={() => set({ is_important: !item.is_important })}>important</button>
        </div>
      </div>

      <!-- colour: the only decorative freedom, and it is the user's -->
      <div class="field">
        <span class="k">Colour</span>
        <div class="row swatches">
          {#each BG as c, i}
            <button class="sw" class:on={(item.bg_color ?? null) === c}
              style:background={c ?? 'transparent'} aria-label={c ? `Background ${c}` : 'No background'}
              onclick={() => set({ bg_color: c })}>{c ? '' : '∅'}</button>
          {/each}
        </div>
        <div class="row swatches">
          {#each MARK as c}
            <button class="sw ring" class:on={(item.checkbox_color ?? null) === c}
              style:--c={c ?? 'var(--ink)'} aria-label={c ? `Checkbox ${c}` : 'Default checkbox'}
              onclick={() => set({ checkbox_color: c })}></button>
          {/each}
        </div>
      </div>

      <!-- reminders: distinct from the due date -->
      <div class="field">
        <span class="k">Remind me</span>
        <div class="row">
          {#each SNOOZE as s}
            <button class="ghost" onclick={() => remind(s.at())}>{s.label}</button>
          {/each}
          <input type="datetime-local"
            onchange={(e) => {
              const v = (e.target as HTMLInputElement).value;
              if (v) remind(new Date(v).getTime());
            }} />
        </div>
        {#if item.remind_at}
          <p class="note">Set for {new Date(item.remind_at).toLocaleString()}.
            {#if detail?.reminders?.length > 1}
              <span class="dim">Snoozed {detail.reminders.length - 1}×.</span>
            {/if}
          </p>
        {/if}
      </div>

      <!-- subtasks -->
      {#if !item.parent_id}
        <div class="field">
          <span class="k">Subtasks {#if children.length}<span class="dim">{children.filter(c => c.status === 'done').length}/{children.length}</span>{/if}</span>
          <ul class="subs">
            {#each children as c (c.id)}
              <li>
                <button class="tick" class:on={c.status === 'done'}
                  onclick={() => store.toggleDone(c.id)} aria-label={`Toggle ${c.title}`}>
                  {c.status === 'done' ? '✓' : ''}
                </button>
                <button class="sub-title" class:done={c.status === 'done'}
                  onclick={() => (store.openItemId = c.id)}>{c.title}</button>
              </li>
            {/each}
          </ul>
          <input class="sub-add" placeholder="Add a subtask…"
            onkeydown={async (e) => {
              if (e.key !== 'Enter') return;
              const el = e.target as HTMLInputElement;
              if (!el.value.trim()) return;
              await store.addSubtask(id, el.value.trim());
              el.value = '';
            }} />
        </div>
      {:else}
        <p class="note">Subtask of
          <button class="link" onclick={() => (store.openItemId = item.parent_id!)}>
            {store.item(item.parent_id)?.title ?? 'its parent'}</button>.
        </p>
      {/if}

      <!-- notes -->
      <div class="field notes">
        <span class="k">Notes</span>
        <NotesEditor
          doc={item.notes_doc ? JSON.parse(item.notes_doc) : null}
          onchange={(d) => set({ notes_doc: JSON.stringify(d) })}
        />
      </div>

      <!-- where it appears -->
      {#if appearances.length}
        <div class="field">
          <span class="k">Appears in</span>
          <ul class="places">
            {#each appearances as a}
              <li>
                <span>{a.type === 'day' ? prettyDate(a.id!) : a.type === 'important' ? 'Important' : listName(a.id)}</span>
                <button class="ghost small" onclick={() => removePlacement(a)}>remove</button>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>

    <footer>
      <button class="ghost danger" onclick={() => { store.remove(id); close(); }}>Delete</button>
      <span class="grow"></span>
      {#if item.status !== 'wont_do'}
        <button class="ghost" onclick={() => store.setStatus(id, 'wont_do')}>Won't do</button>
      {/if}
      <button class="primary" onclick={close}>Done</button>
    </footer>
  </div>
{/if}

<script module lang="ts">
  import { store as s } from '../store.svelte.ts';
  import { api as a } from '../api.ts';

  export function listName(sublistId: string | null) {
    const sl = s.state?.categories.flatMap(c => c.sublists).find(x => x.id === sublistId);
    return sl ? `${sl.emoji ?? ''} ${sl.name}`.trim() : 'List';
  }
  export async function removePlacement(app: { type: string; id: string | null }) {
    const id = s.openItemId;
    if (!id) return;
    const d = await a.get(`/items/${id}`);
    const p = d.placements.find((x: any) => x.container_type === app.type && (x.container_id ?? null) === app.id);
    if (p) await s.unplace(p.id);
  }
</script>

<style>
  .scrim { position: fixed; inset: 0; z-index: 40; background: color-mix(in srgb, var(--ink) 14%, transparent); }

  .popup {
    position: fixed; z-index: 41;
    top: 8vh; left: 50%; transform: translateX(-50%);
    width: min(520px, 94vw); max-height: 84vh;
    display: flex; flex-direction: column;
    background: var(--surface);
    border: 1px solid var(--rule); border-radius: 12px;
    box-shadow: 0 24px 64px -20px color-mix(in srgb, var(--ink) 38%, transparent);
    animation: pop var(--t-fast) var(--ease);
  }
  @keyframes pop { from { opacity: 0; transform: translate(-50%, -3px) scale(.985) } }

  header { display: flex; align-items: center; gap: 8px; padding: 12px 12px 8px; }
  .title {
    flex: 1 1 auto; font-size: 16px; font-weight: 500; letter-spacing: -.01em;
    background: none; border: 0; outline: none; padding: 2px 4px; border-radius: 4px;
  }
  .title:focus { background: var(--paper); }
  .x { font-size: 18px; line-height: 1; color: var(--ink-faint); padding: 0 4px; }

  .scroll { overflow-y: auto; padding: 0 14px 8px; }

  .field { padding: 8px 0; border-top: 1px solid var(--rule-soft); }
  .field:first-child { border-top: 0; }
  .k { display: block; font-size: 11px; color: var(--ink-soft); margin-bottom: 5px; }
  .dim { color: var(--ink-faint); }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; }
  .or { font-size: 11px; color: var(--ink-faint); }

  .ghost, .seg {
    padding: 2px 8px; border: 1px solid var(--rule); border-radius: 5px;
    font-size: 12px; color: var(--ink-soft);
  }
  .ghost:hover, .seg:hover { border-color: var(--accent); color: var(--ink); }
  .ghost.on, .seg.on { border-color: var(--accent); color: var(--accent); background: var(--accent-wash); }
  .ghost.small { font-size: 11px; padding: 1px 6px; }
  .ghost.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 30%, var(--rule)); }
  .seg.wont.on { border-color: var(--wont); color: var(--wont); background: color-mix(in srgb, var(--wont) 8%, transparent); }
  .states { display: flex; gap: 4px; }

  input[type='date'], input[type='time'], input[type='datetime-local'] {
    padding: 2px 6px; border: 1px solid var(--rule); border-radius: 5px;
    background: var(--surface); font-size: 12px; outline: none;
  }

  .swatches { margin-top: 4px; }
  .sw {
    width: 20px; height: 20px; border-radius: 5px; border: 1px solid var(--rule);
    font-size: 10px; color: var(--ink-faint);
  }
  .sw.on { outline: 2px solid var(--accent); outline-offset: 1px; }
  .sw.ring { background: none; border: 2.5px solid var(--c); }

  .subs { list-style: none; margin: 0 0 6px; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .subs li { display: flex; align-items: center; gap: 6px; }
  .tick {
    width: 13px; height: 13px; border: 1.25px solid var(--rule); border-radius: 3px;
    font-size: 9px; line-height: 1; color: var(--surface); display: grid; place-items: center;
  }
  .tick.on { background: var(--ink); border-color: var(--ink); }
  .sub-title { font-size: 12.5px; text-align: left; }
  .sub-title.done { color: var(--ink-faint); text-decoration: line-through; }
  .sub-add {
    width: 100%; padding: 2px 6px; font-size: 12.5px;
    border: 1px solid var(--rule); border-radius: 5px; background: var(--surface); outline: none;
  }
  .sub-add:focus { border-color: var(--accent); }

  .notes :global(.editor) { margin-top: 2px; }

  .places { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .places li { display: flex; align-items: center; justify-content: space-between; font-size: 12px; }

  .note { margin: 6px 0 0; font-size: 11.5px; color: var(--ink-soft); }
  .link { color: var(--accent); text-decoration: underline; text-underline-offset: 2px; }

  footer {
    display: flex; align-items: center; gap: 6px;
    padding: 10px 14px; border-top: 1px solid var(--rule);
  }
  .grow { flex: 1 1 auto; }
  .primary {
    padding: 3px 12px; border-radius: 5px; font-size: 12px; font-weight: 500;
    background: var(--ink); color: var(--paper);
  }
</style>
