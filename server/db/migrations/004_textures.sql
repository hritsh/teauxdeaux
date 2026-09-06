-- Textures: a second, colour-independent axis for telling things apart.
--
-- Colour alone runs out fast — there are only so many distinguishable tints, and two
-- lists that both want "blue-ish" end up indistinguishable. A pattern layered over the
-- colour multiplies the available combinations and, unlike colour, still reads for
-- anyone who cannot separate two hues.
--
-- Values are pattern names ('stripes', 'dots', 'grid', 'hatch', 'checks'), resolved to
-- CSS in the client so each theme can pick its own contrast.

ALTER TABLE item    ADD COLUMN texture TEXT;
ALTER TABLE sublist ADD COLUMN texture TEXT;
