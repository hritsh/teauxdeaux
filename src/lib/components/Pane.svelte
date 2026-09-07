<script lang="ts">
  /**
   * A pinned pane — the Inbox or Important. Both can be dragged between the two halves
   * or into the floating panel, and both can carry a colour so they read as separate
   * from the ordinary day and list columns.
   */
  import { store, type Column } from '../store.svelte.ts';
  import { draggable } from '@atlaskit/pragmatic-drag-and-drop/element/adapter';
  import Column_ from './Column.svelte';
  import ColorPicker from './ColorPicker.svelte';

  let { id, label, column, defaults = {} }:
    { id: 'inbox' | 'important'; label: string; column: Column; defaults?: Record<string, unknown> } = $props();

  const color = $derived(store.settings[`pane.${id}.color`] || null);
  let picking = $state<{ x: number; y: number } | null>(null);

  /** The header is the handle; the drop targets are the halves and the tray panel. */
  function handle(node: HTMLElement) {
    return { destroy: draggable({
      element: node,
      getInitialData: () => ({ kind: 'pane', paneId: id }) as any,
      onDragStart: () => node.closest('.pinned')?.classList.add('pane-dragging'),
      onDrop: () => node.closest('.pinned')?.classList.remove('pane-dragging'),
    }) };
  }
</script>

<aside class="pinned {id}" class:tinted={!!color} style:--pane={color ? `var(--c-${color})` : 'transparent'}>
  <!-- The header is the pane's drag handle and its colour control. -->
  <div class="head" role="toolbar" tabindex="-1" aria-label={`${label} pane`} use:handle
    title="Drag to the other half or into the floating panel · right-click for a colour"
    oncontextmenu={(e) => { e.preventDefault();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      picking = { x: r.left, y: r.bottom + 4 }; }}>
    <span class="pin">{label}</span>
    <span class="count">{column.rows.length}</span>
  </div>
  <div class="body"><Column_ {column} {defaults} /></div>
</aside>

{#if picking}
  <ColorPicker x={picking.x} y={picking.y} value={color} title={`${label} colour`}
    onpick={(c) => store.setSetting(`pane.${id}.color`, c ?? '')}
    onclose={() => (picking = null)} />
{/if}

<style>
  .pinned {
    flex: 0 0 var(--col);
    min-width: 0;
    display: flex; flex-direction: column; min-height: 0;
    border-right: var(--bw) solid var(--line);
    background: color-mix(in srgb, var(--paper) 82%, var(--ink) 4%);
  }
  /* A coloured pane is washed rather than filled, so the cards on it stay readable. */
  .pinned.tinted { background: color-mix(in srgb, var(--pane) 55%, var(--paper)); }
  :global(.pane-dragging) { opacity: .5; }

  .head {
    position: relative; flex: 0 0 auto; height: 64px;
    padding: 0 var(--gutter);
    border-bottom: var(--bw) solid var(--line);
    background: var(--surface);
    cursor: grab;
  }
  .head:active { cursor: grabbing; }
  .pinned.tinted .head { background: var(--pane); }

  .pin {
    position: absolute; bottom: 7px; left: var(--gutter);
    font-family: var(--display); font-weight: 700; font-size: 15px;
    letter-spacing: -.01em; text-transform: uppercase; line-height: 1;
  }
  .count {
    position: absolute; top: 7px; right: var(--gutter);
    font-family: var(--display); font-size: 11px; font-weight: 700; color: var(--ink-faint);
  }
  .inbox .pin { color: var(--ink); }
  .important .pin { color: var(--accent); }
  .pinned.tinted .pin { color: var(--ink); }

  .body { flex: 1 1 auto; overflow-y: auto; overflow-x: hidden; padding-top: 8px; }

  @media (max-width: 760px) { .pinned { flex-basis: 150px; } }
</style>
