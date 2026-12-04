-- 2.0 P4: the main conversation in segments (tidy.rs), their summaries folded by week and month, and what each reply
-- recalled (recall.rs). Segments cover message ids first_id..=last_id of one session (the main conversation has no
-- versions, so ids run in order). state: open (still growing) | closed (waiting for its summary) | done.
-- Chunks and their vectors are derived and live in search.db (talk_chunks).
CREATE TABLE talk_digests (
  id         INTEGER PRIMARY KEY,
  session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  level      TEXT NOT NULL CHECK (level IN ('week', 'month')),
  -- week: its Monday (YYYY-MM-DD, local); month: YYYY-MM
  period     TEXT NOT NULL,
  content    TEXT NOT NULL,
  -- a week folded into its month
  month_id   INTEGER REFERENCES talk_digests(id) ON DELETE SET NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  UNIQUE (session_id, level, period)
) STRICT;

CREATE TABLE talk_segments (
  id         INTEGER PRIMARY KEY,
  session_id INTEGER NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
  first_id   INTEGER NOT NULL,
  last_id    INTEGER NOT NULL,
  started_at TEXT NOT NULL,
  ended_at   TEXT NOT NULL,
  state      TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'closed', 'done')),
  topic      TEXT NOT NULL DEFAULT '',
  summary    TEXT NOT NULL DEFAULT '',
  -- failed summary attempts (gives up after 3; the segment then counts as done with no summary)
  tries      INTEGER NOT NULL DEFAULT 0,
  -- the week it went into
  digest_id  INTEGER REFERENCES talk_digests(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX talk_segments_by_session ON talk_segments(session_id, first_id);

CREATE TABLE run_recalls (
  run_id     INTEGER NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
  position   INTEGER NOT NULL,
  segment_id INTEGER REFERENCES talk_segments(id) ON DELETE SET NULL,
  message_id INTEGER,
  -- local day (YYYY-MM-DD) and the segment's topic, as they were
  day        TEXT NOT NULL,
  topic      TEXT NOT NULL DEFAULT '',
  text       TEXT NOT NULL,
  PRIMARY KEY (run_id, position)
) STRICT;

-- why a reply went without recalling (the services were down); shown on it
ALTER TABLE runs ADD COLUMN recall_note TEXT;
