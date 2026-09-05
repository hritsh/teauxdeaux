<script lang="ts">
  import ItemRow from './ItemRow.svelte';
  import { focusOnMount } from '../actions.ts';
  import { store, type ContainerType, type Row } from '../store.svelte.ts';
  import { dragItem, dropRow } from '../dnd.ts';
  import Checkbox from './Checkbox.svelte';
  import ContextMenu from './ContextMenu.svelte';
  import QuickEdit from './QuickEdit.svelte';
  import { formatTime } from '$shared/parse.ts';
  import { daypart } from '../daypart.ts';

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
      .filter(a => a.type === 'day' || a.type === 'important' || a.type === 'inbox'),
  );

  let editing = $state(false);
  let draft = $state('');
  let menu = $state<{ x: number; y: number } | null>(null);
  let tagging = $state<{ x: number; y: number } | null>(null);
  let addingSub = $state(false);
  let subDraft = $state('');
  let askCascade = $state(false);
  let edge = $state<string | null>(null);
  let justDone = $state(false);

  // Precedence: an explicit colour on the item beats the colour it inherits from its
  // list, which in turn beats the opt-in "important is red" rule.
  const listColor = $derived(store.state?.listColorByItem[row.itemId] ?? null);
  const cardBg = $derived.by(() => {
    if (s['show.colors'] !== 'true') return 'var(--surface)';
    if (item?.bg_color) return `var(--c-${item.bg_color})`;
    if (listColor) return `var(--c-${listColor})`;
    if (s['important.red'] === 'true' && item?.is_important) return 'var(--c-red)';
    return 'var(--surface)';
  });

  const dp = $derived(daypart(item?.daypart));
  const compact = $derived(s['view.compact'] === 'true');

  function startEdit(e?: Event) {
    e?.stopPropagation();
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
      if (pref === 'never')  return store.setStatus(item.id, 'done', false);
      askCascade = true;
      return;
    }
    // the one completion moment
    if (item.status !== 'done') {
      justDone = true;
      setTimeout(() => (justDone = false), 420);
    }
    await store.toggleDone(item.id);
  }

  const toggleWontDo = (e: Event) => {
    e.stopPropagation();
    if (item) store.setStatus(item.id, item.status === 'wont_do' ? 'open' : 'wont_do');
  };

  const menuEntries = $derived.by(() => {
    if (!item) return [];
    return [
      { label: 'Open', action: () => (store.openItemId = item.id), hint: '↵' },
      { label: 'Rename', action: () => startEdit() },
      ...(item.parent_id ? [] : [{ label: 'Add subtask', action: () => { addingSub = true; }, hint: '⇧↵' }]),
      { label: 'Tag or schedule…', action: () => { tagging = { x: 0, y: 0 }; } },
      'sep' as const,
      item.status === 'wont_do'
        ? { label: 'Reopen', action: () => store.setStatus(item.id, 'open') }
        : { label: "Won't do", action: () => store.setStatus(item.id, 'wont_do') },
      ...(elsewhere.length
        ? [{ label: `Remove from this ${containerType === 'day' ? 'day' : 'list'}`,
             action: () => store.unplace(row.placementId) }]
        : []),
      'sep' as const,
      { label: 'Delete', action: () => store.remove(item.id), danger: true, hint: '⌘⌫' },
    ];
  });
</script>

{#if item}
  <!-- The whole card is a click target that opens the item, and it is reachable and
       operable from the keyboard (tabindex + Enter below). It stays an <li> because
       it is a real list item that also drags; wrapping it in a <button> would break
       both the drag source and the nested controls. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <li
    class="card"
    class:brut={depth === 0}
    class:done={item.status === 'done'}
    class:wont={item.status === 'wont_do'}
    class:sub={depth > 0}
    class:ghost={hidden}
    class:pop={justDone}
    class:compact
    style:--bg={cardBg}
    style:--outline={item.checkbox_color ? `var(--c-${item.checkbox_color})` : 'transparent'}
    class:outlined={s['show.colors'] === 'true' && !!item.checkbox_color}
    use:dragItem={{ kind: 'item', itemId: item.id, placementId: row.placementId,
                    from: { containerType, containerId } }}
    use:dropRow={{ kind: 'row', placementId: row.placementId, itemId: item.id, index,
                   containerType, containerId, onEdge: (e) => (edge = e === 'top' || e === 'bottom' ? e : null) }}
    data-edge={edge}
    oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY }; }}
    role="listitem"
    onclick={() => { if (!editing) store.openItemId = item.id; }}
    onkeydown={(e) => {
      if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); store.openItemId = item.id; }
      if (e.key === 'Enter' && e.shiftKey && !item.parent_id) { e.preventDefault(); addingSub = true; }
      if (e.key === 'Backspace' && (e.metaKey || e.altKey)) { e.preventDefault(); store.remove(item.id); }
    }}
    tabindex="0"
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
          use:focusOnMount
          onclick={(e) => e.stopPropagation()}
          onblur={commitEdit}
          onkeydown={(e) => {
            e.stopPropagation();
            if (e.key === 'Enter') { e.preventDefault(); commitEdit(); }
            if (e.key === 'Escape') editing = false;
          }}
        />
      {:else}
        <!-- Clicking the title edits it. Clicking anywhere else opens the card.
             Two targets, never confused. -->
        <button class="title" onclick={startEdit} title="Click to rename">{item.title || 'Untitled'}</button>
      {/if}

      {#if s['show.emoji'] === 'true' && emoji.length}
        <span class="marks">
          {#each emoji as e}<span class="emoji">{e}</span>{/each}
        </span>
      {/if}
    </div>

    {#if s['show.dates'] === 'true' && item.due_time || item.daypart || children.length || elsewhere.length}
      <div class="meta">
        {#if s['show.dates'] === 'true' && item.due_time}
          <span class="chip time">{formatTime(item.due_time)}</span>
        {:else if s['show.dayparts'] === 'true' && dp}
          <span class="chip daypart" style:--dp={`var(--c-${dp.color})`}>
            <span class="dp-icon">{dp.icon}</span>{compact ? '' : dp.label}
          </span>
        {/if}

        {#if children.length && s['show.subtask_progress'] === 'true'}
          <button class="quiet progress" onclick={(e) => { e.stopPropagation(); store.toggleCollapse(item.id); }}
            aria-expanded={!item.collapsed}
            aria-label={`${doneCount} of ${children.length} subtasks done`}>
            <svg class="caret" class:collapsed={!!item.collapsed} viewBox="0 0 8 8" aria-hidden="true">
              <path d="M1.5 3 4 5.5 6.5 3" />
            </svg>{doneCount}/{children.length}
          </button>
        {/if}

        {#if elsewhere.length}
          <span class="quiet" title={`Also appears in ${elsewhere.length} other place(s)`}>↗{elsewhere.length}</span>
        {/if}
      </div>
    {/if}

    <!-- Priority reads from the edge of the card, like a staple through the corner,
         so it is legible without competing with the title. Urgent AND important is
         "very urgent" — the same pair that maps to TickTick priority 5. -->
    {#if s['show.priority'] === 'true' && (item.is_urgent || item.is_important) && depth === 0}
      <span class="badges">
        {#if item.is_urgent && item.is_important}
          <span class="badge vurgent" title="Very urgent">‼</span>
        {:else if item.is_urgent}
          <span class="badge urgent" title="Urgent">!</span>
        {/if}
        {#if item.is_important}<span class="badge important" title="Important">★</span>{/if}
      </span>
    {/if}

    <!-- Reserved space, so revealing the tools never reflows the card. -->
    <div class="tools" class:open={!!menu || !!tagging}>
      <button class="tool" title="Add a tag" aria-label="Add a tag"
        onclick={(e) => { e.stopPropagation(); const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                          tagging = { x: r.left, y: r.bottom + 4 }; }}>+</button>
      <button class="tool" class:on={item.status === 'wont_do'}
        title={item.status === 'wont_do' ? 'Reopen' : "Won't do"}
        aria-label={item.status === 'wont_do' ? 'Reopen' : "Won't do"}
        onclick={toggleWontDo}>⊘</button>
      <button class="tool" title="More" aria-label="More actions"
        onclick={(e) => { e.stopPropagation(); const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                          menu = { x: r.left - 150, y: r.bottom + 4 }; }}>⋯</button>
    </div>

    {#if children.length && !item.collapsed}
      <ul class="children">
        {#each children as child (child.id)}
          <ItemRow row={{ placementId: -1, itemId: child.id, sortOrder: '' }}
            index={0} {containerType} {containerId} depth={depth + 1} />
        {/each}
      </ul>
    {/if}

    {#if addingSub}
      <input class="edit subdraft" placeholder="Subtask…" bind:value={subDraft} use:focusOnMount
        onclick={(e) => e.stopPropagation()}
        onblur={addSub}
        onkeydown={(e) => { e.stopPropagation();
          if (e.key === 'Enter') { e.preventDefault(); addSub(); }
          if (e.key === 'Escape') { addingSub = false; subDraft = ''; } }} />
    {/if}
  </li>

  {#if menu}
    <ContextMenu x={menu.x} y={menu.y} entries={menuEntries} onclose={() => (menu = null)} />
  {/if}
  {#if tagging}
    <QuickEdit x={tagging.x} y={tagging.y} itemId={item.id} onclose={() => (tagging = null)} />
  {/if}

  {#if askCascade}
    <div class="ask brut" role="dialog" aria-label="Complete subtasks too?">
      <p>“{item.title}” has open subtasks.</p>
      <div class="ask-actions">
        <button class="btn" onclick={() => { store.setStatus(item.id, 'done', true); askCascade = false; }}>Complete all</button>
        <button class="btn" onclick={() => { store.setStatus(item.id, 'done', false); askCascade = false; }}>Just this one</button>
        <button class="btn quiet" onclick={() => (askCascade = false)}>Cancel</button>
      </div>
      <label class="remember">
        <input type="checkbox" onchange={(e) => {
          if ((e.target as HTMLInputElement).checked) store.setSetting('parent.completes_children', 'always'); }} />
        Remember my choice
      </label>
    </div>
  {/if}
{/if}

<style>
  .card {
    position: relative;
    list-style: none;
    padding: 6px 8px;
    margin: 0 var(--gutter) 13px;   /* room for the badge that staples over the top edge */
    border-radius: 5px;
    background: var(--bg);
    cursor: pointer;
  }
  .card.sub {
    margin: 4px 0 0; padding: 2px 0 2px 2px;
    border: 0; box-shadow: none; background: none; border-radius: 0;
  }

  /* Drop indicator: a solid bar, in the same visual language as the borders. */
  .card[data-edge='top']::before,
  .card[data-edge='bottom']::after {
    content: ''; position: absolute; left: -2px; right: -2px; height: 4px;
    background: var(--accent); border-radius: 2px; z-index: 2;
  }
  .card[data-edge='top']::before { top: -8px; }
  .card[data-edge='bottom']::after { bottom: -9px; }

  :global(.card.is-dragging) { opacity: .5; transform: rotate(-1.2deg); }

  .line { display: flex; align-items: flex-start; gap: 7px; }

  /* The task itself is the thing you are here to read. Everything else steps back. */
  .title {
    flex: 1 1 auto; min-width: 0;
    text-align: left; font-size: 14px; font-weight: 500; line-height: 1.33;
    letter-spacing: -.005em;
    word-break: break-word; hyphens: auto;
    padding: 0 2px; margin: 0 -2px; border-radius: 3px;
    cursor: text;
  }
  .title:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }

  /* Done: greyed, struck, sunk. An achievement, quietly filed. */
  .done .title { color: var(--ink-faint); text-decoration: line-through; text-decoration-thickness: 1.5px; }
  .done { opacity: .72; }

  /* Won't-do: greyed WITHOUT a strike, dotted left rule. A decision, not a win —
     and it stays on the board rather than disappearing. */
  .wont { opacity: .6; border-left: 5px dotted var(--wont); }
  .wont .title { color: var(--ink-soft); text-decoration: none; }

  .ghost { opacity: .4; }

  /* The one completion moment. */
  .pop { animation: stamp 400ms var(--spring); }
  @keyframes stamp {
    0%   { transform: scale(1); }
    28%  { transform: scale(1.035) rotate(-.5deg); }
    100% { transform: scale(1); }
  }

  .edit {
    flex: 1 1 auto; min-width: 0;
    background: var(--surface); color: var(--ink);
    border: var(--bw) solid var(--accent); border-radius: 4px;
    padding: 1px 5px; margin: -3px 0; font-size: 13.5px; outline: none;
  }
  .subdraft { margin-left: 20px; margin-top: 4px; width: calc(100% - 20px); }

  .marks { display: flex; align-items: center; gap: 3px; flex: 0 0 auto; padding-top: 2px; }
  .emoji { font-size: 14px; line-height: 1; }

  /* Staples: they sit over the card's top edge, rotated, so priority reads from the
     board rather than from inside the text block. */
  .badges {
    position: absolute; top: -9px; right: 10px; z-index: 2;
    display: flex; gap: 4px;
  }
  .badge {
    display: grid; place-items: center;
    min-width: 21px; height: 19px; padding: 0 4px;
    font-family: var(--display); font-size: 13px; font-weight: 700; line-height: 1;
    border: var(--bw) solid var(--line); border-radius: 5px;
    box-shadow: 2px 2px 0 var(--shadow);
  }
  .badge.urgent   { background: var(--danger); color: #fff; transform: rotate(-4deg); }
  .badge.vurgent  { background: var(--danger); color: #fff; transform: rotate(-5deg); letter-spacing: -.04em; }
  .badge.important{ background: var(--accent); color: var(--accent-ink); transform: rotate(3deg); }

  /* A second ring, offset outside the border — the user's own highlight. */
  .card.outlined { outline: 3px solid var(--outline); outline-offset: 2px; }

  .meta {
    display: flex; flex-wrap: wrap; align-items: center; gap: 7px;
    padding-left: 23px; margin-top: 4px;
  }
  .chip {
    font-family: var(--display); font-size: 11px; font-weight: 700;
    color: var(--ink); padding: 1px 5px; border-radius: 4px;
    background: color-mix(in srgb, var(--ink) 10%, transparent);
  }
  .chip.daypart {
    display: inline-flex; align-items: center; gap: 3px;
    background: var(--dp);
    border: 1.5px solid color-mix(in srgb, var(--ink) 30%, transparent);
    padding: 0 6px 0 4px;
  }
  .dp-icon { font-size: 11px; line-height: 1; }

  /* Compact: the same information on roughly two-thirds the vertical space. Nothing
     is removed except the daypart's word, which its icon already carries. */
  .card.compact { padding: 3px 7px; margin-bottom: 8px; --box: 14px; }
  .card.compact .title { font-size: 13px; line-height: 1.25; }
  .card.compact .line { gap: 6px; }
  .card.compact .meta { margin-top: 2px; gap: 5px; padding-left: 21px; }
  .card.compact .badges { top: -8px; right: 8px; }
  .card.compact .badge { min-width: 18px; height: 16px; font-size: 11px; }
  .card.compact .emoji { font-size: 12px; }
  .card.compact .children { padding-left: 17px; }
  /* With the word gone, the badge should shrink to fit its icon rather than keep
     the padding that framed the label. */
  .card.compact .chip.daypart { padding: 0 3px; gap: 0; }
  /* A nested subtask is its own component instance, so it picks up .compact itself.
     Restate its geometry at higher specificity, otherwise the compact padding
     overrides the sub padding and children get a box they should not have. */
  .card.sub.compact { padding: 2px 0 2px 2px; margin: 2px 0 0; }
  /* Secondary metadata is plain text, not another bordered pill. The row of pills
     was most of the clutter. */
  .quiet {
    font-size: 11px; color: var(--ink-faint);
    display: inline-flex; align-items: center; gap: 3px;
  }
  .progress:hover { color: var(--ink); }
  .caret {
    width: 8px; height: 8px; fill: none; stroke: currentColor;
    stroke-width: 1.6; stroke-linecap: round; stroke-linejoin: round;
    transition: transform var(--t-fast) var(--ease);
  }
  .caret.collapsed { transform: rotate(-90deg); }

  .tools {
    position: absolute; top: 3px; right: 4px;
    display: flex; gap: 2px;
    /* Above the title, which flows the full width of the row beneath them. Each
       button carries a solid background so text never shows through. */
    z-index: 3;
    padding: 2px; margin: -2px;
    border-radius: 6px;
    background: var(--bg);
    opacity: 0;
    /* Invisible controls must not swallow clicks aimed at the card behind them. */
    pointer-events: none;
    transition: opacity var(--t-fast) var(--ease);
  }
  .card:hover .tools, .tools.open, .card:focus-within .tools {
    opacity: 1; pointer-events: auto;
  }
  .tool {
    width: 19px; height: 19px; display: grid; place-items: center;
    font-size: 12px; line-height: 1; color: var(--ink-soft);
    border: 1.5px solid var(--line); border-radius: 4px;
    background: var(--surface);
  }
  .tool:hover { background: var(--accent); color: var(--accent-ink); border-color: var(--line); }
  .tool.on { background: var(--wont); color: var(--surface); }
  .sub .tools { display: none; }

  .children { list-style: none; margin: 3px 0 0; padding: 0 0 0 20px; }

  .ask {
    position: fixed; inset: auto 0 26px; margin: 0 auto; width: max-content; z-index: 70;
    border-radius: 8px; padding: 13px 15px;
  }
  .ask p { margin: 0 0 9px; font-size: 13px; }
  .ask-actions { display: flex; gap: 6px; }
  .btn {
    font-family: var(--display); font-weight: 500; font-size: 12px;
    padding: 4px 10px; border: var(--bw) solid var(--line); border-radius: 5px;
    background: var(--surface);
  }
  .btn:hover { background: var(--accent); color: var(--accent-ink); }
  .btn.quiet { border-color: transparent; color: var(--ink-soft); }
  .btn.quiet:hover { background: none; color: var(--ink); }
  .remember { display: flex; align-items: center; gap: 6px; margin-top: 9px; font-size: 11.5px; color: var(--ink-soft); }
</style>
