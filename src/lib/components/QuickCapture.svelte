<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { focusOnMount } from '../actions.ts';
  import { parse, formatTime, type Chip } from '$shared/parse.ts';
  import { prettyDate } from '../dates.ts';

  let text = $state('');
  let aiChips = $state<Chip[]>([]);
  let dismissed = $state<Set<string>>(new Set());
  let busy = $state(false);

  // Stage 1: synchronous, on every keystroke. Never waits for anything.
  const local = $derived(parse(text, new Date()));

  const key = (c: Chip) => `${c.kind}:${String(c.value)}`;
  const chips = $derived(
    [...local.chips, ...aiChips].filter(c => !dismissed.has(key(c))),
  );

  // Stage 2: fires in parallel, fills only what stage 1 left blank, and is always
  // safe to ignore. Submit is never gated on it.
  let controller: AbortController | null = null;
  let timer: ReturnType<typeof setTimeout>;
  $effect(() => {
    const t = text;
    clearTimeout(timer);
    controller?.abort();
    aiChips = [];
    if (t.trim().length < 4) return;
    timer = setTimeout(async () => {
      controller = new AbortController();
      try {
        const r = await api.post('/capture/enrich', { text: t }, controller.signal);
        if (t === text) aiChips = r.chips ?? [];
      } catch { /* the model is optional; silence is a valid outcome */ }
    }, 220);
    return () => { clearTimeout(timer); controller?.abort(); };
  });

  async function commit() {
    const t = text.trim();
    if (!t || busy) return;
    busy = true;
    // Whatever stage 1 produced is committed immediately, plus any AI chips that
    // happen to have arrived and not been dismissed.
    controller?.abort();
    try {
      // The server owns where a capture lands, so ⌘K and /api/ingest cannot drift.
      // We send the raw text plus whichever chips survived, dismissals included.
      await api.post('/capture/commit', { text: t, chips: chips.map(c => ({ kind: c.kind, value: c.value })) });
      await store.load({ silent: true });
      store.showToast(`Added “${local.title || t}”`);
      close();
    } finally { busy = false; }
  }

  function close() {
    store.capturing = false;
    text = ''; aiChips = []; dismissed = new Set();
  }

  function chipLabel(c: Chip) {
    if (c.kind === 'date') return prettyDate(String(c.value));
    if (c.kind === 'time') return formatTime(String(c.value));
    return c.label;
  }
</script>

<div class="scrim" onclick={close} role="presentation"></div>

<div class="capture" role="dialog" aria-label="Quick capture" aria-modal="true">
  <input
    bind:value={text}
    use:focusOnMount
    placeholder="Call the bank tomorrow at 4pm #finance !urgent"
    aria-label="What needs doing?"
    onkeydown={(e) => {
      if (e.key === 'Enter') { e.preventDefault(); commit(); }   // never gated on the model
      if (e.key === 'Escape') close();
    }}
  />

  {#if chips.length}
    <ul class="chips">
      {#each chips as c (key(c) + c.source)}
        <li class="chip" class:ai={c.source === 'ai'} class:new={c.isNew}>
          <span class="k">{c.kind === 'tag' ? '#' : c.kind === 'sublist' ? '@' : ''}</span>
          <span>{chipLabel(c)}</span>
          {#if c.isNew}<span class="tag-new">new</span>{/if}
          <button aria-label={`Remove ${c.label}`}
            onclick={() => (dismissed = new Set([...dismissed, key(c)]))}>×</button>
        </li>
      {/each}
    </ul>
  {/if}

  <p class="hint">
    <span><kbd>↵</kbd> add</span>
    <span><kbd>esc</kbd> cancel</span>
    <span class="grow"></span>
    <span class="syntax">#tag @list !urgent !important</span>
  </p>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 50; background: color-mix(in srgb, var(--ink) 34%, transparent); }

  .capture {
    position: fixed; z-index: 51;
    top: 18vh; left: 50%; transform: translateX(-50%);
    width: min(620px, 92vw);
    background: var(--surface);
    border: var(--bw) solid var(--line);
    border-radius: 12px;
    box-shadow: 7px 7px 0 var(--shadow);
    animation: drop var(--t-mid) var(--spring);
    overflow: hidden;
  }
  @keyframes drop { from { opacity: 0; transform: translate(-50%, -10px) scale(.97) } }

  input {
    width: 100%; padding: 15px 16px;
    font-family: var(--display); font-size: 18px; font-weight: 500; letter-spacing: -.01em;
    background: none; border: 0; outline: none;
  }
  input::placeholder { color: var(--ink-faint); }

  .chips { display: flex; flex-wrap: wrap; gap: 5px; margin: 0; padding: 0 14px 12px; list-style: none; }
  .chip {
    display: inline-flex; align-items: center; gap: 3px;
    padding: 2px 5px 2px 8px;
    font-size: 12px; font-weight: 500;
    border: 1.5px solid var(--line);
    border-radius: 999px;
    background: var(--paper);
    animation: chipIn 160ms var(--spring);
  }
  @keyframes chipIn { from { opacity: 0; transform: scale(.85) } }
  /* Inferred chips are visually distinguished and one click to dismiss. */
  .chip.ai { border-style: dashed; color: var(--ink-soft); }
  .chip .k { color: var(--ink-faint); }
  .tag-new {
    font-size: 9.5px; padding: 0 3px; border-radius: 3px;
    background: var(--accent); color: var(--accent-ink); font-weight: 600;
  }
  .chip button { color: var(--ink-faint); font-size: 13px; line-height: 1; padding: 0 2px; }
  .chip button:hover { color: var(--ink); }

  .hint {
    display: flex; align-items: center; gap: 12px;
    margin: 0; padding: 7px 14px;
    border-top: var(--bw) solid var(--line);
    font-size: 11.5px; color: var(--ink-faint);
  }
  .grow { flex: 1 1 auto; }
  .syntax { font-size: 11px; }
  kbd {
    font: inherit; font-size: 10.5px; padding: 0 4px;
    border: 1.5px solid var(--line); border-radius: 4px; color: var(--ink);
  }
</style>
