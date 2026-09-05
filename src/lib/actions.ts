/** Focus (and select) an input as soon as it appears. */
export function focusOnMount(node: HTMLInputElement | HTMLTextAreaElement) {
  node.focus();
  if ('select' in node) node.select();
}

/** Close on Escape / outside pointerdown, without leaking listeners. */
export function dismissable(node: HTMLElement, onclose: () => void) {
  const key = (e: KeyboardEvent) => e.key === 'Escape' && onclose();
  const down = (e: PointerEvent) => { if (!node.contains(e.target as Node)) onclose(); };
  window.addEventListener('keydown', key);
  window.addEventListener('pointerdown', down, true);
  return {
    destroy() {
      window.removeEventListener('keydown', key);
      window.removeEventListener('pointerdown', down, true);
    },
  };
}
