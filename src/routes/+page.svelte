<script lang="ts">
  import '../lib/styles/app.css';
  import { store, type ContainerType } from '$lib/store.svelte.ts';
  import { monitorDrops } from '$lib/dnd.ts';
  import { weekdayShort, dayNumber, monthShort, isToday, isWeekend, isPast, prettyDate } from '$lib/dates.ts';
  import Column from '$lib/components/Column.svelte';
  import CategoryBar from '$lib/components/CategoryBar.svelte';
  import QuickCapture from '$lib/components/QuickCapture.svelte';
  import DetailPopup from '$lib/components/DetailPopup.svelte';
  import SettingsPanel from '$lib/components/SettingsPanel.svelte';
  import Toast from '$lib/components/Toast.svelte';

  store.load();

  /** Look up the current rows of a container, so a drop can find its neighbours. */
  function rowsOf(ct: ContainerType, cid: string | null) {
    const s = store.state;
    if (!s) return [];
    if (ct === 'important') return s.important.rows;
    if (ct === 'day') return s.days.find(d => d.containerId === cid)?.rows ?? [];
    if (ct === 'sublist')
      return s.categories.flatMap(c => c.sublists).find(sl => sl.id === cid)?.rows ?? [];
    return [];
  }

  $effect(() =>
    monitorDrops(({ itemId, containerType, containerId, beforeId, afterId }) => {
      store.placeItem(itemId, containerType, containerId, { beforeId, afterId });
    }, rowsOf),
  );

  // Server-sent events: reminders and sync notices. No polling in the UI — an idle
  // tab must cost nothing.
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
    // Delivery path 3: only useful when the tab is already focused. Paths 1 and 2
    // live on the server.
    if (typeof Notification === 'undefined' || Notification.permission !== 'granted') return;
    const n = new Notification('teauxdeaux', { body: title, tag: itemId });
    n.onclick = () => { window.focus(); store.openItemId = itemId; };
  }

  function onKey(e: KeyboardEvent) {
    const typing = /^(INPUT|TEXTAREA)$/.test((e.target as HTMLElement)?.tagName)
      || (e.target as HTMLElement)?.isContentEditable;

    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault(); store.capturing = true; return;
    }
    if (typing) return;
    if (e.key === 'Escape') { store.openItemId = null; store.showSettings = false; return; }

    switch (e.key) {
      case 't': store.goToday(); break;
      case '[': store.shift(-store.days); break;
      case ']': store.shift(store.days); break;
      case ',': store.showSettings = !store.showSettings; break;
      case 'w': store.setSetting('wontdo.show', store.settings['wontdo.show'] === 'true' ? 'false' : 'true'); break;
    }
  }
</script>

<svelte:window
  onkeydown={onKey}
  onfocus={() => store.load({ silent: true })}
/>

<div class="app">
  <header>
    <h1>teauxdeaux</h1>

    <nav class="range" aria-label="Timeline range">
      <button onclick={() => store.shift(-store.days)} aria-label="Previous week" title="Previous ([)">‹</button>
      <button class="today" onclick={() => store.goToday()} title="Jump to today (t)">today</button>
      <button onclick={() => store.shift(store.days)} aria-label="Next week" title="Next (])">›</button>
    </nav>

    <div class="right">
      {#if store.settings['wontdo.show'] === 'true'}
        <button class="pill" onclick={() => store.setSetting('wontdo.show', 'false')} title="Hide won't-do (w)">
          showing won't-do
        </button>
      {/if}
      <button class="pill" onclick={() => (store.capturing = true)} title="Quick capture (⌘K)">⌘K</button>
      <button class="pill" onclick={() => (store.showSettings = !store.showSettings)}
        aria-label="Settings" title="Settings (,)">⚙</button>
    </div>
  </header>

  {#if store.error}
    <p class="error" role="alert">{store.error} — is the server running?</p>
  {/if}

  {#if store.state}
    <main class="timeline">
      <!-- Important is pinned leftmost and recessed: distinct by tone and position,
           never by colour, so user colour keeps reading clearly. -->
      <section class="important" aria-label="Important">
        <div class="head">
          <span class="weekday">pinned</span>
          <span class="label">Important</span>
        </div>
        <div class="body">
          <Column column={store.state.important} defaults={{ is_important: true }} />
        </div>
      </section>

      <div class="days">
        {#each store.state.days as day (day.containerId)}
          <section
            class="day"
            class:today={isToday(day.containerId!)}
            class:weekend={isWeekend(day.containerId!)}
            class:past={isPast(day.containerId!)}
            aria-label={prettyDate(day.containerId!)}
          >
            <div class="head">
              <span class="weekday">{weekdayShort(day.containerId!)}</span>
              <!-- The one place boldness is spent: today's numeral, the only type
                   in the app above 20px. -->
              <span class="num">{dayNumber(day.containerId!)}</span>
              {#if dayNumber(day.containerId!) === '1'}<span class="month">{monthShort(day.containerId!)}</span>{/if}
            </div>
            <div class="body">
              <Column column={day} defaults={{ due_date: day.containerId }} />
            </div>
          </section>
        {/each}
      </div>
    </main>

    <CategoryBar />
  {:else if store.loading}
    <p class="loading">…</p>
  {/if}
</div>

{#if store.capturing}<QuickCapture />{/if}
{#if store.openItemId}<DetailPopup id={store.openItemId} />{/if}
{#if store.showSettings}<SettingsPanel />{/if}
<Toast />

<style>
  .app { display: flex; flex-direction: column; height: 100vh; }

  header {
    display: flex; align-items: center; gap: 16px;
    height: 40px; padding: 0 12px;
    border-bottom: 1px solid var(--rule);
    flex: 0 0 auto;
  }
  h1 { margin: 0; font-size: 13px; font-weight: 600; letter-spacing: -.01em; }

  .range { display: flex; align-items: center; gap: 2px; }
  .range button {
    padding: 2px 7px; border-radius: 4px; color: var(--ink-soft); font-size: 12.5px;
  }
  .range button:hover { background: var(--accent-wash); color: var(--ink); }

  .right { margin-left: auto; display: flex; align-items: center; gap: 4px; }
  .pill {
    padding: 2px 8px; border: 1px solid var(--rule); border-radius: 5px;
    color: var(--ink-soft); font-size: 11.5px;
  }
  .pill:hover { border-color: var(--accent); color: var(--ink); }

  .error { margin: 12px; color: var(--danger); font-size: 12.5px; }
  .loading { margin: 24px; color: var(--ink-faint); }

  /* ── the timeline ── */
  .timeline { flex: 1 1 auto; display: flex; min-height: 0; }

  .important {
    flex: 0 0 var(--col);
    display: flex; flex-direction: column;
    background: var(--paper);
    border-right: 1px solid var(--rule);
  }
  /* Important shares the day columns' header geometry so its list starts on the
     same line — it reads as part of the same row of columns, just recessed. */
  .important .label {
    position: absolute; bottom: 7px; left: var(--gutter);
    font-size: 13px; font-weight: 600; letter-spacing: -.01em; line-height: 1;
  }

  .days {
    flex: 1 1 auto; display: flex; min-width: 0;
    overflow-x: auto; overflow-y: hidden;
    scroll-snap-type: x proximity;
  }
  .day {
    flex: 1 0 var(--col); min-width: var(--col);
    display: flex; flex-direction: column;
    background: var(--surface);
    border-right: 1px solid var(--rule);
    scroll-snap-align: start;
  }
  .day.weekend { background: color-mix(in srgb, var(--ink) 2.5%, var(--surface)); }
  .day.past .head { opacity: .5; }

  /* Weekday stacked above the numeral, both anchored to fixed offsets in a
     fixed-height box. Today's 40px numeral then grows *into* the header instead
     of shoving its column out of step with the others — every weekday label and
     every list top lands on the same line across the whole timeline. */
  .head {
    position: relative;
    flex: 0 0 auto;
    height: 64px;   /* tall enough that the 40px numeral clears the weekday label */
    padding: 0 var(--gutter);
    border-bottom: 1px solid var(--rule-soft);
  }
  .weekday {
    position: absolute; top: 7px; left: var(--gutter);
    font-size: 11px; font-weight: 500; line-height: 1; color: var(--ink-soft);
  }
  .num {
    position: absolute; bottom: 7px; left: var(--gutter);
    font-size: 17px; font-weight: 500; letter-spacing: -.02em; line-height: 1;
  }
  .month {
    position: absolute; bottom: 9px; left: calc(var(--gutter) + 22px);
    font-size: 11px; color: var(--ink-soft);
  }

  .day.today .head { border-bottom-color: var(--accent); }
  .day.today .weekday { color: var(--accent); }
  .day.today .num {
    font-size: 40px; font-weight: 600; letter-spacing: -.03em; line-height: 1;
    bottom: 3px;                      /* optical: the larger glyph needs less gap */
    color: var(--accent);
  }
  .day.today .month { bottom: 9px; left: calc(var(--gutter) + 34px); }

  .body { flex: 1 1 auto; overflow-y: auto; overflow-x: hidden; padding-top: 4px; }

  @media (max-width: 720px) {
    .important { flex-basis: 148px; }
    .day { min-width: 148px; }
  }
</style>
