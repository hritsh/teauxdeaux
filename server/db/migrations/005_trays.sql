-- Trays: named holding areas that are neither a day nor a list.
--
-- The Inbox was a single hard-coded container. Generalising it to a table means the
-- same machinery gives you "Saved for later" and any other tab you want to add, with
-- no new container kind and no new query path. The Inbox simply becomes the first,
-- built-in tray.
--
-- `built_in` marks the two that ship: they can be renamed but not deleted, because
-- capture has to have somewhere guaranteed to land.

CREATE TABLE tray (
  id         TEXT PRIMARY KEY,
  name       TEXT NOT NULL,
  emoji      TEXT,
  built_in   INTEGER NOT NULL DEFAULT 0,
  sort_order TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  deleted_at INTEGER
);

INSERT INTO tray (id, name, emoji, built_in, sort_order, created_at) VALUES
  ('inbox', 'Inbox',           '📥', 1, 'a0', unixepoch() * 1000),
  ('later', 'Saved for later', '🔖', 1, 'a1', unixepoch() * 1000);

-- Existing inbox placements carried a NULL container_id; point them at the tray.
UPDATE placement SET container_id = 'inbox'
 WHERE container_type = 'inbox' AND container_id IS NULL;
