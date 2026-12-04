-- 2.0 P5: the 记忆本 (memo.rs). Groups are mine (柚子 only files into them); a memo is one thing, 80 characters at
-- most, in a group and a layer: pinned (常驻, sent whole with every sentence of the main conversation) or archive (档案,
-- found per sentence). Every change keeps a history row (what it was, what it became, who: youzi | me | tidy, the reply
-- that did it, the tidy it was part of). memo_uses (when a pinned memo last matched a sentence) is
-- bookkeeping, never undone. The old memories table (cleared by 48) is no longer read.
CREATE TABLE memo_groups (
  id         INTEGER PRIMARY KEY,
  name       TEXT NOT NULL,
  position   INTEGER NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
INSERT INTO memo_groups (name, position) VALUES ('关于我', 1), ('正在进行', 2), ('偏好和口味', 3), ('相处方式', 4), ('人和关系', 5), ('定下的事', 6);

CREATE TABLE memos (
  -- AUTOINCREMENT: an id is never reused (history keeps a gone memo's id)
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  group_id   INTEGER NOT NULL REFERENCES memo_groups(id),
  content    TEXT NOT NULL,
  layer      TEXT NOT NULL DEFAULT 'pinned' CHECK (layer IN ('pinned', 'archive')),
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX memos_group ON memos(group_id);

CREATE TABLE memo_tidies (
  id         INTEGER PRIMARY KEY,
  -- full (常驻 over 80) | asked (I said so, in the 手册 or the main conversation)
  reason     TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE memo_history (
  id         INTEGER PRIMARY KEY,
  -- no foreign key: a deleted or merged-away memo keeps its history
  memo_id    INTEGER NOT NULL,
  action     TEXT NOT NULL CHECK (action IN ('add', 'edit', 'merge', 'archive', 'pin', 'group', 'delete')),
  before     TEXT,
  after      TEXT,
  by         TEXT NOT NULL CHECK (by IN ('youzi', 'me', 'tidy')),
  message_id INTEGER,
  tidy_id    INTEGER REFERENCES memo_tidies(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;
CREATE INDEX memo_history_memo ON memo_history(memo_id);

CREATE TABLE memo_uses (
  memo_id   INTEGER PRIMARY KEY,
  last_used TEXT NOT NULL,
  uses      INTEGER NOT NULL DEFAULT 0
) STRICT;
