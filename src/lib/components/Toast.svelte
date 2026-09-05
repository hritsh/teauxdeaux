<script lang="ts">
  import { store } from '../store.svelte.ts';
</script>

{#if store.toast}
  <div class="toast" role="status">
    <span>{store.toast.text}</span>
    {#if store.toast.undo}
      <button onclick={() => { store.toast?.undo?.(); store.toast = null; }}>Undo</button>
    {/if}
    <button class="x" onclick={() => (store.toast = null)} aria-label="Dismiss">×</button>
  </div>
{/if}

<style>
  .toast {
    position: fixed; left: 50%; bottom: 20px; transform: translateX(-50%);
    z-index: 80;
    display: flex; align-items: center; gap: 12px;
    padding: 7px 10px 7px 14px;
    background: var(--ink); color: var(--paper);
    border: var(--bw) solid var(--line);
    border-radius: 8px; font-size: 12.5px; font-weight: 500;
    box-shadow: 4px 4px 0 var(--accent);
    animation: rise var(--t-mid) var(--spring);
  }
  @keyframes rise { from { opacity: 0; transform: translate(-50%, 14px) } }
  button { color: inherit; font-weight: 500; text-decoration: underline; text-underline-offset: 2px; }
  .x { text-decoration: none; opacity: .6; font-size: 15px; line-height: 1; }
</style>
