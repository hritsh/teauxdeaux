-- How far a list's colour reaches.
--
-- 'card' tints every item filed in the list, which is right for a list you want to
-- spot across the whole board. 'tag' colours only the tag chip, which is right for a
-- list you want labelled but not shouted — otherwise one busy list floods the board
-- with a single hue and the colour stops meaning anything.

ALTER TABLE sublist ADD COLUMN color_scope TEXT NOT NULL DEFAULT 'card'
  CHECK (color_scope IN ('card', 'tag'));
