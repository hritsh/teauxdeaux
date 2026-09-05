import { describe, expect, test } from 'bun:test';
import { toMarkdown, toPlainText } from '../server/lib/notes.ts';

const doc = (...content: any[]) => ({ type: 'doc', content });
const p = (...content: any[]) => ({ type: 'paragraph', content });
const t = (text: string, marks?: any[]) => ({ type: 'text', text, ...(marks ? { marks } : {}) });

describe('toMarkdown', () => {
  test('headings, paragraphs and marks', () => {
    const md = toMarkdown(doc(
      { type: 'heading', attrs: { level: 2 }, content: [t('Plan')] },
      p(t('Ship the '), t('spike', [{ type: 'bold' }]), t(' today.')),
      p(t('link', [{ type: 'link', attrs: { href: 'https://x.com' } }])),
    ));
    expect(md).toContain('## Plan');
    expect(md).toContain('Ship the **spike** today.');
    expect(md).toContain('[link](https://x.com)');
  });

  test('bullet and ordered lists', () => {
    const md = toMarkdown(doc({
      type: 'bulletList',
      content: [
        { type: 'listItem', content: [p(t('one'))] },
        { type: 'listItem', content: [p(t('two'))] },
      ],
    }));
    expect(md.split('\n').filter(Boolean)).toEqual(['- one', '- two']);

    const om = toMarkdown(doc({
      type: 'orderedList',
      content: [{ type: 'listItem', content: [p(t('first'))] },
                { type: 'listItem', content: [p(t('second'))] }],
    }));
    expect(om.split('\n').filter(Boolean)).toEqual(['1. first', '2. second']);
  });

  test('code blocks, quotes and rules', () => {
    expect(toMarkdown(doc({ type: 'codeBlock', attrs: { language: 'ts' }, content: [t('const a = 1')] })))
      .toBe('```ts\nconst a = 1\n```');
    expect(toMarkdown(doc({ type: 'blockquote', content: [p(t('quoted'))] }))).toBe('> quoted');
    expect(toMarkdown(doc({ type: 'horizontalRule' }))).toBe('---');
  });

  test('checkbox items round-trip as markdown task syntax', () => {
    const md = toMarkdown(doc({
      type: 'taskList',
      content: [
        { type: 'taskItem', attrs: { checked: true }, content: [p(t('done thing'))] },
        { type: 'taskItem', attrs: { checked: false }, content: [p(t('open thing'))] },
      ],
    }));
    expect(md).toContain('- [x] done thing');
    expect(md).toContain('- [ ] open thing');
  });

  // The brief is explicit: do not silently drop content.
  test('images become a visible placeholder plus an honest footer', () => {
    const md = toMarkdown(doc(
      p(t('Before')),
      { type: 'image', attrs: { src: '/images/a.png', alt: 'diagram' } },
      p(t('After')),
    ));
    expect(md).toContain('![diagram](local image — not synced)');
    expect(md).toContain('1 image is stored locally in teauxdeaux and not synced.');
    expect(md).toContain('Before');
    expect(md).toContain('After');
  });

  test('the footer counts and pluralises', () => {
    const md = toMarkdown(doc(
      { type: 'image', attrs: { src: 'a' } },
      { type: 'image', attrs: { src: 'b' } },
    ));
    expect(md).toContain('2 images are stored locally');
  });

  test('a note with no images gets no footer', () => {
    expect(toMarkdown(doc(p(t('just text'))))).toBe('just text');
  });

  test('link cards survive as ordinary markdown links', () => {
    expect(toMarkdown(doc({ type: 'linkCard', attrs: { href: 'https://a.dev', title: 'A Dev' } })))
      .toBe('[A Dev](https://a.dev)');
  });

  test('accepts a JSON string, and survives junk', () => {
    expect(toMarkdown(JSON.stringify(doc(p(t('hi')))))).toBe('hi');
    expect(toMarkdown('not json')).toBe('');
    expect(toMarkdown(null)).toBe('');
  });
});

describe('toPlainText', () => {
  test('flattens for preview and search', () => {
    expect(toPlainText(doc({ type: 'heading', attrs: { level: 1 }, content: [t('Title')] }, p(t('Body here')))))
      .toBe('Title Body here');
  });
});
