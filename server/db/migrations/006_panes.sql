-- Trays gain a colour, matching lists and categories.
ALTER TABLE tray ADD COLUMN color TEXT;

-- Inbox and Important are pinned panes rather than trays, but the user should be able
-- to place and colour them the same way. Their state lives in `setting` (they are
-- singletons, so a table would be two rows that can never grow); these are the
-- defaults, written here so an existing database picks them up.
INSERT OR IGNORE INTO setting (key, value) VALUES
  ('pane.inbox.place',     'top'),
  ('pane.important.place', 'bottom'),
  ('pane.inbox.color',     ''),
  ('pane.important.color', '');
