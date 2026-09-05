/**
 * Demo data for eyeballing the timeline. Writes to whatever TEAUXDEAUX_DIR points
 * at, so it never touches real data unless you tell it to.
 */
import { openDb } from '../server/db/index.ts';
import { createItem } from '../server/lib/items.ts';
import { place } from '../server/lib/placements.ts';
import { newId } from '../server/lib/ids.ts';
import { keyBetween } from '../server/lib/placements.ts';

const db = openDb();
const iso = (n: number) => {
  const d = new Date(); d.setDate(d.getDate() + n);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};

let order: string | null = null;
const nextOrder = () => (order = keyBetween(order, null));

function category(name: string) {
  const id = newId();
  db.query('INSERT INTO category (id, name, sort_order, created_at) VALUES (?,?,?,?)')
    .run(id, name, nextOrder(), Date.now());
  return id;
}
function sublist(categoryId: string, name: string, emoji: string) {
  const id = newId();
  db.query('INSERT INTO sublist (id, category_id, name, emoji, sort_order, created_at) VALUES (?,?,?,?,?,?)')
    .run(id, categoryId, name, emoji, nextOrder(), Date.now());
  return id;
}

const work = category('Work');
const personal = category('Personal');
const music = category('Music');
const admin = sublist(work, 'Admin', '🧾');
const shipping = sublist(work, 'Shipping', '🚢');
const reading = sublist(personal, 'Reading', '📕');
const studio = sublist(music, 'Studio', '🎧');

const T = (title: string, extra: any = {}) => createItem(db, { title, ...extra });

// today
const spike = T('Run the TickTick spike', { is_urgent: 1, is_important: 1 });
place(db, { itemId: spike.id, containerType: 'day', containerId: iso(0) });
place(db, { itemId: spike.id, containerType: 'important' });

const standup = T('Standup', { due_time: '09:30' });
place(db, { itemId: standup.id, containerType: 'day', containerId: iso(0) });

const notes = T('Write up the sync design', { daypart: 'afternoon' });
place(db, { itemId: notes.id, containerType: 'day', containerId: iso(0) });
place(db, { itemId: notes.id, containerType: 'sublist', containerId: shipping });

const done = T('Pick the type scale', { status: 'done', closed_at: Date.now() });
db.query("UPDATE item SET status='done', closed_at=? WHERE id=?").run(Date.now(), done.id);
place(db, { itemId: done.id, containerType: 'day', containerId: iso(0) });

const skipped = T('Rewrite the CSS reset');
db.query("UPDATE item SET status='wont_do', closed_at=? WHERE id=?").run(Date.now(), skipped.id);
place(db, { itemId: skipped.id, containerType: 'day', containerId: iso(0) });

// tomorrow — a parent with subtasks
const chapter = T('Read chapter 3', { bg_color: 'amber' });
place(db, { itemId: chapter.id, containerType: 'day', containerId: iso(1) });
place(db, { itemId: chapter.id, containerType: 'sublist', containerId: reading });
const c1 = createItem(db, { title: 'Notes on §3.1', parent_id: chapter.id });
const c2 = createItem(db, { title: 'Notes on §3.2', parent_id: chapter.id });
const c3 = createItem(db, { title: 'Summarise', parent_id: chapter.id });
db.query("UPDATE item SET status='done', closed_at=? WHERE id=?").run(Date.now(), c1.id);
// a subtask that also earns its own day
place(db, { itemId: c3.id, containerType: 'day', containerId: iso(3) });

const bank = T('Call the bank', { due_time: '16:00', is_urgent: 1, checkbox_color: 'orange' });
place(db, { itemId: bank.id, containerType: 'day', containerId: iso(1) });
place(db, { itemId: bank.id, containerType: 'sublist', containerId: admin });

// later in the week
for (const [n, title, extra] of [
  [2, 'Mix v2 of the demo', { bg_color: 'sky' }],
  [2, 'Groceries', { bg_color: 'mint' }],
  [3, 'Ship the timeline view', { is_important: 1 }],
  [4, 'Retro', { daypart: 'morning' }],
  [5, 'Pay the invoice', { is_urgent: 1, bg_color: 'red' }],
] as [number, string, any][]) {
  const it = T(title, extra);
  place(db, { itemId: it.id, containerType: 'day', containerId: iso(n) });
}

const mix = db.query("SELECT id FROM item WHERE title='Mix v2 of the demo'").get() as any;
place(db, { itemId: mix.id, containerType: 'sublist', containerId: studio });

// Important, without a date
const rethink = T('Rethink the redundancy toggle', { is_important: 1 });
place(db, { itemId: rethink.id, containerType: 'important' });

// unscheduled, living in their lists
for (const [sl, title] of [[reading, 'Finish the Pynchon'], [studio, 'Buy monitor stands'],
                           [admin, 'Renew the domain'], [shipping, 'Draft release notes']] as [string, string][]) {
  const it = T(title);
  place(db, { itemId: it.id, containerType: 'sublist', containerId: sl });
}

console.log('seeded');
