<script lang="ts">
  import ItemRow from './ItemRow.svelte';
  import { focusOnMount } from '../actions.ts';
  import { store, type ContainerType, type Row } from '../store.svelte.ts';
  import { dragItem, dropRow } from '../dnd.ts';
  import Checkbox from './Checkbox.svelte';
  import ContextMenu from './ContextMenu.svelte';
  import { formatTime } from '$shared/parse.ts';

  let { row, index, containerType, containerId, depth = 0 }:
    { row: Row; index: number; containerType: ContainerType; containerId: string | null; depth?: number } = $props();

  const item = $derived(store.item(row.itemId));
  const children = $derived(item ? store.children(item.id) : []);
  const doneCount = $derived(children.filter(c => c.status === 'done').length);
  const emoji = $derived(store.emoji(row.itemId));
  const s = $derived(store.settings);

  const hidden = $derived(store.state?.hiddenPlacements.includes(row.placementId) ?? false);
  const elsewhere = $derived(
    store.otherAppearances(row.itemId, { type: containerType, id: containerId })
      .filter(a => a.type === 'day' || a.type === 'important'),
  );

  let editing = $state(false);
  let draft = $state('');
  let menu = $state<{ x: number; y: number } | null>(null);
  let addingSub = $state(false);
  let subDraft = $state('');
  let askCascade = $state(false);
  let edge = $state<string | null>(null);

  function startEdit() {
    if (!item) return;
    draft = item.title;
    editing = true;
  }
  async function commitEdit() {
    editing = false;
    if (item && draft.trim() && draft !== item.title) await store.update(item.id, { title: draft.trim() });
  }
  async function addSub() {
    if (!item || !subDraft.trim()) { addingSub = false; return; }
    await store.addSubtask(item.id, subDraft.trim());
    subDraft = '';
  }

  async function complete() {
    if (!item) return;
    if (item.status !== 'done' && children.length && children.some(c => c.status === 'open')) {
      const pref = s['parent.completes_children'];
      if (pref === 'always') return store.setStatus(item.id, 'done', true);
      if (pref === 'never') return store.setStatus(item.id, 'done', false);
      // 'ask' — resolved by the parent view via this event
      askCascade = true;
      return;
    }
    await store.toggleDone(item.id);
  }

  const menuEntries = $derived.by(() => {
    if (!item) return [];
    return [
      { label: 'Open details', action: () => (store.openItemId = item.id), hint: '↵' },
      { label: 'Rename', action: startEdit },
      { label: 'Add subtask', action: () => { addingSub = true; }, hint: item.parent_id ? '' : '⇧↵' },
      'sep' as const,
      item.status === 'wont_do'
        ? { label: 'Reopen', action: () => store.setStatus(item.id, 'open') }
        : { label: "Won't do", action: () => store.setStatus(item.id, 'wont_do') },
      ...(elsewhere.length
        ? [{ label: `Remove from this ${containerType === 'day' ? 'day' : 'list'}`,
             action: () => store.unplace(row.placementId) }]
        : []),
      'sep' as const,
      { label: 'Delete', action: () => store.remove(item.id), danger: true, hint: '⌫' },
    ];
  });
</script>

{#if item}
  <li
    class="row"
    class:done={item.status === 'done'}
    class:wont={item.status === 'wont_do'}
    class:sub={depth > 0}
    class:ghost={hidden}
    class:tinted={s['show.colors'] === 'true' && !!item.bg_color}
    style:--bg={s['show.colors'] === 'true' ? (item.bg_color ?? 'transparent') : 'transparent'}
    use:dragItem={{ kind: 'item', itemId: item.id, placementId: row.placementId,
                    from: { containerType, containerId } }}
    use:dropRow={{ kind: 'row', placementId: row.placementId, itemId: item.id, index,
                   containerType, containerId, onEdge: (e) => (edge = e === 'top' || e === 'bottom' ? e : null) }}
    data-edge={edge}
    oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY }; }}
  >
    <div class="line">
      <Checkbox
        status={item.status}
        color={s['show.colors'] === 'true' ? item.checkbox_color : null}
        label={`Mark “${item.title}” done`}
        onToggle={complete}
      />

      {#if editing}
        <input
          class="edit"
          bind:value={draft}
          onblur={commitEdit}
          onkeydown={(e) => {
            if (e.key === 'Enter') { e.preventDefault(); commitEdit(); }
            if (e.key === 'Escape') editing = false;
          }}
          use:focusOnMount
        />
      {:else}
        <button
          class="title"
          ondblclick={startEdit}
          onclick={() => (store.openItemId = item.id)}
          onkeydown={(e) => {
            if (e.key === 'Backspace' && (e.metaKey || e.altKey)) { e.preventDefault(); store.remove(item.id); }
            if (e.key === 'Enter' && e.shiftKey && !item.parent_id) { e.preventDefault(); addingSub = true; }
          }}
        >{item.title || 'Untitled'}</button>
      {/if}

      <span class="marks">
        {#if s['show.emoji'] === 'true'}
          {#each emoji as e}<span class="emoji" aria-hidden="true">{e}</span>{/each}
        {/if}
        {#if s['show.priority'] === 'true'}
          {#if item.is_urgent}<span class="flag urgent" title="Urgent">!</span>{/if}
          {#if item.is_important}<span class="flag important" title="Important">★</span>{/if}
        {/if}
      </span>
    </div>

    <div class="meta">
      {#if s['show.dates'] === 'true' && item.due_time}
        <span class="chip">{formatTime(item.due_time)}</span>
      {:else if s['show.dayparts'] === 'true' && item.daypart}
        <span class="chip soft">{item.daypart}</span>
      {/if}

      {#if children.length && s['show.subtask_progress'] === 'true'}
        <button class="chip progress" onclick={() => store.toggleCollapse(item.id)}
          aria-expanded={!item.collapsed}
          aria-label={`${doneCount} of ${children.length} subtasks done`}>
          <svg class="caret" class:collapsed={!!item.collapsed} viewBox="0 0 8 8" aria-hidden="true">
            <path d="M1.5 3 4 5.5 6.5 3" />
          </svg>{doneCount}/{children.length}
        </button>
      {/if}

      {#if elsewhere.length}
        <span class="chip soft" title={`Also appears in ${elsewhere.length} other place${elsewhere.length > 1 ? 's' : ''}`}>
          ↗{elsewhere.length}
        </span>
      {/if}
    </div>

    {#if children.length && !item.collapsed}
      <ul class="children">
        {#each children as child (child.id)}
          <ItemRow
            row={{ placementId: -1, itemId: child.id, sortOrder: '' }}
            index={0} {containerType} {containerId} depth={depth + 1}
          />
        {/each}
      </ul>
    {/if}

    {#if addingSub}
      <input
        class="edit subdraft"
        placeholder="Subtask…"
        bind:value={subDraft}
        onblur={addSub}
        onkeydown={(e) => {
          if (e.key === 'Enter') { e.preventDefault(); addSub(); }
          if (e.key === 'Escape') { addingSub = false; subDraft = ''; }
        }}
        use:focusOnMount
      />
    {/if}
  </li>

  {#if menu}
    <ContextMenu x={menu.x} y={menu.y} entries={menuEntries} onclose={() => (menu = null)} />
  {/if}

  {#if askCascade}
    <div class="ask" role="dialog" aria-label="Complete subtasks too?">
      <p>“{item.title}” has open subtasks.</p>
      <div class="ask-actions">
        <button onclick={() => { store.setStatus(item.id, 'done', true); askCascade = false; }}>
          Complete all
        </button>
        <button onclick={() => { store.setStatus(item.id, 'done', false); askCascade = false; }}>
          Just this one
        </button>
        <button class="quiet" onclick={() => (askCascade = false)}>Cancel</button>
      </div>
      <label class="remember">
        <input type="checkbox" onchange={(e) => {
          if ((e.target as HTMLInputElement).checked) store.setSetting('parent.completes_children', 'always');
        }} />
        Remember my choice
      </label>
    </div>
  {/if}
{/if}

<style>
  .row {
    position: relative;
    padding: 3px var(--gutter) 3px calc(var(--gutter) - 2px);
    border-radius: 4px;
    background: var(--bg);
    list-style: none;
    cursor: default;
  }
  .row:hover { background: color-mix(in srgb, var(--bg, transparent) 100%, var(--accent) 3%); }

  /* The user's background swatches are always light pastels, so a tinted row has to
     carry light-theme ink no matter what the page theme is — otherwise dark mode
     paints near-white text onto pale yellow. Re-scoping the tokens fixes the whole
     subtree at once, checkbox included. */
  .row.tinted {
    --ink: #15171C;
    --ink-soft: #4A4F5A;
    --ink-faint: #767B85;
    --surface: #FFFFFF;
    --rule: #D6D8DE;
    /* body's `color` resolved var(--ink) before this scope existed, and inheritance
       carries the computed value — so the token must be re-applied here explicitly. */
    color: var(--ink);
  }
  .row.sub { padding-left: 0; padding-right: 0; }

  /* Drop indicator: a rule, in keeping with the rest of the structure. */
  .row[data-edge='top']::before,
  .row[data-edge='bottom']::after {
    content: ''; position: absolute; left: 4px; right: 4px; height: 2px;
    background: var(--accent); border-radius: 1px;
  }
  .row[data-edge='top']::before { top: -1px; }
  .row[data-edge='bottom']::after { bottom: -1px; }

  :global(.row.is-dragging) { opacity: .4; }

  .line { display: flex; align-items: flex-start; gap: 7px; }

  .title {
    flex: 1 1 auto; min-width: 0;
    text-align: left; font-size: 13.5px; line-height: 1.35;
    word-break: break-word; hyphens: auto;
    padding: 0; border-radius: 2px;
  }

  /* Done: greyed and struck. An achievement, quietly acknowledged. */
  .done .title { color: var(--ink-faint); text-decoration: line-through; text-decoration-thickness: 1px; }

  /* Won't-do: a decision, not a win. Dimmed and dotted, never struck —
     striking through reads as "handled". */
  .wont { border-left: 1.5px dotted var(--wont); border-radius: 0 4px 4px 0; }
  .wont .title { color: var(--wont); opacity: .85; }

  .ghost { opacity: .45; }

  .edit {
    flex: 1 1 auto; min-width: 0;
    background: var(--surface); border: 1px solid var(--accent);
    border-radius: 3px; padding: 1px 4px; margin: -2px 0;
    font-size: 13.5px; outline: none;
  }
  .subdraft { margin-left: 20px; margin-top: 3px; width: calc(100% - 20px); }

  .marks { display: flex; align-items: center; gap: 3px; flex: 0 0 auto; padding-top: 1px; }
  .emoji { font-size: 12.5px; line-height: 1; }
  .flag { font-size: 11px; font-weight: 600; line-height: 1; }
  .urgent { color: var(--danger); }
  .important { color: var(--accent); }

  .meta { display: flex; flex-wrap: wrap; gap: 4px; padding-left: 20px; }
  .meta:empty { display: none; }

  .chip {
    font-size: 11.5px; color: var(--ink-soft);
    padding: 0 4px; border-radius: 3px;
    background: color-mix(in srgb, var(--ink) 4%, transparent);
  }
  .chip.soft { color: var(--ink-faint); background: none; padding-left: 0; }
  .progress { display: inline-flex; align-items: center; gap: 2px; }
  .caret {
    width: 8px; height: 8px; fill: none; stroke: currentColor;
    stroke-width: 1.3; stroke-linecap: round; stroke-linejoin: round;
    transition: transform var(--t-fast) var(--ease);
  }
  .caret.collapsed { transform: rotate(-90deg); }

  .children { list-style: none; margin: 2px 0 0; padding: 0 0 0 20px; }
  .children :global(.row) { padding-top: 2px; padding-bottom: 2px; }

  .ask {
    position: fixed; inset: auto 0 24px; margin: 0 auto; width: max-content; z-index: 70;
    background: var(--surface); border: 1px solid var(--rule); border-radius: 10px;
    padding: 12px 14px; box-shadow: 0 12px 32px -12px color-mix(in srgb, var(--ink) 30%, transparent);
  }
  .ask p { margin: 0 0 8px; font-size: 13px; }
  .ask-actions { display: flex; gap: 6px; }
  .ask-actions button {
    padding: 4px 10px; border: 1px solid var(--rule); border-radius: 5px; font-size: 12.5px;
  }
  .ask-actions button:hover { border-color: var(--accent); }
  .ask-actions .quiet { border-color: transparent; color: var(--ink-soft); }
  .remember { display: flex; align-items: center; gap: 5px; margin-top: 8px; font-size: 11.5px; color: var(--ink-soft); }
</style>
