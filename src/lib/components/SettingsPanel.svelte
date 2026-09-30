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
    ['show.priority', 'Urgent / important badges'],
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
      <h3>Look</h3>
      <div class="opt">
        <span>Skin <kbd>n</kbd></span>
        <select value={s['view.skin']}
          onchange={(e) => store.setSetting('view.skin', (e.target as HTMLSelectElement).value)}>
          <option value="board">board — bold, bordered, colourful</option>
          <option value="notebook">notebook — ruled paper, no distractions</option>
        </select>
      </div>
      <p class="explain">
        The skin is how loud the app is; the theme is light or dark. They are separate,
        so notebook works in the dark too.
      </p>
    </section>

    <section>
      <h3>Behaviour</h3>
      <label class="opt"><span>Completed items sink to the bottom</span>
        <input type="checkbox" checked={s['completed.sink'] === 'true'} onchange={() => toggle('completed.sink')} /></label>
      <label class="opt"><span>Show won't-do items <kbd>w</kbd> <span class="dim">(they sink and grey out)</span></span>
        <input type="checkbox" checked={s['wontdo.show'] === 'true'} onchange={() => toggle('wontdo.show')} /></label>
      <label class="opt"><span>Unfinished work rolls onto today
        <span class="dim">— marked late, with a red rail</span></span>
        <input type="checkbox" checked={s['rollover.enabled'] !== 'false'} onchange={() => toggle('rollover.enabled')} /></label>
      <div class="opt">
        <span>Order inside a day</span>
        <select value={s['order.timeline']}
          onchange={(e) => store.setSetting('order.timeline', (e.target as HTMLSelectElement).value)}>
          <option value="hand">by hand — the clock only seats new cards</option>
          <option value="clock">by the clock — timed cards stay put</option>
        </select>
      </div>
      <p class="explain">
        By hand, a new card still lands at its time, but you can drag it anywhere
        afterwards and it stays there. By the clock, the timetable wins and a drag on a
        timed card has nothing to move.
      </p>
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
        <span>When a compact row is too long</span>
        <select value={s['compact.overflow']}
          onchange={(e) => store.setSetting('compact.overflow', (e.target as HTMLSelectElement).value)}>
          <option value="truncate">clip, expand on hover</option>
          <option value="wrap">wrap onto another line</option>
        </select>
      </div>
      {#each [['inbox', 'Inbox'], ['important', 'Important']] as [id, label]}
        <div class="opt">
          <span>{label} pane</span>
          <select value={s[`pane.${id}.place`]}
            onchange={(e) => store.setSetting(`pane.${id}.place`, (e.target as HTMLSelectElement).value)}>
            <option value="top">top half, beside the days</option>
            <option value="bottom">bottom half, beside the lists</option>
            <option value="floating">a tab in the floating panel</option>
          </select>
        </div>
      {/each}
      <p class="explain">
        Or drag a pane by its heading — onto the other half, or onto the floating
        panel's tab strip. Right-click a heading to colour it.
      </p>
      <label class="opt"><span>Compact rows <kbd>c</kbd>
        <span class="dim">— denser cards, more on screen</span></span>
        <input type="checkbox" checked={s['view.compact'] === 'true'} onchange={() => toggle('view.compact')} /></label>
      <label class="opt"><span>Important items are red cards
        <span class="dim">— on top of the ★ badge</span></span>
        <input type="checkbox" checked={s['important.red'] === 'true'} onchange={() => toggle('important.red')} /></label>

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
      <h3>Keyboard</h3>
      <ul class="keys">
        <li><kbd>⌘K</kbd> quick capture</li>
        <li><kbd>t</kbd> scroll to today</li>
        <li><kbd>[</kbd> <kbd>]</kbd> scroll the timeline</li>
        <li><kbd>d</kbd> cycle theme · <kbd>c</kbd> compact rows · <kbd>n</kbd> notebook skin</li>
        <li><kbd>w</kbd> toggle won't-do</li>
        <li><kbd>,</kbd> settings</li>
        <li><kbd>↵</kbd> open an item · <kbd>⇧↵</kbd> add a subtask</li>
        <li><kbd>⌘⌫</kbd> delete the focused item</li>
        <li>double-click empty space to add</li>
        <li>click a title to rename it · click the card to open it</li>
        <li>drag the divider to resize the halves</li>
      </ul>
    </section>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; z-index: 44; background: color-mix(in srgb, var(--ink) 28%, transparent); }
  .panel {
    position: fixed; z-index: 45; top: 0; right: 0; bottom: 0;
    width: min(380px, 92vw);
    display: flex; flex-direction: column;
    background: var(--surface); border-left: var(--bw) solid var(--line);
    box-shadow: -7px 0 0 var(--shadow);
    animation: slide var(--t-mid) var(--ease);
  }
  @keyframes slide { from { transform: translateX(100%) } }

  header { display: flex; align-items: center; padding: 13px 14px; border-bottom: var(--bw) solid var(--line); }
  h2 { margin: 0; font-family: var(--display); font-size: 15px; font-weight: 700; letter-spacing: -.02em; }
  .x { margin-left: auto; font-size: 18px; line-height: 1; color: var(--ink-faint); }

  .scroll { overflow-y: auto; padding: 0 14px 20px; }
  section { padding: 13px 0; border-bottom: var(--bw) solid var(--line); }
  h3 {
    margin: 0 0 7px; font-family: var(--display); font-weight: 700; font-size: 10.5px;
    letter-spacing: .06em; text-transform: uppercase; color: var(--ink-soft);
  }
  .dim { color: var(--ink-faint); font-weight: 400; }
  .explain { margin: 0 0 8px; font-size: 11.5px; line-height: 1.45; color: var(--ink-soft); }
  .explain.err { color: var(--danger); }
  code { font-size: 11px; background: var(--paper); padding: 1px 4px; border-radius: 4px;
         border: 1.5px solid var(--line); }

  .opt {
    display: flex; align-items: center; justify-content: space-between; gap: 10px;
    padding: 4px 0; font-size: 12.5px;
  }
  .seg-group { display: flex; gap: 3px; }
  .seg {
    padding: 3px 9px; border: var(--bw) solid var(--line); border-radius: 6px;
    font-family: var(--display); font-weight: 500; font-size: 11.5px;
    color: var(--ink-soft); white-space: nowrap; background: var(--surface);
  }
  .seg:hover { background: var(--accent); color: var(--accent-ink); }
  .seg.on { background: var(--ink); color: var(--paper); }
  select {
    padding: 3px 7px; border: var(--bw) solid var(--line); border-radius: 6px;
    background: var(--surface); font-size: 12px; outline: none;
  }
  input[type='checkbox'] { accent-color: var(--accent); }
  .btn {
    padding: 4px 11px; border: var(--bw) solid var(--line); border-radius: 6px;
    font-family: var(--display); font-weight: 500; font-size: 12px; background: var(--surface);
  }
  .btn:hover { background: var(--accent); color: var(--accent-ink); }

  .keys { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; }
  .keys li { font-size: 12px; color: var(--ink-soft); }
  kbd {
    font: inherit; font-size: 10.5px; padding: 0 4px;
    border: 1.5px solid var(--line); border-radius: 4px; background: var(--paper); color: var(--ink);
  }
</style>
