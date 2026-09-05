import { Node, mergeAttributes } from '@tiptap/core';
import { Plugin } from '@tiptap/pm/state';

/**
 * A URL pasted on its own line becomes an unfurled card; a URL pasted inline stays
 * an ordinary autolink. Metadata is fetched by our server (the browser cannot read
 * cross-origin pages), and the card degrades to just the domain if that fails.
 */
export const LinkCard = Node.create({
  name: 'linkCard',
  group: 'block',
  atom: true,
  draggable: true,

  addAttributes: () => ({
    href: { default: '' },
    title: { default: '' },
    description: { default: '' },
    site: { default: '' },
  }),

  parseHTML: () => [{ tag: 'a[data-link-card]' }],

  renderHTML({ HTMLAttributes }: any) {
    return ['a', mergeAttributes(HTMLAttributes, {
      'data-link-card': '', class: 'link-card', target: '_blank', rel: 'noreferrer',
    }),
      ['span', { class: 'lc-title' }, HTMLAttributes.title || HTMLAttributes.href],
      ['span', { class: 'lc-desc' }, HTMLAttributes.description || ''],
      ['span', { class: 'lc-site' }, HTMLAttributes.site || safeHost(HTMLAttributes.href)],
    ];
  },

  addProseMirrorPlugins() {
    const editor = this.editor;
    return [
      new Plugin({
        props: {
          handlePaste(view: any, event: ClipboardEvent) {
            const text = event.clipboardData?.getData('text/plain')?.trim() ?? '';
            if (!/^https?:\/\/\S+$/i.test(text)) return false;

            const { $from } = view.state.selection;
            if ($from.parent.content.size > 0) return false;   // inline paste stays a plain link

            editor.chain().focus()
              .insertContent({ type: 'linkCard', attrs: { href: text, site: safeHost(text) } })
              .run();

            fetch(`/api/unfurl?url=${encodeURIComponent(text)}`)
              .then(r => (r.ok ? r.json() : null))
              .then(meta => {
                if (!meta) return;
                const pos = findCard(editor, text);
                if (pos == null) return;
                editor.chain().setNodeSelection(pos)
                  .updateAttributes('linkCard', {
                    href: text, title: meta.title ?? '', description: meta.description ?? '',
                    site: meta.site ?? safeHost(text),
                  }).run();
              })
              .catch(() => {});
            return true;
          },
        },
      }),
    ];
  },
});

function findCard(editor: any, href: string): number | null {
  let found: number | null = null;
  editor.state.doc.descendants((node: any, pos: number) => {
    if (node.type.name === 'linkCard' && node.attrs.href === href) { found = pos; return false; }
  });
  return found;
}

function safeHost(url: string): string {
  try { return new URL(url).hostname.replace(/^www\./, ''); } catch { return url; }
}
