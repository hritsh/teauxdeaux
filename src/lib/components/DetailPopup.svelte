<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dismissable } from '../actions.ts';
  import { prettyDate, todayISO, addDays } from '../dates.ts';
  import { formatTime } from '$shared/parse.ts';
  import NotesEditor from './NotesEditor.svelte';
  import Reminders from './Reminders.svelte';
  import { DAYPARTS, DAYPART_LIST } from '../daypart.ts';
  import { TEXTURES, texClass } from '../textures.ts';

  let { id }: { id: string } = $props();

  const item = $derived(store.item(id));
  const children = $derived(item ? store.children(id) : []);
  const appearances = $derived(store.otherAppearances(id));

  let detail = $state<any>(null);
  $effect(() => { api.get(`/items/${id}`).then(d => (detail = d)).catch(() => {}); });

  const close = () => (store.openItemId = null);
  const set = (patch: Record<string, unknown>) => store.update(id, patch);

  // Names, not hex: each resolves per theme, so a yellow card is butter on the
  // light board and ochre on the dark one.
  const COLORS = [null, 'red', 'orange', 'amber', 'lime', 'mint', 'sky', 'violet', 'pink'];

  async function refresh() {
    detail = await api.get(`/items/${id}`);
    await store.load({ silent: true });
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
          {#each DAYPART_LIST as dp}
            <button class="ghost dp" class:on={item.daypart === dp}
              style:--dp={`var(--c-${DAYPARTS[dp].color})`}
              onclick={() => set({ daypart: item.daypart === dp ? null : dp, due_time: null })}
            >{DAYPARTS[dp].icon} {DAYPARTS[dp].label}</button>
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
        <span class="k">Card</span>
        <div class="row swatches">
          {#each COLORS as c}
            <button class="sw" class:on={(item.bg_color ?? null) === c}
              style:background={c ? `var(--c-${c})` : 'var(--surface)'}
              aria-label={c ? `Card ${c}` : 'No colour'}
              onclick={() => set({ bg_color: c })}>{c ? '' : '∅'}</button>
          {/each}
        </div>
        <span class="k" style="margin-top:8px">Texture</span>
        <div class="row swatches">
          <button class="sw" class:on={!item.texture} aria-label="No texture"
            style:background={item.bg_color ? `var(--c-${item.bg_color})` : 'var(--surface)'}
            onclick={() => set({ texture: null })}>∅</button>
          {#each TEXTURES as t}
            <button class="sw {texClass(t)}" class:on={item.texture === t} aria-label={t} title={t}
              style:background-color={item.bg_color ? `var(--c-${item.bg_color})` : 'var(--surface)'}
              onclick={() => set({ texture: t })}></button>
          {/each}
        </div>

        <span class="k" style="margin-top:8px">Outline <span class="dim">— a second ring around the card</span></span>
        <div class="row swatches">
          {#each COLORS as c}
            <button class="sw ring" class:on={(item.checkbox_color ?? null) === c}
              style:--c={c ? `var(--c-${c})` : 'var(--ink)'}
              aria-label={c ? `Outline ${c}` : 'No outline'}
              onclick={() => set({ checkbox_color: c })}></button>
          {/each}
        </div>
      </div>

      <!-- reminders: distinct from the due date, and individually editable -->
      <div class="field">
        <span class="k">Remind me <span class="dim">— separate from the due date</span></span>
        <Reminders itemId={id} reminders={detail?.reminders ?? []} onchange={refresh} />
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
  .scrim { position: fixed; inset: 0; z-index: 40; background: color-mix(in srgb, var(--ink) 34%, transparent); }

  .popup {
    position: fixed; z-index: 41;
    top: 8vh; left: 50%; transform: translateX(-50%);
    width: min(520px, 94vw); max-height: 84vh;
    display: flex; flex-direction: column;
    background: var(--surface);
    border: var(--bw) solid var(--line); border-radius: 12px;
    box-shadow: 7px 7px 0 var(--shadow);
    animation: pop var(--t-mid) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translate(-50%, -10px) scale(.97) } }

  header { display: flex; align-items: center; gap: 8px; padding: 12px 12px 8px; }
  .title {
    flex: 1 1 auto; font-family: var(--display); font-size: 17px; font-weight: 700;
    letter-spacing: -.02em;
    background: none; border: 0; outline: none; padding: 2px 5px; border-radius: 5px;
  }
  .title:hover { background: color-mix(in srgb, var(--ink) 7%, transparent); }
  .title:focus { background: var(--paper); box-shadow: inset 0 0 0 var(--bw) var(--accent); }
  .x { font-size: 18px; line-height: 1; color: var(--ink-faint); padding: 0 4px; }

  .scroll { overflow-y: auto; padding: 0 14px 8px; }

  .field { padding: 10px 0; border-top: var(--bw) solid var(--line); }
  .field:first-child { border-top: 0; }
  .k {
    display: block; font-family: var(--display); font-weight: 700; font-size: 10.5px;
    letter-spacing: .05em; text-transform: uppercase; color: var(--ink-soft); margin-bottom: 6px;
  }
  .dim { color: var(--ink-faint); }
  .row { display: flex; flex-wrap: wrap; align-items: center; gap: 5px; }
  .or { font-size: 11px; color: var(--ink-faint); }

  .ghost, .seg {
    padding: 3px 10px; border: var(--bw) solid var(--line); border-radius: 6px;
    font-family: var(--display); font-weight: 500; font-size: 12px; color: var(--ink-soft);
    background: var(--surface);
    transition: transform var(--t-fast) var(--ease), background var(--t-fast) var(--ease);
  }
  .ghost:hover, .seg:hover { background: var(--accent); color: var(--accent-ink); }
  .ghost:active, .seg:active { transform: translateY(1px); }
  .ghost.on, .seg.on { background: var(--ink); color: var(--paper); }
  .ghost.dp.on { background: var(--dp); color: var(--ink); }
  .ghost.small { font-size: 11px; padding: 1px 6px; }
  .ghost.danger { color: var(--danger); border-color: color-mix(in srgb, var(--danger) 30%, var(--rule)); }
  .seg.wont.on { background: var(--wont); color: var(--surface); }
  .states { display: flex; gap: 4px; }

  input[type='date'], input[type='time'] {
    padding: 3px 7px; border: var(--bw) solid var(--line); border-radius: 6px;
    background: var(--surface); font-size: 12px; outline: none;
  }

  .swatches { margin-top: 4px; }
  .sw {
    width: 24px; height: 24px; border-radius: 6px;
    border: var(--bw) solid var(--line);
    font-size: 10px; color: var(--ink-faint);
    transition: transform var(--t-fast) var(--spring);
  }
  .sw:hover { transform: scale(1.14) rotate(-3deg); }
  .sw.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--accent); }
  .sw.ring { background: var(--c); }

  .subs { list-style: none; margin: 0 0 6px; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .subs li { display: flex; align-items: center; gap: 6px; }
  .tick {
    width: 15px; height: 15px; border: var(--bw) solid var(--line); border-radius: 4px;
    font-size: 9px; line-height: 1; display: grid; place-items: center;
    background: var(--surface);
  }
  .tick.on { background: var(--accent); color: var(--accent-ink); }
  .sub-title { font-size: 12.5px; text-align: left; }
  .sub-title.done { color: var(--ink-faint); text-decoration: line-through; }
  .sub-add {
    width: 100%; padding: 3px 7px; font-size: 12.5px;
    border: var(--bw) solid var(--line); border-radius: 6px; background: var(--surface); outline: none;
  }
  .sub-add:focus { border-color: var(--accent); }

  .notes :global(.editor) { margin-top: 2px; }

  .places { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 3px; }
  .places li { display: flex; align-items: center; justify-content: space-between; font-size: 12px; }

  .note { margin: 6px 0 0; font-size: 11.5px; color: var(--ink-soft); }
  .link { color: var(--accent); text-decoration: underline; text-underline-offset: 2px; }

  footer {
    display: flex; align-items: center; gap: 6px;
    padding: 11px 14px; border-top: var(--bw) solid var(--line);
  }
  .grow { flex: 1 1 auto; }
  .primary {
    padding: 4px 14px; border-radius: 6px;
    font-family: var(--display); font-size: 12px; font-weight: 700;
    background: var(--accent); color: var(--accent-ink);
    border: var(--bw) solid var(--line);
    box-shadow: var(--lift) var(--lift) 0 var(--shadow);
    transition: transform var(--t-fast) var(--ease), box-shadow var(--t-fast) var(--ease);
  }
  .primary:hover { transform: translate(-1px,-1px); box-shadow: 4px 4px 0 var(--shadow); }
  .primary:active { transform: translate(2px,2px); box-shadow: none; }
</style>
