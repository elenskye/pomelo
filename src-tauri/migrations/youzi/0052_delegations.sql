-- 2.0 P7: what 柚子 delegated from the main conversation (delegate.rs). One row a delegation:
-- run_id = the main conversation's reply that delegated (its 委派卡 hangs there); agent = translate | pub2md | janitor | worker;
-- task, text (material text), files (JSON list of {artifact, name}: the question's files it took), target (Translator: the
-- target language; NULL = its own setting); state = queued | running | done | stopped | failed; session_id = its own
-- background conversation (kind 'work'; Worker, DevJanitor); folder = Pub2MD's document folder; progress = the card's line,
-- log = the steps (JSON list of lines); output = the conclusion in full; error; delivered = the main conversation's
-- message its conclusion joined as (NULL: not yet; 0: never, an App quit stopped it).
CREATE TABLE delegations (
  id INTEGER PRIMARY KEY,
  run_id INTEGER REFERENCES runs(id) ON DELETE SET NULL,
  agent TEXT NOT NULL,
  task TEXT NOT NULL,
  text TEXT NOT NULL DEFAULT '',
  files TEXT NOT NULL DEFAULT '[]',
  target TEXT,
  state TEXT NOT NULL DEFAULT 'queued',
  session_id INTEGER REFERENCES sessions(id) ON DELETE SET NULL,
  folder TEXT,
  progress TEXT NOT NULL DEFAULT '',
  log TEXT NOT NULL DEFAULT '[]',
  output TEXT NOT NULL DEFAULT '',
  error TEXT,
  delivered INTEGER,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
  started_at TEXT,
  ended_at TEXT
);
CREATE INDEX delegations_run ON delegations(run_id);
