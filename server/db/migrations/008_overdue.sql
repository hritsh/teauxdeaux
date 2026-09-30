-- The day an unfinished item was originally due, set when it rolls forward.
--
-- Rolling an item onto today rewrites its placement and due_date, which is what makes
-- it show up where you are looking. This column is what stops that from erasing the
-- fact that it is late: the card is painted overdue, and says since when, until you
-- finish it or deliberately put it on another day.

ALTER TABLE item ADD COLUMN overdue_since TEXT;
