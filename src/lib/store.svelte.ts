import { api } from './api.ts';
import { todayISO, addDays } from './dates.ts';

export type ContainerType = 'day' | 'sublist' | 'important' | 'kanban' | 'inbox';
export type Status = 'open' | 'done' | 'wont_do';

export interface Item {
  id: string; title: string; parent_id: string | null; status: Status;
  closed_at: number | null; notes_doc: string | null;
  due_date: string | null; daypart: string | null; due_time: string | null;
  overdue_since: string | null;
  remind_at: number | null; is_urgent: number; is_important: number;
  bg_color: string | null; checkbox_color: string | null; texture: string | null;
  collapsed: number;
  /** First ~400 chars of the note body, so a card can advertise and preview it. */
  note_preview: string | null;
  created_at: number; updated_at: number; deleted_at: number | null;
}
export interface Row { placementId: number; itemId: string; sortOrder: string }
export interface Column { key: string; containerType: ContainerType; containerId: string | null; rows: Row[] }

export interface Tray extends Column {
  id: string;
  name: string;
  emoji: string | null;
  color: string | null;
  /** Built-in trays can be renamed but not closed — capture must always have a home. */
  built_in: number;
}

export interface Sublist extends Column {
  id: string;
  name: string;
  emoji: string | null;
  /** Flows down to every item filed in this list. */
  color: string | null;
  /** How far that colour reaches: the whole card, or just the tag chip. */
  color_scope: 'card' | 'tag';
  texture: string | null;
  /** When something was last filed here — drives the "recently added to" sort. */
  last_added_at: number | null;
  /** How many open items it holds — drives the "most unfinished" sort. */
  open_count: number;
}

export interface State {
  settings: Record<string, string>;
  range: { start: string; days: number; dates: string[] };
  items: Record<string, Item>;
  childrenByParent: Record<string, string[]>;
  emojiByItem: Record<string, string[]>;
  listsByItem: Record<string, { id: string; name: string; emoji: string | null; color: string | null }[]>;
  listColorByItem: Record<string, string>;
  listTextureByItem: Record<string, string>;
  appearances: Record<string, { type: ContainerType; id: string | null }[]>;
  hiddenPlacements: number[];
  today: string;
  important: Column;
  trays: Tray[];
  days: Column[];
  categories: { id: string; name: string; color: string | null; sublists: Sublist[] }[];
}

class Store {
  state = $state<State | null>(null);
  // A wide window that grows at either end as you scroll, so the timeline runs
  // indefinitely in both directions rather than being a fixed week.
  start = $state(addDays(todayISO(), -7));
  days = $state(35);
  loading = $state(true);
  error = $state<string | null>(null);
  toast = $state<{ text: string; undo?: () => void } | null>(null);

  activeCategory = $state<string | null>(null);
  activeTray = $state<string | null>(null);
  openItemId = $state<string | null>(null);
  capturing = $state(false);
  showSettings = $state(false);

  get settings() { return this.state?.settings ?? {}; }
  /** The server's calendar day, refreshed on every load — never read once and kept. */
  get today() { return this.state?.today ?? todayISO(); }
  get items() { return this.state?.items ?? {}; }

  item(id: string): Item | undefined { return this.state?.items[id]; }
  children(id: string): Item[] {
    const ids = this.state?.childrenByParent[id] ?? [];
    return ids.map(i => this.state!.items[i]).filter(Boolean);
  }
  emoji(id: string): string[] { return this.state?.emojiByItem[id] ?? []; }

  /** Other places this item shows up, for the "also on…" hint in the popup. */
  otherAppearances(id: string, exclude?: { type: ContainerType; id: string | null }) {
    return (this.state?.appearances[id] ?? []).filter(
      a => !(exclude && a.type === exclude.type && a.id === exclude.id),
    );
  }

  async load(opts: { silent?: boolean } = {}) {
    if (!opts.silent) this.loading = true;
    try {
      this.state = await api.get(`/state?start=${this.start}&days=${this.days}`);
      this.error = null;
    } catch (e: any) {
      this.error = e.message;
    } finally {
      this.loading = false;
    }
  }

  /** Grow the loaded window at one end. The caller keeps the scroll position stable. */
  async extend(dir: 'past' | 'future', by = 14) {
    if (dir === 'past') this.start = addDays(this.start, -by);
    this.days += by;
    // Keep the window bounded so a long session cannot grow without limit.
    const MAX = 400;
    if (this.days > MAX) {
      const trim = this.days - MAX;
      this.days = MAX;
      if (dir === 'future') this.start = addDays(this.start, trim);
    }
    await this.load({ silent: true });
  }

  async goToday() { this.start = addDays(todayISO(), -7); await this.load({ silent: true }); }

  // ── mutations. Each applies optimistically, then reconciles. ──────────────

  async setStatus(id: string, status: Status, cascadeChildren = false) {
    const item = this.item(id);
    if (item) { item.status = status; item.closed_at = status === 'open' ? null : Date.now(); }
    await api.post(`/items/${id}/status`, { status, cascadeChildren });
    await this.load({ silent: true });
  }

  async toggleDone(id: string) {
    const item = this.item(id);
    if (!item) return;
    // The checkbox means done, and only done.
    await this.setStatus(id, item.status === 'done' ? 'open' : 'done');
  }

  async create(fields: Record<string, unknown>) {
    const created = await api.post('/items', fields);
    await this.load({ silent: true });
    return created;
  }

  async update(id: string, patch: Record<string, unknown>) {
    const item = this.item(id);
    if (item) Object.assign(item, patch);
    await api.patch(`/items/${id}`, patch);
    await this.load({ silent: true });
  }

  /** Deletion is heavier than won't-do: it always offers an undo. */
  async remove(id: string) {
    const title = this.item(id)?.title ?? 'item';
    await api.del(`/items/${id}`);
    await this.load({ silent: true });
    this.showToast(`Deleted “${truncate(title)}”`, async () => {
      await api.post(`/items/${id}/restore`);
      await this.load({ silent: true });
    });
  }

  /** A drag. Copies across kinds of container, moves within one. */
  async placeItem(itemId: string, containerType: ContainerType, containerId: string | null,
                  opts: { beforeId?: number | null; afterId?: number | null;
                          from?: { containerType: ContainerType; containerId: string | null } | null } = {}) {
    await api.post('/placements', { itemId, containerType, containerId, ...opts });
    await this.load({ silent: true });
  }

  /** Explicit "remove from this day" — the only thing that drops an appearance. */
  async unplace(placementId: number) {
    await api.del(`/placements/${placementId}`);
    await this.load({ silent: true });
  }

  async setSetting(key: string, value: string) {
    if (this.state) this.state.settings[key] = value;
    await api.patch('/settings', { [key]: value });
    await this.load({ silent: true });
  }

  async addSubtask(parentId: string, title: string) {
    await api.post(`/items/${parentId}/subtask`, { title });
    await this.load({ silent: true });
  }

  async toggleCollapse(id: string) {
    const item = this.item(id);
    if (!item) return;
    await this.update(id, { collapsed: item.collapsed ? 0 : 1 });
  }

  showToast(text: string, undo?: () => void) {
    this.toast = { text, undo };
    setTimeout(() => { if (this.toast?.text === text) this.toast = null; }, 7000);
  }
}

const truncate = (s: string, n = 32) => (s.length > n ? s.slice(0, n - 1) + '…' : s);

export const store = new Store();
