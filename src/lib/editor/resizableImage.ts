import Image from '@tiptap/extension-image';

/**
 * Image with a width attribute and a drag handle.
 *
 * Images are stored as files in the app data dir and referenced by path — they
 * never leave the machine, and they do not round-trip to TickTick.
 */
export const ResizableImage = Image.extend({
  addAttributes() {
    return {
      ...this.parent?.(),
      width: {
        default: null,
        renderHTML: (attrs: any) => (attrs.width ? { style: `width:${attrs.width}px` } : {}),
        parseHTML: (el: HTMLElement) => {
          const w = el.style.width || el.getAttribute('width');
          return w ? parseInt(w, 10) : null;
        },
      },
    };
  },

  addNodeView() {
    return ({ node, editor, getPos }: any) => {
      const wrap = document.createElement('span');
      wrap.className = 'img-wrap';

      const img = document.createElement('img');
      img.src = node.attrs.src;
      if (node.attrs.alt) img.alt = node.attrs.alt;
      if (node.attrs.width) img.style.width = `${node.attrs.width}px`;

      const handle = document.createElement('span');
      handle.className = 'img-handle';
      handle.setAttribute('aria-hidden', 'true');

      handle.addEventListener('pointerdown', (e: PointerEvent) => {
        e.preventDefault();
        const startX = e.clientX;
        const startW = img.getBoundingClientRect().width;
        handle.setPointerCapture(e.pointerId);

        const move = (ev: PointerEvent) => {
          const w = Math.max(60, Math.round(startW + (ev.clientX - startX)));
          img.style.width = `${w}px`;
        };
        const up = () => {
          handle.removeEventListener('pointermove', move);
          handle.removeEventListener('pointerup', up);
          const width = Math.round(img.getBoundingClientRect().width);
          if (typeof getPos === 'function')
            editor.chain().focus().setNodeSelection(getPos()).updateAttributes('image', { width }).run();
        };
        handle.addEventListener('pointermove', move);
        handle.addEventListener('pointerup', up);
      });

      wrap.append(img, handle);
      return {
        dom: wrap,
        update: (updated: any) => {
          if (updated.type.name !== 'image') return false;
          img.src = updated.attrs.src;
          img.style.width = updated.attrs.width ? `${updated.attrs.width}px` : '';
          return true;
        },
      };
    };
  },
});
