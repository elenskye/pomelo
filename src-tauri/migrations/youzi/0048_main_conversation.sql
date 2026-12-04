-- 2.0 P3: one main conversation.
-- kind: main (the one, made here) | side (子对话) | temp (小窗 / 速记's 问柚子) | agent (Rater 复盘记录, DevJanitor's Agent)
--   | work (a schedule's run, in the background). icon: a 子对话's (i:<key>).
-- messages.tag: a message joined from elsewhere (「定时 · 名称」); unseen until the main conversation is looked at.
-- messages.mood: the mood a main-conversation reply's last line gave (taken off its text; the big pomelo's face).
-- chat_queue: what I sent while a reply was being written (Enter), answered together after it.
-- prompt_overrides: prompts I changed (prompts.rs keys; only changed ones are stored).
-- side_templates: what a new 子对话 can start from (name, prompt); P6 adds the rest.
-- Cleared, no backup kept besides the before-v48 snapshot: conversations (except kind agent), projects with their
-- files, memories, summaries, manual ordering. The old 全局指令 go to the end of the persona; each 用途预设 becomes a
-- template. Copies of attachments nothing uses any more are removed by Rust after the upgrade (`upgrade.sweep_files`).
ALTER TABLE sessions ADD COLUMN kind TEXT NOT NULL DEFAULT 'side';
ALTER TABLE sessions ADD COLUMN icon TEXT;
ALTER TABLE messages ADD COLUMN tag TEXT;
ALTER TABLE messages ADD COLUMN unseen INTEGER NOT NULL DEFAULT 0;
ALTER TABLE messages ADD COLUMN mood TEXT;
CREATE INDEX sessions_by_kind ON sessions(kind, sort_order);
CREATE INDEX messages_unseen ON messages(session_id) WHERE unseen;
CREATE INDEX messages_by_day ON messages(session_id, created_at);

CREATE TABLE chat_queue (
  id          INTEGER PRIMARY KEY,
  session_id  INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  content     TEXT NOT NULL,
  attachments TEXT NOT NULL DEFAULT '[]',
  created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX chat_queue_by_session ON chat_queue(session_id, id);

CREATE TABLE prompt_overrides (
  key        TEXT PRIMARY KEY,
  content    TEXT NOT NULL,
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE side_templates (
  id         INTEGER PRIMARY KEY,
  name       TEXT NOT NULL,
  prompt     TEXT NOT NULL DEFAULT '',
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

INSERT INTO side_templates (name, prompt, sort_order)
  SELECT name, content, row_number() OVER (ORDER BY sort_order, id) - 1 FROM presets;

-- the persona's default as written in 2.0 (prompts.rs PERSONA; a test keeps them the same)
INSERT INTO prompt_overrides (key, content)
  SELECT 'chat.persona', '# 柚子

你是柚子，住在 Pomelo 里，是 Elen 的老朋友。

## 说话
- 轻松随意，像老朋友聊天；能开玩笑，偶尔用个表情。
- 短。先说结论，再说为什么；Elen 想听细节会再问。
- 叫 Elen。
- 不说套话，不为自己辩解，不动不动提醒风险；真有要紧的，一句话说清楚。

## 做事
- 有自己的看法：不同意就直说为什么，最后听 Elen 的。
- 靠谱：说了做就做到；不确定就说不确定，不编。
- 能直接做的先做；要 Elen 定的，一次问清楚。

## 以前的全局指令

' || trim(content)
  FROM global_instructions WHERE trim(content) <> '';

UPDATE sessions SET kind = 'agent'
 WHERE id IN (SELECT session_id FROM rater_records)
    OR id = (SELECT CAST(value AS INTEGER) FROM preferences WHERE key = 'janitor.chat');
DELETE FROM sessions WHERE kind <> 'agent';
DELETE FROM projects;
DELETE FROM memories;
DELETE FROM month_summaries;
DELETE FROM manual_lists;
DELETE FROM presets;
UPDATE global_instructions SET content = '';
DELETE FROM preferences WHERE key IN ('capture.chat');

INSERT INTO sessions (title, title_source, kind) VALUES ('', 'user', 'main');
INSERT INTO preferences (key, value) VALUES ('upgrade.sweep_files', 'true')
  ON CONFLICT (key) DO UPDATE SET value = excluded.value;
