-- 柚子链接: which thing each `[[目标]]` in a note's or an article's text is about (modules/links.rs; the text stays the
-- source of what is linked, this only says who that name was when it was written). `target`: as written, escapes undone,
-- trimmed, lower case. All of to_* NULL = that thing is gone: the link stays 找不到, whoever has the name later.
-- No row: nothing had the name yet. The links written before this table get theirs in Rust (links.rs `backfill`).
CREATE TABLE links (
  id           INTEGER PRIMARY KEY,
  from_note    INTEGER REFERENCES notes(id) ON DELETE CASCADE,
  from_article INTEGER REFERENCES articles(id) ON DELETE CASCADE,
  target       TEXT NOT NULL,
  to_article   INTEGER REFERENCES articles(id) ON DELETE SET NULL,
  to_note      INTEGER REFERENCES notes(id) ON DELETE SET NULL,
  to_book      INTEGER REFERENCES books(id) ON DELETE SET NULL,
  to_film      INTEGER REFERENCES films(id) ON DELETE SET NULL,
  to_game      INTEGER REFERENCES games(id) ON DELETE SET NULL,
  CHECK ((from_note IS NULL) <> (from_article IS NULL))
) STRICT;
CREATE UNIQUE INDEX links_from_note ON links(from_note, target) WHERE from_note IS NOT NULL;
CREATE UNIQUE INDEX links_from_article ON links(from_article, target) WHERE from_article IS NOT NULL;
CREATE INDEX links_to_article ON links(to_article) WHERE to_article IS NOT NULL;
CREATE INDEX links_to_note ON links(to_note) WHERE to_note IS NOT NULL;
CREATE INDEX links_to_book ON links(to_book) WHERE to_book IS NOT NULL;
CREATE INDEX links_to_film ON links(to_film) WHERE to_film IS NOT NULL;
CREATE INDEX links_to_game ON links(to_game) WHERE to_game IS NOT NULL;
