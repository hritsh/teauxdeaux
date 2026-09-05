import { draggable, dropTargetForElements, monitorForElements }
  from '@atlaskit/pragmatic-drag-and-drop/element/adapter';
import { combine } from '@atlaskit/pragmatic-drag-and-drop/combine';
import { attachClosestEdge, extractClosestEdge, type Edge }
  from '@atlaskit/pragmatic-drag-and-drop-hitbox/closest-edge';
import { autoScrollForElements } from '@atlaskit/pragmatic-drag-and-drop-auto-scroll/element';
import type { ContainerType } from './store.svelte.ts';

export interface DragItem {
  kind: 'item';
  itemId: string;
  placementId: number | null;
  from: { containerType: ContainerType; containerId: string | null } | null;
}
export interface RowTarget { kind: 'row'; placementId: number; itemId: string; index: number;
  containerType: ContainerType; containerId: string | null }
export interface ColumnTarget { kind: 'column'; containerType: ContainerType; containerId: string | null }

/** Svelte action: make an item row draggable. */
export function dragItem(node: HTMLElement, data: DragItem) {
  let current = data;
  const cleanup = draggable({
    element: node,
    getInitialData: () => ({ ...current }) as any,
    onDragStart: () => node.classList.add('is-dragging'),
    onDrop: () => node.classList.remove('is-dragging'),
  });
  return {
    update(next: DragItem) { current = next; },
    destroy() { cleanup(); },
  };
}

/** Svelte action: a row is a drop target that reports which edge you're nearest. */
export function dropRow(node: HTMLElement, data: RowTarget & { onEdge?: (e: Edge | null) => void }) {
  let current = data;
  // Report the edge back to the component rather than setting a data attribute
  // here: Svelte only keeps CSS whose selectors it can see in the markup, so an
  // imperatively-set attribute gets its styles compiled away as "unused".
  const apply = (edge: Edge | null) => current.onEdge?.(edge);

  const cleanup = dropTargetForElements({
    element: node,
    canDrop: ({ source }) => (source.data as any).kind === 'item',
    getData: ({ input, element }) =>
      attachClosestEdge({ ...current } as any, { input, element, allowedEdges: ['top', 'bottom'] }),
    onDrag: ({ self, source }) => {
      if ((source.data as any).itemId === current.itemId) return apply(null);
      apply(extractClosestEdge(self.data));
    },
    onDragLeave: () => apply(null),
    onDrop: () => apply(null),
  });
  return {
    update(next: RowTarget & { onEdge?: (e: Edge | null) => void }) { current = next; },
    destroy() { apply(null); cleanup(); },
  };
}

/** Svelte action: a column accepts drops on its empty space, and auto-scrolls. */
export function dropColumn(node: HTMLElement, data: ColumnTarget) {
  let current = data;
  const cleanup = combine(
    dropTargetForElements({
      element: node,
      canDrop: ({ source }) => (source.data as any).kind === 'item',
      getData: () => ({ ...current }) as any,
      getIsSticky: () => true,
      onDragEnter: () => node.classList.add('is-over'),
      onDragLeave: () => node.classList.remove('is-over'),
      onDrop: () => node.classList.remove('is-over'),
    }),
    autoScrollForElements({ element: node }),
  );
  return {
    update(next: ColumnTarget) { current = next; },
    destroy() { cleanup(); node.classList.remove('is-over'); },
  };
}

/**
 * One monitor for the whole app. Resolves a drop into a single placement write.
 *
 * Copy semantics are the default and live in the server: `place()` inserts a new
 * appearance and never removes the old one. Dropping within the same container is
 * a reorder, which re-stamps the existing row.
 */
export function monitorDrops(onDrop: (args: {
  itemId: string;
  containerType: ContainerType;
  containerId: string | null;
  beforeId: number | null;
  afterId: number | null;
  from: { containerType: ContainerType; containerId: string | null } | null;
}) => void, rowsOf: (ct: ContainerType, cid: string | null) => { placementId: number }[]) {
  return monitorForElements({
    canMonitor: ({ source }) => (source.data as any).kind === 'item',
    onDrop({ source, location }) {
      const target = location.current.dropTargets[0];
      if (!target) return;
      const src = source.data as unknown as DragItem;
      const t = target.data as any;

      let containerType: ContainerType, containerId: string | null;
      let beforeId: number | null = null, afterId: number | null = null;

      if (t.kind === 'row') {
        containerType = t.containerType;
        containerId = t.containerId;
        if (t.itemId === src.itemId) return;              // dropped on itself
        const rows = rowsOf(containerType, containerId).filter(r => r.placementId !== src.placementId);
        const idx = rows.findIndex(r => r.placementId === t.placementId);
        const edge = extractClosestEdge(t);
        const at = edge === 'bottom' ? idx + 1 : idx;
        beforeId = rows[at - 1]?.placementId ?? null;
        afterId = rows[at]?.placementId ?? null;
      } else if (t.kind === 'column') {
        containerType = t.containerType;
        containerId = t.containerId;
        const rows = rowsOf(containerType, containerId).filter(r => r.placementId !== src.placementId);
        beforeId = rows[rows.length - 1]?.placementId ?? null;   // append
        afterId = null;
      } else return;

      onDrop({ itemId: src.itemId, containerType, containerId, beforeId, afterId, from: src.from });
    },
  });
}
