-- Lists and categories can carry a colour.
--
-- A list's colour flows down to every item filed in it, so a whole area of work can
-- be recognised at a glance without colouring cards one at a time. A category's
-- colour is for its own badge only and deliberately does NOT reach the cards —
-- categories group lists, and if both levels tinted cards the board would be a
-- wash of colour with no signal left.
--
-- Values are token names ('amber', 'sky', …), never hex, for the same reason item
-- colours are: a hex can only be correct in one theme.

ALTER TABLE sublist  ADD COLUMN color TEXT;
ALTER TABLE category ADD COLUMN color TEXT;
