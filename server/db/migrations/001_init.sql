-- teauxdeaux initial schema.
-- Identity is separate from placement: one item, many placements. Every view in the
-- app is the same placement query with a different container_type.

CREATE TABLE item (
  id                  TEXT PRIMARY KEY,
  type                TEXT NOT NULL DEFAULT 'task' CHECK (type IN ('task','note')),
  title               TEXT NOT NULL DEFAULT '',

  -- subtasks. NULL = top level. Capped at one level deep by triggers below.
  parent_id           TEXT REFERENCES item(id) ON DELETE CASCADE,

  status              TEXT NOT NULL DEFAULT 'open' CHECK (status IN ('open','done','wont_do')),
  closed_at           INTEGER,

  notes_doc           TEXT,              -- ProseMirror doc, JSON

  due_date            TEXT,              -- 'YYYY-MM-DD'
  daypart             TEXT CHECK (daypart IN ('morning','afternoon','evening','night')),
  due_time            TEXT,              -- 'HH:MM'
  remind_at           INTEGER,           -- epoch ms; distinct from due date

  is_urgent           INTEGER NOT NULL DEFAULT 0,
  is_important        INTEGER NOT NULL DEFAULT 0,

  bg_color            TEXT,
  checkbox_color      TEXT,

  collapsed           INTEGER NOT NULL DEFAULT 0,   -- per-item, persisted

  created_at          INTEGER NOT NULL,
  updated_at          INTEGER NOT NULL,
  deleted_at          INTEGER,           -- soft delete; the row is never removed

  ticktick_id         TEXT,
  ticktick_project_id TEXT,
  ticktick_etag       TEXT,
  sync_state          TEXT NOT NULL DEFAULT 'local'
      CHECK (sync_state IN ('local','synced','dirty','conflict'))
);

CREATE INDEX item_parent      ON item(parent_id);
CREATE INDEX item_live        ON item(deleted_at) WHERE deleted_at IS NULL;
CREATE INDEX item_due         ON item(due_date)   WHERE deleted_at IS NULL;
CREATE INDEX item_remind      ON item(remind_at)  WHERE remind_at IS NOT NULL;
CREATE UNIQUE INDEX item_tt   ON item(ticktick_id) WHERE ticktick_id IS NOT NULL;

-- Two-level cap (parent -> child, no grandchildren). Enforced here as well as in the
-- API so a bad write can never corrupt the tree. Matches what TickTick can represent.
CREATE TRIGGER item_depth_insert BEFORE INSERT ON item
WHEN NEW.parent_id IS NOT NULL
 AND (SELECT parent_id FROM item WHERE id = NEW.parent_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'depth: subtasks may not have subtasks'); END;

CREATE TRIGGER item_depth_update BEFORE UPDATE OF parent_id ON item
WHEN NEW.parent_id IS NOT NULL
 AND (SELECT parent_id FROM item WHERE id = NEW.parent_id) IS NOT NULL
BEGIN SELECT RAISE(ABORT, 'depth: subtasks may not have subtasks'); END;

-- ...and the same rule from the other side: a task that already has children
-- cannot itself become a child.
CREATE TRIGGER item_depth_promote BEFORE UPDATE OF parent_id ON item
WHEN NEW.parent_id IS NOT NULL
 AND EXISTS (SELECT 1 FROM item WHERE parent_id = NEW.id)
BEGIN SELECT RAISE(ABORT, 'depth: a task with subtasks cannot become a subtask'); END;

-- ---------------------------------------------------------------------------
-- placement: where an item appears. A drag ALWAYS inserts or re-stamps a
-- placement and NEVER deletes one. The redundancy toggle is a read-time filter.
-- ---------------------------------------------------------------------------
CREATE TABLE placement (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,   -- monotonic: breaks created_at ties
  item_id        TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  container_type TEXT NOT NULL CHECK (container_type IN ('day','sublist','important','kanban')),
  container_id   TEXT,          -- 'YYYY-MM-DD' | sublist id | NULL (important) | column name
  sort_order     TEXT NOT NULL, -- fractional index; a drop is one row update, never a reindex
  created_at     INTEGER NOT NULL
);

-- One appearance per container. Re-dropping into a container the item already
-- occupies re-stamps created_at instead of duplicating, so "latest wins" follows
-- the most recent drag.
CREATE UNIQUE INDEX placement_unique
  ON placement(item_id, container_type, IFNULL(container_id, ''));
CREATE INDEX placement_container ON placement(container_type, container_id, sort_order);
CREATE INDEX placement_item      ON placement(item_id);

-- ---------------------------------------------------------------------------
CREATE TABLE category (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  sort_order TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  deleted_at INTEGER
);

CREATE TABLE sublist (
  id          TEXT PRIMARY KEY,
  category_id TEXT NOT NULL REFERENCES category(id) ON DELETE CASCADE,
  name        TEXT NOT NULL,
  emoji       TEXT,              -- renders as a tag on every item in this sublist
  sort_order  TEXT NOT NULL,
  created_at  INTEGER NOT NULL,
  deleted_at  INTEGER
);
CREATE INDEX sublist_category ON sublist(category_id);

-- ---------------------------------------------------------------------------
-- Time tracking: rows with timestamps, never an accumulating counter. Elapsed is
-- computed at render, so it survives tab throttling and restarts at zero CPU cost.
CREATE TABLE time_entry (
  id         TEXT PRIMARY KEY,
  item_id    TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  started_at INTEGER NOT NULL,
  ended_at   INTEGER
);
CREATE INDEX time_entry_item    ON time_entry(item_id);
CREATE INDEX time_entry_running ON time_entry(ended_at) WHERE ended_at IS NULL;

-- Reminders are polled from this table on a coarse interval, never held as
-- setTimeouts, so they survive restarts and sleep.
CREATE TABLE reminder (
  id           TEXT PRIMARY KEY,
  item_id      TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  fire_at      INTEGER NOT NULL,
  fired_at     INTEGER,
  dismissed_at INTEGER,
  snooze_of    TEXT REFERENCES reminder(id),   -- snoozing chains rather than overwrites
  created_at   INTEGER NOT NULL
);
CREATE INDEX reminder_due ON reminder(fire_at) WHERE fired_at IS NULL;
CREATE INDEX reminder_item ON reminder(item_id);

-- ---------------------------------------------------------------------------
CREATE TABLE sync_queue (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id    TEXT REFERENCES item(id) ON DELETE CASCADE,
  op         TEXT NOT NULL CHECK (op IN ('create','update','complete','delete')),
  payload    TEXT,
  attempts   INTEGER NOT NULL DEFAULT 0,
  last_error TEXT,
  next_try_at INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL
);
CREATE INDEX sync_queue_ready ON sync_queue(next_try_at);

CREATE TABLE tombstone (
  id          INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id     TEXT NOT NULL,
  ticktick_id TEXT,
  deleted_at  INTEGER NOT NULL
);

CREATE TABLE setting (
  key   TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE sync_meta (
  key   TEXT PRIMARY KEY,
  value TEXT
);
