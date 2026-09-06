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
  import { texClass } from '../textures.ts';
  import NotePeek from './NotePeek.svelte';

  let { row, index, containerType, containerId, depth = 0 }:
    { row: Row; index: number; containerType: ContainerType; containerId: string | null; depth?: number } = $props();

  const item = $derived(store.item(row.itemId));
  const children = $derived(item ? store.children(item.id) : []);
  const doneCount = $derived(children.filter(c => c.status === 'done').length);
  const lists = $derived(store.state?.listsByItem[row.itemId] ?? []);
  const hasNotes = $derived(!!item?.note_preview);
  const texture = $derived(item?.texture ?? store.state?.listTextureByItem[row.itemId] ?? null);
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
  let peek = $state<DOMRect | null>(null);
  let peekTimer: ReturnType<typeof setTimeout>;
  let listBadgeW = $state(0);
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
  // How much room the stapled badges need. A float spacer of this width sits at the
  // start of the title so only the FIRST line shortens — padding the whole row would
  // narrow every line for a badge that only overhangs one corner.
  const priCount = $derived(
    (item?.is_urgent || item?.is_important ? 1 : 0) + (item?.is_important ? 1 : 0));
  const compact = $derived(s['view.compact'] === 'true');
  // 'truncate' clips with an ellipsis and reveals the whole thing on hover;
  // 'wrap' just lets it flow onto another line.
  const overflowMode = $derived(s['compact.overflow'] ?? 'truncate');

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
    class:listed={s['show.emoji'] === 'true' && lists.length > 0 && depth === 0}
    class:trunc={compact && overflowMode === 'truncate'}
    class:flow={compact && overflowMode === 'wrap'}
    style:--bg={cardBg}
    style:--outline={item.checkbox_color ? `var(--c-${item.checkbox_color})` : 'transparent'}
    class:outlined={s['show.colors'] === 'true' && !!item.checkbox_color}
    use:dragItem={{ kind: 'item', itemId: item.id, placementId: row.placementId,
                    from: { containerType, containerId } }}
    use:dropRow={{ kind: 'row', placementId: row.placementId, itemId: item.id, index,
                   containerType, containerId, onEdge: (e) => (edge = e === 'top' || e === 'bottom' ? e : null) }}
    data-edge={edge}
    oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY }; }}
    onmouseenter={(e) => {
      if (!hasNotes) return;
      const el = e.currentTarget as HTMLElement;
      clearTimeout(peekTimer);
      peekTimer = setTimeout(() => (peek = el.getBoundingClientRect()), 380);
    }}
    onmouseleave={() => { clearTimeout(peekTimer); peek = null; }}
    role="listitem"
    onclick={() => { if (!editing) store.openItemId = item.id; }}
    onkeydown={(e) => {
      if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); store.openItemId = item.id; }
      if (e.key === 'Enter' && e.shiftKey && !item.parent_id) { e.preventDefault(); addingSub = true; }
      if (e.key === 'Backspace' && (e.metaKey || e.altKey)) { e.preventDefault(); store.remove(item.id); }
    }}
    tabindex="0"
  >
    <!-- The texture rides in its own layer rather than on the card's class, so it
         composes with any background colour and never fights the card's own classes. -->
    {#if s['show.colors'] === 'true' && texture}
      <span class="tex {texClass(texture)}" aria-hidden="true"></span>
    {/if}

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
        <button class="title" onclick={startEdit} title="Click to rename">
          {#if !compact && priCount && s['show.priority'] === 'true'}
            <span class="pri-gap" style:--pw={`${priCount * 25 + 4}px`} aria-hidden="true"></span>
          {/if}{item.title || 'Untitled'}</button>
      {/if}

      {#if hasNotes}
        <span class="has-notes" title="Has notes" aria-label="Has notes">
          <svg viewBox="0 0 12 12" aria-hidden="true">
            <path d="M2.5 3h7M2.5 6h7M2.5 9h4" />
          </svg>
        </span>
      {/if}

    {#if s['show.dates'] === 'true' && item.due_time || item.daypart || children.length || lists.length}
        <div class="meta">
          {#if s['show.dates'] === 'true' && item.due_time}
            <span class="chip time">{formatTime(item.due_time)}</span>
          {:else if s['show.dayparts'] === 'true' && dp}
            <span class="chip daypart" class:night={item.daypart === 'night'}
              style:--dp={`var(--c-${dp.color})`}>
              <span class="dp-icon">{dp.icon}</span>{compact ? '' : dp.label}
            </span>
          {/if}

          <!-- Compact only: with no room to staple a badge to the bottom edge, the
               list rides here instead. Its emoji stands in for the name when it has one. -->
          {#if s['show.emoji'] === 'true' && compact}
            {#each lists as l}
              <span class="tag" class:tinted={!!l.color} style:--tg={l.color ? `var(--c-${l.color})` : 'transparent'}>
                {#if l.emoji}<span class="tag-e">{l.emoji}</span>{:else}{l.name}{/if}
              </span>
            {/each}
          {/if}

          {#if s['show.priority'] === 'true' && compact && (item.is_urgent || item.is_important)}
            {#if item.is_urgent && item.is_important}
              <span class="pri vurgent" title="Very urgent">‼</span>
            {:else if item.is_urgent}
              <span class="pri urgent" title="Urgent">!</span>
            {/if}
            {#if item.is_important}<span class="pri important" title="Important">★</span>{/if}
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


        </div>
      {/if}
    </div>

    <!-- Priority reads from the edge of the card, like a staple through the corner,
         so it is legible without competing with the title. Urgent AND important is
         "very urgent" — the same pair that maps to TickTick priority 5. -->
    {#if s['show.priority'] === 'true' && (item.is_urgent || item.is_important) && depth === 0 && !compact}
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

    <!-- The list staples to the opposite corner from priority: same vocabulary,
         different corner, so the two never read as one group. Not in compact — a
         28px row has no edge to hang it off without hitting the card below, so
         there the list rides inline in the metadata instead. -->
    {#if s['show.emoji'] === 'true' && lists.length && depth === 0 && !compact}
      <span class="list-badges" bind:clientWidth={listBadgeW}>
        {#each lists as l}
          <span class="list-badge" class:tinted={!!l.color}
            style:--lb={l.color ? `var(--c-${l.color})` : 'var(--surface)'}>
            {#if l.emoji}<span class="lb-e">{l.emoji}</span>{/if}{l.name}
          </span>
        {/each}
      </span>
    {/if}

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

  {#if peek && item.note_preview}
    <NotePeek anchor={peek} text={item.note_preview} title={item.title} />
  {/if}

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
    margin: 0 var(--gutter) 16px;   /* room for the badges stapled over both edges */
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

  .tex {
    position: absolute; inset: 0; border-radius: inherit; pointer-events: none;
  }
  /* One wrapping row. Normally the metadata takes a full-width basis and so falls
     onto its own line under the title; in compact it shrinks to content and rides
     alongside. Same markup, no duplicate branches. */
  .line {
    position: relative;
    display: flex; flex-wrap: wrap; align-items: flex-start; gap: 7px;
  }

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

  .has-notes {
    flex: 0 0 auto; display: grid; place-items: center;
    width: 13px; height: 13px; margin-top: 2px; color: var(--ink-faint);
  }
  .has-notes svg { width: 11px; height: 11px; fill: none; stroke: currentColor; stroke-width: 1.6; stroke-linecap: round; }
  .card:hover .has-notes { color: var(--ink); }

  /* The list is the tag, so it carries its name and not just its glyph. */
  .tag {
    display: inline-flex; align-items: center; gap: 3px;
    font-size: 11px; font-weight: 500; color: var(--ink-soft);
    padding: 0 5px; border-radius: 999px;
    border: 1.5px solid color-mix(in srgb, var(--ink) 20%, transparent);
    max-width: 110px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .tag.tinted { background: var(--tg); color: var(--ink); border-color: color-mix(in srgb, var(--ink) 28%, transparent); }
  .tag-e { font-size: 11px; line-height: 1; }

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

  .list-badges {
    position: absolute; bottom: -9px; right: 10px; z-index: 3;
    display: flex; gap: 4px; max-width: calc(100% - 24px);
  }
  .list-badge {
    display: inline-flex; align-items: center; gap: 3px;
    font-family: var(--display); font-size: 10px; font-weight: 700;
    letter-spacing: .02em;
    padding: 1px 6px; border-radius: 5px;
    border: var(--bw) solid var(--line);
    box-shadow: 2px 2px 0 var(--shadow);
    background: var(--surface); color: var(--ink);
    transform: rotate(-2deg);
    overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .list-badge.tinted { background: var(--lb); }
  .lb-e { font-size: 10px; line-height: 1; }

  /* Compact has no vertical slack to staple into, so priority rides in the row.
     Same colours, no rotation or shadow — it is a chip here, not a staple. */
  .pri {
    display: grid; place-items: center;
    min-width: 17px; height: 15px; padding: 0 3px;
    font-family: var(--display); font-size: 11px; font-weight: 700; line-height: 1;
    border: 1.5px solid var(--line); border-radius: 4px;
  }
  .pri.urgent, .pri.vurgent { background: var(--danger); color: #fff; }
  .pri.vurgent { letter-spacing: -.04em; }
  .pri.important { background: var(--accent); color: var(--accent-ink); }

  /* A second ring, offset outside the border — the user's own highlight. */
  .card.outlined { outline: 3px solid var(--outline); outline-offset: 2px; }

  .meta {
    position: relative;
    display: flex; flex-wrap: wrap; align-items: center; gap: 7px;
    flex: 1 0 100%;                 /* own line */
    padding-left: 16px; margin-top: 1px;
    /* keep clear of the list badge stapled to the bottom-right corner */
    padding-right: var(--reserve, 0px);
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
  /* Night is dark, so its label has to invert. */
  .chip.daypart.night { color: var(--c-night-ink); border-color: var(--c-night); }
  .dp-icon { font-size: 11px; line-height: 1; }

  /* Compact.
     Shrinking the type was the wrong lever — it bought a few pixels and cost
     legibility, which is the one thing a planning surface cannot spend. The height of
     a card is mostly vertical padding, the gap to the next card, and the second row
     that metadata sits on. So compact keeps the title at full size and instead:
       · collapses the metadata onto the title's own row,
       · clamps the title to one line,
       · halves the padding and the gap between cards.
     Same type, roughly half the height. */
  .card.compact { padding: 3px 8px; margin-bottom: 10px; }
  .card.compact .line { align-items: center; gap: 7px; flex-wrap: nowrap; min-width: 0; }
  /* A float the text flows around, so the stapled badge never lands on a word. */
  .pri-gap { float: right; width: var(--pw); height: 12px; }

  /* The list badge overhangs the bottom edge, so a card that has one grows a strip of
     padding for it to hang into. Otherwise it lands on whatever the last row is. */
  .card.listed:not(.compact) { padding-bottom: 13px; }

  .card.compact .title {
    font-size: 14px;                     /* unchanged — this is the point */
    line-height: 1.3;
    flex: 1 1 0%; min-width: 0;          /* shrinks before the metadata does */
  }

  /* Truncate: one line with an ellipsis, and the full text on hover. The card grows
     downward from its own top edge, so the pointer stays on it while it expands. */
  .card.trunc .title { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .card.trunc:hover, .card.trunc:focus-within { z-index: 4; }
  .card.trunc:hover .title,
  .card.trunc:focus-within .title { white-space: normal; overflow: visible; }
  .card.trunc:hover .line,
  .card.trunc:focus-within .line { flex-wrap: wrap; align-items: flex-start; }

  /* Flow: just let it wrap. Cards vary in height; nothing is ever hidden. */
  .card.flow .line { flex-wrap: wrap; align-items: flex-start; }
  .card.flow .title { white-space: normal; }
  /* metadata joins the title's row instead of opening a second one */
  .card.compact .meta {
    margin: 0; padding: 0;
    flex: 0 1 auto; flex-wrap: nowrap; gap: 5px;   /* rides alongside the title */
    min-width: 0; overflow: hidden;
  }
  .card.flow .meta, .card.trunc:hover .meta, .card.trunc:focus-within .meta {
    flex: 1 0 100%; overflow: visible; flex-wrap: wrap;
  }
  .card.compact .chip.daypart { padding: 0 3px; gap: 0; }
  .card.compact .tag { max-width: 84px; padding: 0 4px; }
  /* Lifted almost entirely clear of the row: a 28px card has no spare height, and
     a staple hanging into it would sit on top of the metadata beside it. */
  .card.compact .badges { top: -10px; right: 8px; }
  .card.compact .badge { min-width: 18px; height: 16px; font-size: 11px; }
  .card.compact .has-notes { margin-top: 0; }
  .card.compact .children { padding-left: 18px; }
  /* A nested subtask is its own component instance and picks up .compact itself, so
     restate its geometry at higher specificity. */
  .card.sub.compact { padding: 1px 0 1px 2px; margin: 2px 0 0; }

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

  .children { list-style: none; margin: 3px 0 0; padding: 0 0 0 20px; position: relative; }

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
