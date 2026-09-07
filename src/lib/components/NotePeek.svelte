<script lang="ts">
  /**
   * The note itself, on hover. A card can only ever advertise that notes exist; being
   * able to read them without opening the card is what stops notes from becoming the
   * thing you write once and never see again.
   *
   * The preview arrives as Markdown rather than flattened text, because a note is
   * mostly bullets and links and a preview that loses both previews nothing. This
   * renders just enough of it — headings, bullets, checkboxes, links, code — without
   * pulling the editor in.
   */
  let { anchor, text, title }: { anchor: DOMRect; text: string; title: string } = $props();

  interface Line { kind: 'h' | 'bullet' | 'task' | 'quote' | 'code' | 'rule' | 'p'; text: string; done?: boolean; depth: number }

  const lines = $derived.by<Line[]>(() => {
    const out: Line[] = [];
    for (const raw of text.split('\n').slice(0, 14)) {
      const indent = (raw.match(/^\s*/)?.[0].length ?? 0) / 2 | 0;
      const l = raw.trim();
      if (!l) continue;
      if (/^---+$/.test(l)) { out.push({ kind: 'rule', text: '', depth: 0 }); continue; }
      let m: RegExpMatchArray | null;
      if ((m = l.match(/^#{1,6}\s+(.*)$/)))       out.push({ kind: 'h', text: m[1], depth: indent });
      else if ((m = l.match(/^[-*]\s+\[([ x])\]\s+(.*)$/i)))
        out.push({ kind: 'task', text: m[2], done: m[1].toLowerCase() === 'x', depth: indent });
      else if ((m = l.match(/^(?:[-*]|\d+\.)\s+(.*)$/))) out.push({ kind: 'bullet', text: m[1], depth: indent });
      else if ((m = l.match(/^>\s?(.*)$/)))       out.push({ kind: 'quote', text: m[1], depth: indent });
      else if (/^```/.test(l))                    continue;
      else                                        out.push({ kind: 'p', text: l, depth: indent });
    }
    return out;
  });

  /** Split a line into plain runs, links and inline code so each can be styled. */
  type Run = { t: 'text' | 'link' | 'code' | 'strong'; s: string; href?: string };
  function runs(line: string): Run[] {
    const out: Run[] = [];
    const re = /\[([^\]]+)\]\(([^)]+)\)|`([^`]+)`|\*\*([^*]+)\*\*|(https?:\/\/\S+)/g;
    let last = 0, m: RegExpExecArray | null;
    while ((m = re.exec(line))) {
      if (m.index > last) out.push({ t: 'text', s: line.slice(last, m.index) });
      if (m[1]) out.push({ t: 'link', s: m[1], href: m[2] });
      else if (m[3]) out.push({ t: 'code', s: m[3] });
      else if (m[4]) out.push({ t: 'strong', s: m[4] });
      else if (m[5]) out.push({ t: 'link', s: m[5].replace(/^https?:\/\//, ''), href: m[5] });
      last = m.index + m[0].length;
    }
    if (last < line.length) out.push({ t: 'text', s: line.slice(last) });
    return out;
  }

  const W = 320;
  const left = $derived(anchor.right + 10 + W < innerWidth ? anchor.right + 10 : anchor.left - W - 10);
  const top = $derived(Math.min(Math.max(8, anchor.top), innerHeight - 210));
</script>

<div class="peek brut" style={`left:${left}px; top:${top}px; width:${W}px`} role="tooltip">
  <span class="head">{title}</span>
  <div class="body">
    {#each lines as l}
      {#if l.kind === 'rule'}
        <hr />
      {:else}
        <p class={l.kind} style:--d={`${l.depth * 10}px`}>
          {#if l.kind === 'bullet'}<span class="mark">•</span>{/if}
          {#if l.kind === 'task'}<span class="mark box" class:on={l.done}>{l.done ? '✓' : ''}</span>{/if}
          <span class:struck={l.kind === 'task' && l.done}>
            {#each runs(l.text) as r}
              {#if r.t === 'link'}<span class="link">{r.s}</span>
              {:else if r.t === 'code'}<code>{r.s}</code>
              {:else if r.t === 'strong'}<strong>{r.s}</strong>
              {:else}{r.s}{/if}
            {/each}
          </span>
        </p>
      {/if}
    {/each}
  </div>
</div>

<style>
  .peek {
    position: fixed; z-index: 68;
    padding: 10px 12px; border-radius: 8px;
    pointer-events: none;                 /* never steals the hover that opened it */
    animation: fade 120ms var(--ease);
    max-height: 260px; overflow: hidden;
  }
  @keyframes fade { from { opacity: 0; transform: translateX(-4px) } }

  .head {
    display: block; font-family: var(--display); font-weight: 700; font-size: 10.5px;
    letter-spacing: .04em; text-transform: uppercase; color: var(--ink-faint);
    margin-bottom: 6px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
  }
  .body { font-size: 12.5px; line-height: 1.45; color: var(--ink); }

  p { margin: 0 0 2px; padding-left: var(--d, 0); display: flex; gap: 5px; }
  p.h { font-weight: 700; margin-top: 5px; }
  p.quote { color: var(--ink-soft); border-left: 2px solid var(--line); padding-left: 7px; }
  .mark { flex: 0 0 auto; color: var(--ink-faint); }
  .mark.box {
    width: 11px; height: 11px; margin-top: 3px; border-radius: 3px;
    border: 1.5px solid var(--line); display: grid; place-items: center;
    font-size: 8px; line-height: 1;
  }
  .mark.box.on { background: var(--accent); color: var(--accent-ink); border-color: var(--accent); }
  .struck { text-decoration: line-through; color: var(--ink-faint); }
  .link { color: var(--accent); text-decoration: underline; text-underline-offset: 2px; }
  code { font-size: .92em; background: color-mix(in srgb, var(--ink) 8%, transparent); padding: 0 3px; border-radius: 3px; }
  hr { border: 0; border-top: 1px solid var(--line); margin: 5px 0; }
</style>
