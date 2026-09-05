<script lang="ts">
  import { dismissable, focusOnMount } from '../actions.ts';

  let { x, y, onpick, onclose }:
    { x: number; y: number; onpick: (e: string | null) => void; onclose: () => void } = $props();

  // A curated set, grouped the way you'd actually reach for them when naming a list.
  // Deliberately not the full Unicode table — that is a search problem, not a picker.
  const GROUPS: [string, string[]][] = [
    ['Work',    ['💼', '🧾', '📊', '🖥️', '📮', '🗂️', '📌', '🚢', '🛠️', '📈']],
    ['Study',   ['📕', '📚', '✏️', '🧪', '🎓', '🧠', '🔬', '📐']],
    ['Life',    ['🏠', '🧺', '🛒', '🍳', '💊', '🐕', '🪴', '🧹', '💰', '✈️']],
    ['Body',    ['🏃', '🏋️', '🧘', '🚴', '⚽', '😴', '🥗']],
    ['Make',    ['🎧', '🎸', '🎨', '📷', '🎬', '✍️', '🎹', '🧵']],
    ['Signal',  ['🔥', '⭐', '⚡', '❤️', '🌊', '🌙', '☀️', '🎯', '💡', '🧊']],
  ];

  let q = $state('');
  const flat = $derived(GROUPS.flatMap(([g, es]) => es.map(e => ({ e, g }))));
  const filtered = $derived(q.trim() ? flat.filter(x => x.g.toLowerCase().includes(q.trim().toLowerCase())) : null);

  const style = $derived(`left:${Math.min(x, innerWidth - 268)}px; top:${Math.min(y, innerHeight - 300)}px`);
</script>

<div class="picker brut" {style} use:dismissable={onclose} role="dialog" aria-label="Choose an emoji">
  <div class="head">
    <input class="q" placeholder="Filter…" bind:value={q} use:focusOnMount
      onkeydown={(e) => { e.stopPropagation(); if (e.key === 'Escape') onclose(); }} />
    <button class="clear" onclick={() => { onpick(null); onclose(); }} title="No emoji">✕</button>
  </div>

  <div class="scroll">
    {#if filtered}
      <div class="grid">
        {#each filtered as { e }}
          <button class="e" onclick={() => { onpick(e); onclose(); }}>{e}</button>
        {/each}
      </div>
    {:else}
      {#each GROUPS as [name, list]}
        <div class="group">
          <span class="label">{name}</span>
          <div class="grid">
            {#each list as e}
              <button class="e" onclick={() => { onpick(e); onclose(); }}>{e}</button>
            {/each}
          </div>
        </div>
      {/each}
    {/if}
  </div>
</div>

<style>
  .picker {
    position: fixed; z-index: 66;
    width: 264px; max-height: 292px; display: flex; flex-direction: column;
    border-radius: 8px; padding: 7px;
    animation: pop var(--t-fast) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) scale(.97) } }

  .head { display: flex; gap: 5px; margin-bottom: 6px; }
  .q {
    flex: 1 1 auto; padding: 4px 7px;
    border: var(--bw) solid var(--line); border-radius: 5px;
    background: var(--paper); font-size: 12.5px; outline: none;
  }
  .q:focus { border-color: var(--accent); }
  .clear {
    width: 26px; border: var(--bw) solid var(--line); border-radius: 5px;
    font-size: 11px; color: var(--ink-soft); background: var(--surface);
  }
  .clear:hover { background: var(--danger); color: #fff; }

  .scroll { overflow-y: auto; }
  .group + .group { margin-top: 7px; }
  .label {
    display: block; font-family: var(--display); font-weight: 700;
    font-size: 10px; letter-spacing: .04em; color: var(--ink-faint); margin-bottom: 3px;
  }
  .grid { display: grid; grid-template-columns: repeat(8, 1fr); gap: 2px; }
  .e {
    aspect-ratio: 1; display: grid; place-items: center;
    font-size: 16px; border-radius: 5px;
    transition: transform var(--t-fast) var(--spring), background var(--t-fast) var(--ease);
  }
  .e:hover { background: var(--accent); transform: scale(1.18); }
</style>
