<script lang="ts">
  interface Entry { label: string; action: () => void; danger?: boolean; hint?: string }
  let { x, y, entries, onclose }:
    { x: number; y: number; entries: (Entry | 'sep')[]; onclose: () => void } = $props();

  let el = $state<HTMLDivElement>();

  // Keep the menu on screen without measuring twice.
  const style = $derived(`left:${Math.min(x, innerWidth - 210)}px; top:${Math.min(y, innerHeight - 40 - entries.length * 26)}px`);

  $effect(() => { el?.querySelector<HTMLButtonElement>('button')?.focus(); });
</script>

<svelte:window
  onkeydown={(e) => e.key === 'Escape' && onclose()}
  onpointerdown={(e) => { if (el && !el.contains(e.target as Node)) onclose(); }}
/>

<div bind:this={el} class="menu" {style} role="menu" tabindex="-1">
  {#each entries as entry}
    {#if entry === 'sep'}
      <hr />
    {:else}
      <button role="menuitem" class:danger={entry.danger}
        onclick={() => { entry.action(); onclose(); }}>
        <span>{entry.label}</span>
        {#if entry.hint}<kbd>{entry.hint}</kbd>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed; z-index: 60;
    min-width: 190px; padding: 5px;
    background: var(--surface);
    border: var(--bw) solid var(--line);
    border-radius: 8px;
    box-shadow: 4px 4px 0 var(--shadow);
    animation: pop var(--t-fast) var(--spring);
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-4px) scale(.97) } }

  button {
    display: flex; align-items: center; justify-content: space-between; gap: 12px;
    width: 100%; padding: 5px 8px; border-radius: 5px;
    font-size: 12.5px; text-align: left; font-weight: 500;
  }
  button:hover, button:focus-visible { background: var(--accent); color: var(--accent-ink); outline: none; }
  button.danger { color: var(--danger); }
  button.danger:hover { background: var(--danger); color: #fff; }
  kbd { font: inherit; font-size: 11px; opacity: .65; }
  hr { border: 0; border-top: var(--bw) solid var(--line); margin: 5px 4px; }
</style>
