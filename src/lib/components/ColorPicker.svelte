<script lang="ts">
  import { dismissable } from '../actions.ts';
  import { TEXTURES, texClass } from '../textures.ts';

  let { x, y, value = null, texture = null, title = 'Colour', onpick, onpicktexture, onclose }:
    { x: number; y: number; value?: string | null; texture?: string | null; title?: string;
      onpick: (c: string | null) => void;
      onpicktexture?: (t: string | null) => void;
      onclose: () => void } = $props();

  // The same nine tokens everywhere. Each resolves per theme.
  const COLORS = ['red', 'orange', 'amber', 'lime', 'mint', 'sky', 'violet', 'pink'];
  const style = $derived(`left:${Math.min(x, innerWidth - 190)}px; top:${Math.min(y, innerHeight - 110)}px`);
</script>

<div class="picker brut" {style} use:dismissable={onclose} role="dialog" aria-label={title}>
  <span class="label">{title}</span>
  <div class="grid">
    <button class="sw none" class:on={!value} aria-label="No colour"
      onclick={() => { onpick(null); onclose(); }}>∅</button>
    {#each COLORS as c}
      <button class="sw" class:on={value === c} style:background={`var(--c-${c})`}
        aria-label={c} title={c} onclick={() => { onpick(c); onclose(); }}></button>
    {/each}
  </div>

  {#if onpicktexture}
    <!-- A second axis. Two lists that both want blue stay distinguishable, and the
         pattern still reads if you cannot tell the two blues apart. -->
    <span class="label sub">Texture</span>
    <div class="grid">
      <button class="sw none" class:on={!texture} aria-label="No texture"
        onclick={() => { onpicktexture?.(null); onclose(); }}>∅</button>
      {#each TEXTURES as t}
        <button class="sw {texClass(t)}" class:on={texture === t}
          style:background-color={value ? `var(--c-${value})` : 'var(--surface)'}
          aria-label={t} title={t} onclick={() => { onpicktexture?.(t); onclose(); }}></button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .picker {
    position: fixed; z-index: 66; padding: 9px; border-radius: 8px; width: 186px;
    animation: pop var(--t-fast) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) scale(.97) } }
  .label.sub { margin-top: 9px; }
  .label {
    display: block; font-family: var(--display); font-weight: 700; font-size: 10px;
    letter-spacing: .06em; text-transform: uppercase; color: var(--ink-faint); margin-bottom: 6px;
  }
  .grid { display: grid; grid-template-columns: repeat(5, 1fr); gap: 5px; }
  .sw {
    width: 26px; height: 26px; border-radius: 6px;
    border: var(--bw) solid var(--line);
    transition: transform var(--t-fast) var(--spring);
  }
  .sw:hover { transform: scale(1.16) rotate(-4deg); }
  .sw.on { box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--accent); }
  .none { background: var(--surface); font-size: 11px; color: var(--ink-faint); }
</style>
