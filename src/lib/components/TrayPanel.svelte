<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { focusOnMount } from '../actions.ts';
  import Column from './Column.svelte';
  import ColorPicker from './ColorPicker.svelte';
  import { dropTargetForElements } from '@atlaskit/pragmatic-drag-and-drop/element/adapter';

  /**
   * A floating, movable, resizable panel of holding tabs. The Inbox is one of them
   * (unless it is pinned to its own column); "Saved for later" is the other built-in;
   * any number more can be added, browser-style.
   */
  // The Inbox appears here only when it has been placed into the panel.
  const inboxFloating = $derived(store.settings['pane.inbox.place'] === 'floating');
  const importantFloating = $derived(store.settings['pane.important.place'] === 'floating');
  const trays = $derived((store.state?.trays ?? []).filter(t => !(t.id === 'inbox' && !inboxFloating)));

  /** Important is a pane, not a tray, but it can live here as a tab all the same. */
  const tabs = $derived([
    ...trays.map(t => ({ ...t, pane: null as null | 'inbox' | 'important' })),
    ...(importantFloating && store.state
      ? [{ ...store.state.important, id: 'important', name: 'Important', emoji: '⭐',
           color: store.settings['pane.important.color'] || null, built_in: 1,
           pane: 'important' as const }]
      : []),
  ]);
  const active = $derived(tabs.find(t => t.id === store.activeTray) ?? tabs[0]);
  const DEFAULT_BOX = { x: 16, y: 16, w: 320, h: 340 };

  /**
   * Restored at initialisation, NOT in an $effect. An effect that both reads and
   * writes `box` depends on what it assigns, so it re-runs itself forever — which
   * only showed up once the panel had been moved and there was something to restore.
   * The route is client-only (`ssr = false`), so localStorage is available here.
   */
  function restored<T>(key: string, fallback: T): T {
    try {
      const raw = localStorage.getItem(key);
      return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
    } catch { return fallback; }
  }

  let box = $state(restored('tray-panel', DEFAULT_BOX));
  // Starts collapsed: it floats over the board, and a panel that covers the Important
  // column before you have asked for it is worse than one extra click.
  let collapsed = $state(localStorage.getItem('tray-collapsed') !== 'false');
  let mode: 'move' | 'resize' | null = null;
  let origin = { px: 0, py: 0, x: 0, y: 0, w: 0, h: 0 };
  let renaming = $state<string | null>(null);
  let coloring = $state<{ id: string; pane: string | null; value: string | null; x: number; y: number } | null>(null);
  let adding = $state(false);
  let draft = $state('');

  const persist = () => localStorage.setItem('tray-panel', JSON.stringify(box));

  function grab(kind: 'move' | 'resize', e: PointerEvent) {
    mode = kind;
    origin = { px: e.clientX, py: e.clientY, ...box };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function drag(e: PointerEvent) {
    if (!mode) return;
    const dx = e.clientX - origin.px, dy = e.clientY - origin.py;
    if (mode === 'move') {
      // y is measured from the bottom, so the panel stays put when the window resizes.
      box = {
        ...box,
        x: Math.max(4, Math.min(innerWidth - box.w - 4, origin.x + dx)),
        y: Math.max(4, Math.min(innerHeight - 60, origin.y - dy)),
      };
    } else {
      box = {
        ...box,
        w: Math.max(220, Math.min(innerWidth - box.x - 8, origin.w + dx)),
        h: Math.max(140, Math.min(innerHeight - 60, origin.h - dy)),
      };
    }
  }
  function release() { if (mode) { mode = null; persist(); } }

  async function addTray() {
    const name = draft.trim(); draft = ''; adding = false;
    if (!name) return;
    const { id } = await api.post('/trays', { name });
    await store.load({ silent: true });
    store.activeTray = id;
  }
  async function rename(id: string, name: string) {
    renaming = null;
    if (name.trim()) { await api.patch(`/trays/${id}`, { name: name.trim() }); await store.load({ silent: true }); }
  }
  /** Dropping a pinned pane on the tab strip moves it in here. */
  function paneDrop(node: HTMLElement) {
    return { destroy: dropTargetForElements({
      element: node,
      canDrop: ({ source }) => (source.data as any).kind === 'pane',
      getData: () => ({ paneZone: 'floating' }) as any,
      onDragEnter: () => node.classList.add('pane-over'),
      onDragLeave: () => node.classList.remove('pane-over'),
      onDrop: ({ source }) => {
        node.classList.remove('pane-over');
        const pane = (source.data as any).paneId;
        store.setSetting(`pane.${pane}.place`, 'floating');
        store.activeTray = pane;
        collapsed = false;
      },
    }) };
  }

  async function setColor(t: { id: string; pane: string | null }, color: string | null) {
    if (t.pane) await store.setSetting(`pane.${t.pane}.color`, color ?? '');
    else { await api.patch(`/trays/${t.id}`, { color }); await store.load({ silent: true }); }
  }

  async function close(id: string, name: string) {
    await api.del(`/trays/${id}`);
    store.activeTray = null;
    await store.load({ silent: true });
    store.showToast(`Closed “${name}”`);
  }
</script>

<svelte:window onpointermove={drag} onpointerup={release} />

{#if tabs.length}
  <section
    class="panel brut"
    class:collapsed
    style={`left:${box.x}px; bottom:${box.y}px; width:${box.w}px; ${collapsed ? '' : `height:${box.h}px`}`}
    aria-label="Trays"
  >
    <!-- Resize from the top-right: the panel is anchored bottom-left, so that corner
         is the one that grows it. -->
    {#if !collapsed}
      <button class="resize" onpointerdown={(e) => grab('resize', e)}
        aria-label="Resize" title="Drag to resize"></button>
    {/if}

    <!-- The strip is both the tab bar and the panel's drag handle. -->
    <div class="tabs" role="tablist" tabindex="-1" use:paneDrop onpointerdown={(e) => {
      if ((e.target as HTMLElement).closest('button, input')) return;
      grab('move', e);
    }}>
      {#each tabs as t (t.id)}
        {#if renaming === t.id}
          <input class="mini" value={t.name} use:focusOnMount
            onblur={(e) => rename(t.id, (e.target as HTMLInputElement).value)}
            onkeydown={(e) => { e.stopPropagation();
              if (e.key === 'Enter') rename(t.id, (e.currentTarget as HTMLInputElement).value);
              if (e.key === 'Escape') renaming = null; }} />
        {:else}
          <button class="tab" class:on={t.id === active?.id} role="tab"
            aria-selected={t.id === active?.id}
            onclick={() => {
              if (!collapsed && t.id === active?.id) { collapsed = true; }
              else { store.activeTray = t.id; collapsed = false; }
              localStorage.setItem('tray-collapsed', String(collapsed));
            }}
            ondblclick={() => { if (!t.pane) renaming = t.id; }}
            oncontextmenu={(e) => { e.preventDefault();
              const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
              coloring = { id: t.id, pane: t.pane, value: t.color, x: r.left, y: r.bottom + 5 }; }}
            class:tinted={!!t.color}
            style:--tb={t.color ? `var(--c-${t.color})` : 'transparent'}
            title="Double-click to rename · right-click for a colour">
            {#if t.emoji}<span class="e">{t.emoji}</span>{/if}
            <span class="n">{t.name}</span>
            <span class="ct">{t.rows.length}</span>
            {#if !t.built_in && !t.pane}
              <span class="x" role="button" tabindex="-1" aria-label={`Close ${t.name}`}
                onclick={(e) => { e.stopPropagation(); close(t.id, t.name); }}
                onkeydown={() => {}}>×</span>
            {/if}
          </button>
        {/if}
      {/each}

      {#if adding}
        <input class="mini" placeholder="Tab name…" bind:value={draft} use:focusOnMount
          onblur={addTray}
          onkeydown={(e) => { e.stopPropagation();
            if (e.key === 'Enter') addTray();
            if (e.key === 'Escape') { draft = ''; adding = false; } }} />
      {:else}
        <button class="plus" onclick={() => (adding = true)} aria-label="New tab" title="New tab">+</button>
      {/if}

      <button class="fold" onclick={() => { collapsed = !collapsed; localStorage.setItem('tray-collapsed', String(collapsed)); }}
        aria-label={collapsed ? 'Expand' : 'Collapse'} title={collapsed ? 'Expand' : 'Collapse'}>
        {collapsed ? '▴' : '▾'}
      </button>
    </div>

    {#if !collapsed && active}
      <div class="body">
        <Column column={active} defaults={active.pane === 'important' ? { is_important: true } : {}} />
      </div>
    {/if}
  </section>
{/if}

{#if coloring}
  <ColorPicker x={coloring.x} y={coloring.y} value={coloring.value} title="Tab colour"
    onpick={(c) => setColor({ id: coloring!.id, pane: coloring!.pane }, c)}
    onclose={() => (coloring = null)} />
{/if}

<style>
  .panel {
    position: fixed; z-index: 30;
    display: flex; flex-direction: column;
    border-radius: 10px; overflow: hidden;
    background: var(--surface);
  }
  .panel.collapsed { height: auto; }
  /* It floats, so it does not lift on hover the way a card does. */
  .panel:hover { transform: none; box-shadow: var(--lift) var(--lift) 0 var(--shadow); }

  .resize {
    position: absolute; top: 0; right: 0; width: 18px; height: 18px; z-index: 3;
    cursor: nesw-resize;
    background: linear-gradient(45deg, transparent 50%, var(--ink-faint) 50% 62%, transparent 62%);
  }
  .resize:hover { background: linear-gradient(45deg, transparent 50%, var(--accent) 50% 62%, transparent 62%); }

  .tabs {
    display: flex; align-items: center; gap: 3px;
    padding: 5px 22px 5px 6px;
    border-bottom: var(--bw) solid var(--line);
    background: var(--paper);
    cursor: grab; flex: 0 0 auto;
    overflow-x: auto;
  }
  .tabs:active { cursor: grabbing; }

  .tab {
    display: flex; align-items: center; gap: 4px;
    padding: 3px 7px; border-radius: 6px;
    border: 1.5px solid transparent;
    font-family: var(--display); font-weight: 700; font-size: 11.5px;
    color: var(--ink-soft); white-space: nowrap;
  }
  .tab:hover { background: color-mix(in srgb, var(--ink) 8%, transparent); }
  .tab.on {
    background: var(--surface); color: var(--ink);
    border-color: var(--line); box-shadow: 2px 2px 0 var(--shadow);
  }
  .tab.tinted { background: var(--tb); color: var(--ink); }
  :global(.tabs.pane-over) { box-shadow: inset 0 0 0 2px var(--accent); }
  .e { font-size: 11px; }
  .n { max-width: 108px; overflow: hidden; text-overflow: ellipsis; }
  .ct { font-size: 10px; color: var(--ink-faint); }
  .x { font-size: 12px; line-height: 1; opacity: .5; padding: 0 1px; }
  .x:hover { opacity: 1; color: var(--danger); }

  .plus, .fold {
    width: 20px; height: 20px; flex: 0 0 auto; display: grid; place-items: center;
    border: 1.5px solid var(--line); border-radius: 5px;
    font-size: 11px; color: var(--ink-soft); background: var(--surface);
  }
  .plus:hover, .fold:hover { background: var(--accent); color: var(--accent-ink); }
  .fold { margin-left: auto; }

  .mini {
    padding: 2px 6px; width: 118px;
    border: var(--bw) solid var(--accent); border-radius: 5px;
    background: var(--surface); font-size: 11.5px; outline: none;
  }

  .body { flex: 1 1 auto; overflow-y: auto; padding-top: 8px; min-height: 0; }
</style>
