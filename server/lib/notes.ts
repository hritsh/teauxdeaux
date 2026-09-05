/**
 * ProseMirror doc → Markdown, for pushing note bodies to TickTick.
 *
 * Images do not round-trip. They live as files in the app data dir and are
 * referenced by local path, which means nothing about them is useful to TickTick.
 * Rather than silently dropping them, we emit a visible placeholder and append a
 * one-line footer, so the note on your phone tells the truth about what it is
 * missing. Never drop content quietly.
 */

export interface PMNode {
  type: string;
  content?: PMNode[];
  text?: string;
  marks?: { type: string; attrs?: any }[];
  attrs?: any;
}

export function toMarkdown(doc: PMNode | string | null): string {
  if (!doc) return '';
  const node = typeof doc === 'string' ? safeParse(doc) : doc;
  if (!node) return '';

  let images = 0;
  const out = render(node, { depth: 0, onImage: () => images++ }).trim();
  if (!images) return out;

  const plural = images === 1 ? 'image is' : 'images are';
  return `${out}\n\n---\n_${images} ${plural} stored locally in teauxdeaux and not synced._`;
}

interface Ctx { depth: number; onImage: () => void; ordered?: boolean; index?: number }

function render(node: PMNode, ctx: Ctx): string {
  const kids = (c: Ctx = ctx) => (node.content ?? []).map(n => render(n, c)).join('');

  switch (node.type) {
    case 'doc':
      return (node.content ?? []).map(n => render(n, ctx)).join('\n');

    case 'paragraph':
      return kids() + '\n';

    case 'heading':
      return `${'#'.repeat(node.attrs?.level ?? 1)} ${kids()}\n`;

    case 'bulletList':
    case 'orderedList': {
      const ordered = node.type === 'orderedList';
      return (node.content ?? [])
        .map((li, i) => render(li, { ...ctx, ordered, index: (node.attrs?.start ?? 1) + i }))
        .join('');
    }

    case 'listItem': {
      const bullet = ctx.ordered ? `${ctx.index}. ` : '- ';
      const pad = '  '.repeat(ctx.depth);
      const inner = (node.content ?? [])
        .map(n => render(n, { ...ctx, depth: ctx.depth + 1 }))
        .join('')
        .trimEnd();
      // continuation lines line up under the bullet
      const [first, ...rest] = inner.split('\n');
      return [`${pad}${bullet}${first}`, ...rest.map(l => `${pad}  ${l}`)].join('\n') + '\n';
    }

    case 'taskList':
      return kids();
    case 'taskItem': {
      const box = node.attrs?.checked ? '[x]' : '[ ]';
      return `${'  '.repeat(ctx.depth)}- ${box} ${kids({ ...ctx, depth: ctx.depth + 1 }).trim()}\n`;
    }

    case 'blockquote':
      return kids().trimEnd().split('\n').map(l => `> ${l}`).join('\n') + '\n';

    case 'codeBlock':
      return '```' + (node.attrs?.language ?? '') + '\n' + (kids() || '') + '\n```\n';

    case 'horizontalRule':
      return '---\n';

    case 'hardBreak':
      return '  \n';

    case 'image':
      ctx.onImage();
      return `![${node.attrs?.alt ?? 'image'}](local image — not synced)\n`;

    case 'linkCard':
      return `[${node.attrs?.title || node.attrs?.href}](${node.attrs?.href})\n`;

    case 'text':
      return applyMarks(node.text ?? '', node.marks);

    default:
      return kids();
  }
}

function applyMarks(text: string, marks?: { type: string; attrs?: any }[]): string {
  if (!marks?.length) return text;
  let out = text;
  for (const m of marks) {
    switch (m.type) {
      case 'bold': case 'strong': out = `**${out}**`; break;
      case 'italic': case 'em': out = `*${out}*`; break;
      case 'code': out = `\`${out}\``; break;
      case 'strike': out = `~~${out}~~`; break;
      case 'link': out = `[${out}](${m.attrs?.href ?? ''})`; break;
    }
  }
  return out;
}

function safeParse(s: string): PMNode | null {
  try { return JSON.parse(s); } catch { return null; }
}

/** Plain text, for search and for the one-line preview under a title. */
export function toPlainText(doc: PMNode | string | null): string {
  if (!doc) return '';
  const node = typeof doc === 'string' ? safeParse(doc) : doc;
  if (!node) return '';
  const walk = (n: PMNode): string =>
    n.type === 'text' ? (n.text ?? '') : (n.content ?? []).map(walk).join(' ');
  return walk(node).replace(/\s+/g, ' ').trim();
}
