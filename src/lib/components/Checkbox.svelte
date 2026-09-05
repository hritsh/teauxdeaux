<script lang="ts">
  import type { Status } from '../store.svelte.ts';

  let { status, color = null, onToggle, label }:
    { status: Status; color?: string | null; onToggle: () => void; label: string } = $props();

  const done = $derived(status === 'done');
  const wont = $derived(status === 'wont_do');
</script>

<!-- The checkbox means done, and only done. Won't-do is set from the context menu
     or the detail popup, and renders here as a slash rather than a tick. -->
<button
  class="box"
  class:done
  class:wont
  class:colored={!!color}
  style:--mark={color ? `var(--c-${color})` : 'var(--ink)'}
  role="checkbox"
  aria-checked={done}
  aria-label={label}
  disabled={wont}
  onclick={(e) => { e.stopPropagation(); onToggle(); }}
>
  {#if done}
    <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M2.4 6.2 4.9 8.7 9.7 3.5" /></svg>
  {:else if wont}
    <svg viewBox="0 0 12 12" aria-hidden="true"><path d="M3 9 9 3" /></svg>
  {/if}
</button>

<style>
  .box {
    flex: 0 0 auto;
    width: var(--box, 16px); height: var(--box, 16px);
    margin-top: 1px;
    border: var(--bw) solid var(--line);
    border-radius: 4px;
    background: var(--surface);
    display: grid; place-items: center;
    transition: background var(--t-fast) var(--ease),
                transform var(--t-fast) var(--spring),
                box-shadow var(--t-fast) var(--ease);
  }
  .box:hover:not(:disabled) {
    background: var(--mark);
    transform: scale(1.12);
    box-shadow: 2px 2px 0 var(--shadow);
  }
  .box:active:not(:disabled) { transform: scale(.94); box-shadow: none; }

  .box.done { background: var(--mark); }
  .box.done svg { animation: draw 260ms var(--spring); }
  @keyframes draw {
    from { stroke-dasharray: 14; stroke-dashoffset: 14; }
    to   { stroke-dasharray: 14; stroke-dashoffset: 0; }
  }

  .box.wont { background: transparent; border-style: dashed; border-color: var(--wont); cursor: default; }

  svg { width: 12px; height: 12px; fill: none; stroke-width: 2.4; stroke-linecap: round; stroke-linejoin: round; }
  /* The tick must contrast with whatever fills the box. The default fill is --ink,
     so the tick is --paper; a card colour is light in the light theme and dark in
     the dark one, so there the tick is --ink. Either way it inverts correctly. */
  .done svg { stroke: var(--paper); }
  .done.colored svg { stroke: var(--ink); }
  .wont svg { stroke: var(--wont); }
</style>
