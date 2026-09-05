<script lang="ts">
  import { store } from '../store.svelte.ts';
  import { api } from '../api.ts';
  import { dismissable } from '../actions.ts';

  const s = $derived(store.settings);
  const close = () => (store.showSettings = false);

  let sync = $state<any>(null);
  $effect(() => { api.get('/sync/status').then(r => (sync = r)).catch(() => {}); });

  const toggle = (k: string) => store.setSetting(k, s[k] === 'true' ? 'false' : 'true');

  const ATTRS: [string, string][] = [
    ['show.dates', 'Times'],
    ['show.dayparts', 'Dayparts'],
    ['show.priority', 'Urgent / important marks'],
    ['show.emoji', 'Emoji tags'],
    ['show.colors', 'Item colours'],
    ['show.subtask_progress', 'Subtask progress'],
  ];
</script>

<div class="scrim" onclick={close} role="presentation"></div>

<div class="panel" role="dialog" aria-label="Settings" aria-modal="true" use:dismissable={close}>
  <header><h2>Settings</h2><button class="x" onclick={close} aria-label="Close">×</button></header>

  <div class="scroll">
    <section>
      <h3>Repeated appearances</h3>
      <p class="explain">
        Dragging an item somewhere new adds an appearance; it never removes the old one.
        These settings only change what is drawn — nothing is deleted, so switching back
        restores every hidden appearance exactly.
      </p>
      {#each [['redundancy.day', 'Timeline'], ['redundancy.important', 'Important list']] as [key, label]}
        <div class="opt">
          <span>{label}</span>
          <div class="seg-group">
            <button class="seg" class:on={s[key] !== 'latest'}
              onclick={() => store.setSetting(key, 'all')}>show everywhere</button>
            <button class="seg" class:on={s[key] === 'latest'}
              onclick={() => store.setSetting(key, 'latest')}>show latest only</button>
          </div>
        </div>
      {/each}
    </section>

    <section>
      <h3>Behaviour</h3>
      <label class="opt"><span>Completed items sink to the bottom</span>
        <input type="checkbox" checked={s['completed.sink'] === 'true'} onchange={() => toggle('completed.sink')} /></label>
      <label class="opt"><span>Show won't-do items <kbd>w</kbd></span>
        <input type="checkbox" checked={s['wontdo.show'] === 'true'} onchange={() => toggle('wontdo.show')} /></label>
      <div class="opt">
        <span>Completing a parent</span>
        <select value={s['parent.completes_children']}
          onchange={(e) => store.setSetting('parent.completes_children', (e.target as HTMLSelectElement).value)}>
          <option value="ask">asks about subtasks</option>
          <option value="always">completes subtasks</option>
          <option value="never">leaves subtasks</option>
        </select>
      </div>
      <div class="opt">
        <span>Days shown</span>
        <input type="number" min="3" max="21" value={store.days}
          onchange={(e) => { store.days = +(e.target as HTMLInputElement).value; store.load({ silent: true }); }} />
      </div>
    </section>

    <section>
      <h3>Show on items</h3>
      <p class="explain">Every attribute is independently toggleable.</p>
      {#each ATTRS as [key, label]}
        <label class="opt"><span>{label}</span>
          <input type="checkbox" checked={s[key] === 'true'} onchange={() => toggle(key)} /></label>
      {/each}
    </section>

    <section>
      <h3>TickTick</h3>
      {#if sync?.configured}
        <p class="explain">Connected. {sync.queued} change{sync.queued === 1 ? '' : 's'} queued.</p>
        {#if sync.lastError}<p class="explain err">Last error: {sync.lastError}</p>{/if}
        <button class="btn" onclick={async () => (sync = { ...sync, probe: await api.post('/sync/probe') })}>
          Test connection
        </button>
        {#if sync.probe}<p class="explain" class:err={!sync.probe.ok}>{sync.probe.detail}</p>{/if}
      {:else}
        <p class="explain">
          Not configured. Run <code>node spikes/ticktick-spike.mjs</code> to verify the API,
          then fill in <code>~/.config/teauxdeaux/config.toml</code> and restart the server.
        </p>
      {/if}
    </section>

    <section>
      <h3>Appearance</h3>
      <div class="opt">
        <span>Theme</span>
        <select onchange={(e) => {
          const v = (e.target as HTMLSelectElement).value;
          if (v === 'system') document.documentElement.removeAttribute('data-theme');
          else document.documentElement.dataset.theme = v;
          localStorage.setItem('theme', v);
        }}>
          <option value="system">match system</option>
          <option value="light">light</option>
          <option value="dark">dark</option>
        </select>
      </div>
    </section>

    <section>
      <h3>Keyboard</h3>
      <ul class="keys">
        <li><kbd>⌘K</kbd> quick capture</li>
        <li><kbd>t</kbd> today</li>
        <li><kbd>[</kbd> <kbd>]</kbd> shift the range</li>
        <li><kbd>w</kbd> toggle won't-do</li>
        <li><kbd>,</kbd> settings</li>
        <li><kbd>↵</kbd> open an item · <kbd>⇧↵</kbd> add a subtask</li>
        <li><kbd>⌘⌫</kbd> delete the focused item</li>
        <li>double-click empty space to add</li>
      </ul>
    </section>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 44; background: color-mix(in srgb, var(--ink) 10%, transparent); }
  .panel {
    position: fixed; z-index: 45; top: 0; right: 0; bottom: 0;
    width: min(380px, 92vw);
    display: flex; flex-direction: column;
    background: var(--surface); border-left: 1px solid var(--rule);
    box-shadow: -18px 0 48px -24px color-mix(in srgb, var(--ink) 34%, transparent);
    animation: slide var(--t-mid) var(--ease);
  }
  @keyframes slide { from { transform: translateX(12px); opacity: 0 } }

  header { display: flex; align-items: center; padding: 12px 14px; border-bottom: 1px solid var(--rule); }
  h2 { margin: 0; font-size: 13px; font-weight: 600; }
  .x { margin-left: auto; font-size: 18px; line-height: 1; color: var(--ink-faint); }

  .scroll { overflow-y: auto; padding: 0 14px 20px; }
  section { padding: 12px 0; border-bottom: 1px solid var(--rule-soft); }
  h3 { margin: 0 0 6px; font-size: 12px; font-weight: 600; }
  .explain { margin: 0 0 8px; font-size: 11.5px; line-height: 1.45; color: var(--ink-soft); }
  .explain.err { color: var(--danger); }
  code { font-size: 11px; background: var(--paper); padding: 0 3px; border-radius: 3px; }

  .opt {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 4px 0; font-size: 12.5px;
  }
  .seg-group { display: flex; gap: 3px; }
  .seg {
    padding: 2px 7px; border: 1px solid var(--rule); border-radius: 5px;
    font-size: 11.5px; color: var(--ink-soft); white-space: nowrap;
  }
  .seg.on { border-color: var(--accent); color: var(--accent); background: var(--accent-wash); }
  select, input[type='number'] {
    padding: 2px 6px; border: 1px solid var(--rule); border-radius: 5px;
    background: var(--surface); font-size: 12px; outline: none;
  }
  input[type='number'] { width: 60px; }
  input[type='checkbox'] { accent-color: var(--accent); }
  .btn { padding: 3px 9px; border: 1px solid var(--rule); border-radius: 5px; font-size: 12px; }
  .btn:hover { border-color: var(--accent); }

  .keys { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .keys li { font-size: 12px; color: var(--ink-soft); }
  kbd {
    font: inherit; font-size: 11px; padding: 0 4px;
    border: 1px solid var(--rule); border-radius: 3px; background: var(--paper); color: var(--ink);
  }
</style>
