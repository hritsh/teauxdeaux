<script lang="ts">
  import '../lib/styles/app.css';
  import { store, type ContainerType } from '$lib/store.svelte.ts';
  import { monitorDrops } from '$lib/dnd.ts';
  import { weekdayShort, dayNumber, monthShort, isToday, isWeekend, isPast, prettyDate, todayISO } from '$lib/dates.ts';
  import Column from '$lib/components/Column.svelte';
  import CategoryBar from '$lib/components/CategoryBar.svelte';
  import QuickCapture from '$lib/components/QuickCapture.svelte';
  import DetailPopup from '$lib/components/DetailPopup.svelte';
  import SettingsPanel from '$lib/components/SettingsPanel.svelte';
  import Toast from '$lib/components/Toast.svelte';
  import Trash from '$lib/components/Trash.svelte';
  import TrayPanel from '$lib/components/TrayPanel.svelte';

  let daysEl = $state<HTMLDivElement>();
  let splitPct = $state(58);
  let dragging = $state(false);
  let theme = $state<'system' | 'light' | 'dark'>('system');

  store.load().then(() => queueMicrotask(scrollToToday));

  // ── theme ────────────────────────────────────────────────────────────────
  $effect(() => {
    const saved = (localStorage.getItem('theme') as typeof theme) || 'system';
    theme = saved;
    applyTheme(saved);
    const savedSplit = Number(localStorage.getItem('split'));
    if (savedSplit >= 20 && savedSplit <= 85) splitPct = savedSplit;
  });
  // The skin is a stored preference (it says how the app should look), while the
  // theme follows the device. Different axes, so they are kept apart.
  $effect(() => {
    const skin = store.settings['view.skin'] ?? 'board';
    if (skin === 'board') document.documentElement.removeAttribute('data-skin');
    else document.documentElement.dataset.skin = skin;
  });

  const toggleSkin = () =>
    store.setSetting('view.skin', store.settings['view.skin'] === 'notebook' ? 'board' : 'notebook');

  function applyTheme(t: typeof theme) {
    if (t === 'system') document.documentElement.removeAttribute('data-theme');
    else document.documentElement.dataset.theme = t;
    localStorage.setItem('theme', t);
  }
  function cycleTheme() {
    theme = theme === 'system' ? 'light' : theme === 'light' ? 'dark' : 'system';
    applyTheme(theme);
  }

  // ── the divider ──────────────────────────────────────────────────────────
  function startSplit(e: PointerEvent) {
    dragging = true;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function moveSplit(e: PointerEvent) {
    if (!dragging) return;
    const pct = (e.clientY - 44) / (innerHeight - 44) * 100;
    splitPct = Math.min(85, Math.max(18, pct));
  }
  function endSplit() {
    if (!dragging) return;
    dragging = false;
    localStorage.setItem('split', String(Math.round(splitPct)));
  }

  // ── the timeline scrolls indefinitely in both directions ─────────────────
  function scrollToToday(smooth = false) {
    const el = daysEl;
    if (!el || !store.state) return;
    const i = store.state.range.dates.indexOf(todayISO());
    if (i < 0) return;
    const colW = el.scrollWidth / store.state.range.dates.length;
    el.scrollTo({ left: Math.max(0, i * colW - colW * 0.5), behavior: smooth ? 'smooth' : 'auto' });
  }

  let extending = false;
  async function onScroll() {
    const el = daysEl;
    if (!el || extending || !store.state) return;
    const colW = el.scrollWidth / store.state.range.dates.length;
    const near = colW * 3;

    if (el.scrollLeft < near) {
      // Prepending shifts everything right; compensate so the view does not jump.
      extending = true;
      const before = el.scrollWidth;
      await store.extend('past', 14);
      requestAnimationFrame(() => {
        el.scrollLeft += el.scrollWidth - before;
        extending = false;
      });
    } else if (el.scrollLeft + el.clientWidth > el.scrollWidth - near) {
      extending = true;
      await store.extend('future', 14);
      extending = false;
    }
  }

  // ── drops ────────────────────────────────────────────────────────────────
  function rowsOf(ct: ContainerType, cid: string | null) {
    const s = store.state;
    if (!s) return [];
    if (ct === 'important') return s.important.rows;
    if (ct === 'inbox') return s.trays.find(t => t.id === cid)?.rows ?? [];
    if (ct === 'day') return s.days.find(d => d.containerId === cid)?.rows ?? [];
    if (ct === 'sublist') return s.categories.flatMap(c => c.sublists).find(sl => sl.id === cid)?.rows ?? [];
    return [];
  }

  $effect(() =>
    monitorDrops(({ itemId, containerType, containerId, beforeId, afterId, from }) => {
      store.placeItem(itemId, containerType, containerId, { beforeId, afterId, from });
    }, rowsOf),
  );

  $effect(() => {
    const es = new EventSource('/api/events');
    es.onmessage = (e) => {
      const msg = JSON.parse(e.data);
      if (msg.type === 'reminders') {
        for (const r of msg.reminders) notify(r.title, r.item_id);
        store.load({ silent: true });
      }
      if (msg.type === 'sync') store.load({ silent: true });
    };
    return () => es.close();
  });

  function notify(title: string, itemId: string) {
    if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
    const n = new Notification('teauxdeaux', { body: title, tag: itemId });
    n.onclick = () => { window.focus(); store.openItemId = itemId; };
  }

  function onKey(e: KeyboardEvent) {
    const el = e.target as HTMLElement;
    const typing = /^(INPUT|TEXTAREA|SELECT)$/.test(el?.tagName) || el?.isContentEditable;

    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault(); store.capturing = true; return;
    }
    if (typing) return;
    if (e.key === 'Escape') { store.openItemId = null; store.showSettings = false; return; }

    switch (e.key) {
      case 't': scrollToToday(true); break;
      case '[': daysEl?.scrollBy({ left: -daysEl.clientWidth * 0.8, behavior: 'smooth' }); break;
      case ']': daysEl?.scrollBy({ left:  daysEl.clientWidth * 0.8, behavior: 'smooth' }); break;
      case ',': store.showSettings = !store.showSettings; break;
      case 'd': cycleTheme(); break;
      case 'n': toggleSkin(); break;
      case 'c': store.setSetting('view.compact', store.settings['view.compact'] === 'true' ? 'false' : 'true'); break;
      case 'w': store.setSetting('wontdo.show', store.settings['wontdo.show'] === 'true' ? 'false' : 'true'); break;
    }
  }
</script>

<svelte:window
  onkeydown={onKey}
  onfocus={() => store.load({ silent: true })}
  onpointermove={moveSplit}
  onpointerup={endSplit}
/>

<div class="app board-grid" class:resizing={dragging}>
  <header>
    <h1>teauxdeaux</h1>

    <nav class="range" aria-label="Timeline">
      <button class="nav brut-flat" onclick={() => daysEl?.scrollBy({ left: -daysEl.clientWidth * 0.8, behavior: 'smooth' })}
        aria-label="Scroll back" title="Back ([)">‹</button>
      <button class="nav brut-flat today-btn" onclick={() => scrollToToday(true)} title="Jump to today (t)">today</button>
      <button class="nav brut-flat" onclick={() => daysEl?.scrollBy({ left: daysEl.clientWidth * 0.8, behavior: 'smooth' })}
        aria-label="Scroll forward" title="Forward (])">›</button>
    </nav>

    <div class="right">
      <button class="pill brut-flat" onclick={() => (store.capturing = true)} title="Quick capture (⌘K)">⌘K</button>
      <button class="pill brut-flat" class:on={store.settings['view.compact'] === 'true'}
        onclick={() => store.setSetting('view.compact', store.settings['view.compact'] === 'true' ? 'false' : 'true')}
        title="Compact rows (c)" aria-label="Toggle compact mode">⇕</button>
      <button class="pill brut-flat" onclick={cycleTheme} title={`Theme: ${theme} (d)`} aria-label="Cycle theme">
        {theme === 'dark' ? '☾' : theme === 'light' ? '☀' : '◐'}
      </button>
      <button class="pill brut-flat" onclick={() => (store.showSettings = !store.showSettings)}
        aria-label="Settings" title="Settings (,)">⚙</button>
    </div>
  </header>

  {#if store.error}
    <p class="error brut" role="alert">{store.error} — is the server running?</p>
  {/if}

  {#if store.state}
    <!-- Top: Inbox + the days. Bottom: Important + the categories. -->
    <section class="top" style:height={`${splitPct}%`}>
      <!-- The Inbox keeps its own column, or folds into the floating panel as a tab. -->
      {#if store.settings['inbox.place'] !== 'floating'}
        {@const inbox = store.state.trays.find(t => t.id === 'inbox')}
        {#if inbox}
          <aside class="pinned inbox">
            <div class="head">
              <span class="pin">inbox</span>
              <span class="count">{inbox.rows.length}</span>
            </div>
            <div class="body"><Column column={inbox} /></div>
          </aside>
        {/if}
      {/if}

      <div class="days" bind:this={daysEl} onscroll={onScroll}>
        {#each store.state.days as day (day.containerId)}
          {@const date = day.containerId ?? ''}
          <section class="day"
            class:today={isToday(date)}
            class:weekend={isWeekend(date)}
            class:past={isPast(date)}
            aria-label={prettyDate(date)}>
            <div class="head">
              <span class="weekday">{weekdayShort(date)}</span>
              <span class="num">{dayNumber(date)}</span>
              {#if dayNumber(date) === '1'}<span class="month">{monthShort(date)}</span>{/if}
            </div>
            <div class="body"><Column column={day} defaults={{ due_date: date }} /></div>
          </section>
        {/each}
      </div>
    </section>

    <!-- The divider is draggable; where you leave it is remembered. -->
    <div class="divider" class:active={dragging} onpointerdown={startSplit}
      role="slider" aria-label="Resize the halves" aria-orientation="vertical"
      aria-valuenow={Math.round(splitPct)} aria-valuemin="18" aria-valuemax="85" tabindex="0"
      onkeydown={(e) => {
        if (e.key === 'ArrowUp')   { splitPct = Math.max(18, splitPct - 4); localStorage.setItem('split', String(Math.round(splitPct))); }
        if (e.key === 'ArrowDown') { splitPct = Math.min(85, splitPct + 4); localStorage.setItem('split', String(Math.round(splitPct))); }
      }}>
      <span class="grip"></span>
    </div>

    <section class="bottom">
      <aside class="pinned important">
        <div class="head">
          <span class="pin">important</span>
          <span class="count">{store.state.important.rows.length}</span>
        </div>
        <div class="body"><Column column={store.state.important} defaults={{ is_important: true }} /></div>
      </aside>
      <CategoryBar />
    </section>
  {:else if store.loading}
    <p class="loading">…</p>
  {/if}
</div>

{#if store.capturing}<QuickCapture />{/if}
{#if store.openItemId}<DetailPopup id={store.openItemId} />{/if}
{#if store.showSettings}<SettingsPanel />{/if}
<TrayPanel />
<Trash />
<Toast />

<style>
  .app { display: flex; flex-direction: column; height: 100vh; overflow: hidden; }
  .app.resizing { cursor: row-resize; user-select: none; }

  header {
    display: flex; align-items: center; gap: 14px;
    height: 44px; padding: 0 12px; flex: 0 0 auto;
    background: var(--surface);
    border-bottom: var(--bw) solid var(--line);
    z-index: 5;
  }
  h1 {
    margin: 0; font-family: var(--display); font-weight: 700;
    font-size: 15px; letter-spacing: -.02em;
  }

  .range { display: flex; gap: 4px; }
  .nav {
    font-family: var(--display); font-weight: 500; font-size: 12px;
    padding: 3px 9px; border-radius: 6px;
  }
  .nav:hover { background: var(--accent); color: var(--accent-ink); }
  .today-btn { font-weight: 700; }

  .right { margin-left: auto; display: flex; gap: 5px; }
  .pill {
    font-family: var(--display); font-weight: 500; font-size: 12px;
    padding: 3px 9px; border-radius: 6px; min-width: 30px;
  }
  .pill:hover { background: var(--accent); color: var(--accent-ink); }
  .pill.on { background: var(--ink); color: var(--paper); }

  .error { margin: 10px 12px; padding: 8px 10px; border-radius: 6px; color: var(--danger); font-size: 12.5px; }
  .loading { margin: 24px; color: var(--ink-faint); }

  /* ── halves ── */
  .top, .bottom { display: flex; min-height: 0; overflow: hidden; }
  .top { flex: 0 0 auto; }
  .bottom { flex: 1 1 auto; }

  .pinned {
    flex: 0 0 var(--col);
    min-width: 0;
    display: flex; flex-direction: column; min-height: 0;
    border-right: var(--bw) solid var(--line);
    background: color-mix(in srgb, var(--paper) 82%, var(--ink) 4%);
  }
  .pinned .head { background: var(--surface); }

  .days {
    flex: 1 1 auto; display: flex; min-width: 0;
    overflow-x: auto; overflow-y: hidden;
    scroll-snap-type: x proximity;
  }
  .day {
    flex: 0 0 var(--col);
    /* min-width defaults to auto on a flex item, which resolves to min-content — so
       one long unbreakable card would override the fixed basis and stretch the whole
       column. Pinning it to 0 makes the column width actually fixed. */
    min-width: 0;
    display: flex; flex-direction: column; min-height: 0;
    border-right: var(--bw) solid var(--line);
    scroll-snap-align: start;
  }
  .day.weekend { background: color-mix(in srgb, var(--ink) 4%, transparent); }
  .day.weekend .head { background: color-mix(in srgb, var(--ink) 4%, var(--surface)); }
  .day.past { opacity: .72; }
  .day.today { background: color-mix(in srgb, var(--accent) 6%, transparent); }
  .day.today .head { background: color-mix(in srgb, var(--accent) 8%, var(--surface)); }

  .head {
    position: relative; flex: 0 0 auto; height: 60px;
    padding: 0 var(--gutter);
    border-bottom: var(--bw) solid var(--line);
  }
  .weekday {
    position: absolute; top: 7px; left: var(--gutter);
    font-family: var(--display); font-weight: 700; font-size: 11px;
    letter-spacing: .06em; text-transform: uppercase; color: var(--ink-soft);
    line-height: 1;
  }
  .num {
    position: absolute; bottom: 7px; left: var(--gutter);
    font-family: var(--display); font-weight: 700; font-size: 20px;
    letter-spacing: -.02em; line-height: 1;
  }
  .month {
    position: absolute; bottom: 9px; left: calc(var(--gutter) + 28px);
    font-family: var(--display); font-size: 11px; font-weight: 500; color: var(--ink-soft);
  }

  /* The one bold moment: today's numeral. */
  .day.today .weekday { color: var(--accent); }
  .day.today .num { font-size: 44px; bottom: 2px; color: var(--accent); }
  .day.today .month { bottom: 9px; left: calc(var(--gutter) + 52px); }

  .pin {
    position: absolute; bottom: 7px; left: var(--gutter);
    font-family: var(--display); font-weight: 700; font-size: 15px;
    letter-spacing: -.01em; text-transform: uppercase; line-height: 1;
  }
  .count {
    position: absolute; top: 7px; right: var(--gutter);
    font-family: var(--display); font-size: 11px; font-weight: 700; color: var(--ink-faint);
  }
  .inbox .pin { color: var(--ink); }
  .important .pin { color: var(--accent); }

  .body { flex: 1 1 auto; overflow-y: auto; overflow-x: hidden; padding-top: 8px; }

  /* ── divider ── */
  .divider {
    flex: 0 0 auto; height: 9px; cursor: row-resize;
    background: var(--surface);
    border-top: var(--bw) solid var(--line);
    border-bottom: var(--bw) solid var(--line);
    display: grid; place-items: center;
    transition: background var(--t-fast) var(--ease);
  }
  .divider:hover, .divider.active { background: var(--accent); }
  .grip {
    width: 46px; height: 3px; border-radius: 2px;
    background: var(--ink-faint);
  }
  .divider:hover .grip, .divider.active .grip { background: var(--accent-ink); }

  @media (max-width: 760px) {
    .pinned { flex-basis: 150px; }
    .day { flex-basis: 150px; }
  }
</style>
