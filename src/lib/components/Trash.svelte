<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dropTargetForElements, monitorForElements }
    from '@atlaskit/pragmatic-drag-and-drop/element/adapter';

  let el = $state<HTMLDivElement>();
  let dragging = $state(false);
  let over = $state(false);

  // Only appears while something is in flight — a bin sitting there all day is
  // clutter, and an accidental drop onto it would be worse.
  $effect(() => monitorForElements({
    onDragStart: () => (dragging = true),
    onDrop: () => { dragging = false; over = false; },
  }));

  $effect(() => {
    if (!el) return;
    return dropTargetForElements({
      element: el,
      canDrop: ({ source }) => {
        const k = (source.data as any).kind;
        return k === 'item' || k === 'sublist';
      },
      getData: () => ({ kind: 'trash' }) as any,
      onDragEnter: () => (over = true),
      onDragLeave: () => (over = false),
      onDrop: async ({ source }) => {
        over = false;
        const d = source.data as any;
        if (d.kind === 'item') {
          await store.remove(d.itemId);                       // soft delete, undoable
        } else if (d.kind === 'sublist') {
          const name = store.state?.categories.flatMap(c => c.sublists)
            .find(sl => sl.id === d.sublistId)?.name ?? 'list';
          await api.del(`/sublists/${d.sublistId}`);
          await store.load({ silent: true });
          store.showToast(`Deleted list “${name}”`, async () => {
            await api.patch(`/sublists/${d.sublistId}`, { restore: true });
            await store.load({ silent: true });
          });
        }
      },
    });
  });
</script>

{#if dragging}
  <div bind:this={el} class="trash" class:over aria-label="Drop here to delete">
    <svg viewBox="0 0 24 24" aria-hidden="true">
      <path d="M4 7h16M9 7V5h6v2M6 7l1 13h10l1-13" />
      {#if over}<path class="lid" d="M9 11v6M15 11v6" />{/if}
    </svg>
    <span>{over ? 'release to delete' : 'drop to delete'}</span>
  </div>
{/if}

<style>
  .trash {
    position: fixed; right: 22px; bottom: 22px; z-index: 75;
    display: flex; flex-direction: column; align-items: center; gap: 5px;
    padding: 13px 17px;
    background: var(--surface);
    border: var(--bw) dashed var(--line);
    border-radius: 12px;
    box-shadow: 4px 4px 0 var(--shadow);
    font-family: var(--display); font-weight: 700; font-size: 10.5px;
    letter-spacing: .04em; text-transform: uppercase; color: var(--ink-soft);
    animation: rise 160ms var(--spring);
    pointer-events: auto;
  }
  @keyframes rise { from { opacity: 0; transform: translateY(14px) scale(.9) } }

  .trash.over {
    background: var(--danger); color: #fff;
    border-style: solid; border-color: var(--line);
    transform: scale(1.07);
    box-shadow: 5px 5px 0 var(--shadow);
  }
  svg {
    width: 26px; height: 26px; fill: none; stroke: currentColor;
    stroke-width: 2; stroke-linecap: round; stroke-linejoin: round;
  }
  .trash.over svg { animation: shake 260ms var(--ease); }
  @keyframes shake {
    0%, 100% { transform: rotate(0) }
    30% { transform: rotate(-9deg) }
    65% { transform: rotate(7deg) }
  }
</style>
