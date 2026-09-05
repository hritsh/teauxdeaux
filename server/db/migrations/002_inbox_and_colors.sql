-- 1. Add 'inbox' as a container kind.
--    SQLite cannot alter a CHECK constraint, so the table is rebuilt. Placements are
--    cheap and few; correctness of the constraint is worth more than the copy.

PRAGMA foreign_keys = OFF;

CREATE TABLE placement_new (
  id             INTEGER PRIMARY KEY AUTOINCREMENT,
  item_id        TEXT NOT NULL REFERENCES item(id) ON DELETE CASCADE,
  container_type TEXT NOT NULL CHECK (container_type IN ('day','sublist','important','kanban','inbox')),
  container_id   TEXT,
  sort_order     TEXT NOT NULL,
  created_at     INTEGER NOT NULL
);

INSERT INTO placement_new (id, item_id, container_type, container_id, sort_order, created_at)
  SELECT id, item_id, container_type, container_id, sort_order, created_at FROM placement;

DROP TABLE placement;
ALTER TABLE placement_new RENAME TO placement;

CREATE UNIQUE INDEX placement_unique
  ON placement(item_id, container_type, IFNULL(container_id, ''));
CREATE INDEX placement_container ON placement(container_type, container_id, sort_order);
CREATE INDEX placement_item      ON placement(item_id);

PRAGMA foreign_keys = ON;

-- 2. Colours become theme tokens rather than raw hex.
--    A stored hex can only ever be right in one theme: the pastel swatches turned
--    into near-white text on pale yellow in dark mode. Storing the *name* lets each
--    theme resolve its own value.

UPDATE item SET bg_color = CASE lower(bg_color)
  WHEN '#ffe9d6' THEN 'orange'
  WHEN '#fff6c9' THEN 'amber'
  WHEN '#dff3e0' THEN 'mint'
  WHEN '#daebff' THEN 'sky'
  WHEN '#efe2ff' THEN 'violet'
  WHEN '#ffe1ec' THEN 'pink'
  ELSE NULL
END WHERE bg_color IS NOT NULL;

UPDATE item SET checkbox_color = CASE lower(checkbox_color)
  WHEN '#c2410c' THEN 'orange'
  WHEN '#b45309' THEN 'amber'
  WHEN '#15803d' THEN 'mint'
  WHEN '#1d4ed8' THEN 'sky'
  WHEN '#6d28d9' THEN 'violet'
  WHEN '#be185d' THEN 'pink'
  ELSE NULL
END WHERE checkbox_color IS NOT NULL;
