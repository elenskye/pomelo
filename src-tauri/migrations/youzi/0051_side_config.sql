-- 2.0 P6: what a 子对话 is set up with, templates that carry the same, where a 定时任务 writes, and the Inbox.
-- sessions (a 子对话's; library.rs): persona = 柚子的人格 goes first; memo_read / memo_write = 读记忆 / 写记忆;
--   tool_groups = the tool groups ticked (JSON list of keys, tools/mod.rs `Group::key`); profile = its 模型预设
--   (profile:<id>; NULL = 柚子现在选的). Its 知识库 stays session_libraries + knowledge.
-- side_templates: the same, plus libraries (JSON list of kb_libraries ids; ones gone are skipped) and icon.
-- schedules.target: the 子对话 its result goes into (NULL = the main conversation; deleting it falls back there).
-- kb_libraries.fixed: 'inbox' = the Inbox (made here; never renamed or deleted).
-- kb_sources (rebuilt for kind 'file'): a stored copy of a file (artifact_id) — an attachment, or one added to the Inbox;
--   name = a name I gave a copy (NULL: its file's). Attachments sent so far (main, temp and 子对话 that aren't 私密)
--   go into the Inbox; web pages among them as kind 'web'.
ALTER TABLE sessions ADD COLUMN persona INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN memo_read INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN memo_write INTEGER NOT NULL DEFAULT 0;
ALTER TABLE sessions ADD COLUMN tool_groups TEXT NOT NULL DEFAULT '[]';
ALTER TABLE sessions ADD COLUMN profile TEXT;
-- a 子对话's 知识库 is the libraries it chose (its switch on while it has some): 「on, none chosen」 (= every library) gets
-- them all; 「off」 lets go of what it had chosen.
INSERT INTO session_libraries (session_id, library_id)
  SELECT s.id, l.id FROM sessions s, kb_libraries l
   WHERE s.kind = 'side' AND s.knowledge AND NOT EXISTS (SELECT 1 FROM session_libraries x WHERE x.session_id = s.id);
DELETE FROM session_libraries WHERE session_id IN (SELECT id FROM sessions WHERE kind = 'side' AND NOT knowledge);
UPDATE sessions SET knowledge = 0 WHERE kind = 'side' AND knowledge AND NOT EXISTS (SELECT 1 FROM session_libraries x WHERE x.session_id = sessions.id);

ALTER TABLE side_templates ADD COLUMN icon TEXT;
ALTER TABLE side_templates ADD COLUMN persona INTEGER NOT NULL DEFAULT 0;
ALTER TABLE side_templates ADD COLUMN memo_read INTEGER NOT NULL DEFAULT 0;
ALTER TABLE side_templates ADD COLUMN memo_write INTEGER NOT NULL DEFAULT 0;
ALTER TABLE side_templates ADD COLUMN tool_groups TEXT NOT NULL DEFAULT '[]';
ALTER TABLE side_templates ADD COLUMN libraries TEXT NOT NULL DEFAULT '[]';
ALTER TABLE side_templates ADD COLUMN profile TEXT;

ALTER TABLE schedules ADD COLUMN target INTEGER REFERENCES sessions(id) ON DELETE SET NULL;

ALTER TABLE kb_libraries ADD COLUMN fixed TEXT;
UPDATE kb_libraries SET name = name || '（原）' WHERE name = 'Inbox';
INSERT INTO kb_libraries (name, sort_order, fixed) VALUES ('Inbox', (SELECT coalesce(min(sort_order), 0) - 1 FROM kb_libraries), 'inbox');

CREATE TABLE kb_sources_new (
  id          INTEGER PRIMARY KEY,
  library_id  INTEGER NOT NULL REFERENCES kb_libraries(id) ON DELETE CASCADE,
  kind        TEXT NOT NULL CHECK (kind IN ('folder', 'web', 'file')),
  path        TEXT,
  artifact_id INTEGER REFERENCES artifacts(id),
  cloud       INTEGER NOT NULL DEFAULT 1,
  sort_order  INTEGER NOT NULL DEFAULT 0,
  created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  name        TEXT
) STRICT;
INSERT INTO kb_sources_new (id, library_id, kind, path, artifact_id, cloud, sort_order, created_at)
  SELECT id, library_id, kind, path, artifact_id, cloud, sort_order, created_at FROM kb_sources;
DROP TABLE kb_sources;
ALTER TABLE kb_sources_new RENAME TO kb_sources;
CREATE INDEX kb_sources_by_library ON kb_sources(library_id, sort_order);
CREATE INDEX kb_sources_by_artifact ON kb_sources(artifact_id);

INSERT INTO kb_sources (library_id, kind, artifact_id, sort_order, created_at)
  SELECT (SELECT id FROM kb_libraries WHERE fixed = 'inbox'),
         CASE WHEN a.source_url IS NULL THEN 'file' ELSE 'web' END,
         a.id,
         row_number() OVER (ORDER BY first.at, a.id) - 1,
         first.at
    FROM artifacts a
    JOIN (SELECT ma.artifact_id AS id, min(m.created_at) AS at
            FROM message_attachments ma
            JOIN messages m ON m.id = ma.message_id
            JOIN sessions s ON s.id = m.session_id
           WHERE s.kind IN ('main', 'temp') OR (s.kind = 'side' AND NOT s.private)
           GROUP BY ma.artifact_id) first ON first.id = a.id
   WHERE a.deleted_at IS NULL;
