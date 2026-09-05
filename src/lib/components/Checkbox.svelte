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
  style:--mark={color ?? 'var(--ink)'}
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
    width: 13px; height: 13px;
    margin-top: 3px;
    border: 1.25px solid color-mix(in srgb, var(--mark) 45%, var(--rule));
    border-radius: 3px;
    background: var(--surface);
    display: grid; place-items: center;
    transition: background var(--t-fast) var(--ease), border-color var(--t-fast) var(--ease);
  }
  .box:hover:not(:disabled) { border-color: var(--mark); }

  .box.done {
    background: var(--mark);
    border-color: var(--mark);
  }
  .box.wont {
    background: transparent;
    border-style: dashed;
    border-color: var(--wont);
    cursor: default;
  }

  svg { width: 11px; height: 11px; fill: none; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .done svg { stroke: var(--surface); }
  .wont svg { stroke: var(--wont); }
</style>
