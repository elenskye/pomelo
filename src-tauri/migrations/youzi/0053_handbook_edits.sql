-- 2.0 P8: the 手册 changes prompts and holds my own skills.
-- prompt_overrides.base: the built-in text when I changed it (prompts.rs; NULL: not known — saved before P8). When the
-- program's text later differs from it, the 手册 marks that prompt.
ALTER TABLE prompt_overrides ADD COLUMN base TEXT;

-- 今日简报's prompt and DevJanitor's SKILL were settings of their own pages; now prompts like the others (undoable, exported).
INSERT INTO prompt_overrides (key, content)
  SELECT 'brief.prompt', json_extract(value, '$') FROM preferences
  WHERE key = 'brief.prompt' AND json_type(value) = 'text' AND trim(json_extract(value, '$')) <> ''
  ON CONFLICT (key) DO NOTHING;
INSERT INTO prompt_overrides (key, content)
  SELECT 'janitor.skill', json_extract(value, '$') FROM preferences
  WHERE key = 'janitor.skill' AND json_type(value) = 'text' AND trim(json_extract(value, '$')) <> ''
  ON CONFLICT (key) DO NOTHING;
DELETE FROM preferences WHERE key IN ('brief.prompt', 'janitor.skill');

-- My own skills (skills/mine.rs): name = what 「/名字」 calls (unique, the SKILL.md's), skill = the whole SKILL.md, tools = JSON
-- list of the tool names it ticks; enabled; auto = 柚子 decides (its description always goes along), else only when named.
CREATE TABLE my_skills (
  id         INTEGER PRIMARY KEY,
  name       TEXT NOT NULL UNIQUE,
  skill      TEXT NOT NULL,
  tools      TEXT NOT NULL DEFAULT '[]',
  enabled    INTEGER NOT NULL DEFAULT 1,
  auto       INTEGER NOT NULL DEFAULT 0,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
