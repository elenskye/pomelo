-- 柚子 v46 (Pomelo 1.2.5): 模型预设 and the monthly bill.
-- bill: one row per cloud call (bill.rs): what its API said it used, and what that cost when it was made
-- (cost in the service's currency, NULL when the model had no price; usd at the rate of the time).
CREATE TABLE bill (
  id         INTEGER PRIMARY KEY,
  at         TEXT NOT NULL,
  service    TEXT NOT NULL,
  model      TEXT NOT NULL,
  model_name TEXT NOT NULL,
  profile    TEXT NOT NULL DEFAULT '',
  prompt     INTEGER NOT NULL DEFAULT 0,
  completion INTEGER NOT NULL DEFAULT 0,
  cached     INTEGER NOT NULL DEFAULT 0,
  written    INTEGER NOT NULL DEFAULT 0,
  currency   TEXT NOT NULL,
  cost       REAL,
  usd        REAL NOT NULL DEFAULT 0,
  estimated  INTEGER NOT NULL DEFAULT 0,
  mock       INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX bill_at ON bill (at);

-- The old model list (OpenRouter's too) goes; the recommended models and profiles are seeded on the next read
-- (cloud.rs, profiles.rs). Every choice of a model starts over as a profile (the user's choice of 2026-12-01):
-- 柚子现在选的 is Flash Max; where the writing matters, Sonnet 写作; Importer, Seeker and Rater (which need one of
-- their own) Flash Max; the rest follow 柚子现在选的. Their own 思考 and 思考强度 are no longer read.
DELETE FROM preferences WHERE key IN ('cloud.models', 'ai.profiles', 'assist.model', 'assist.level', 'brief.model', 'brief.thinking', 'brief.effort');
INSERT OR REPLACE INTO preferences (key, value) VALUES ('model.selection', '"profile:flash-max"'), ('assist.write', '"profile:sonnet-write"');
UPDATE schedules SET model = CASE WHEN builtin = 'yearly' THEN 'profile:sonnet-write' END;
UPDATE preferences SET value = json_set(value, '$.model', json('null')) WHERE key = 'assistant.translate' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.worker', json('null'), '$.supervisor', json('null'), '$.backup', '') WHERE key = 'assistant.pub2md' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.model', 'profile:flash-max') WHERE key = 'assistant.importer' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.agent', json('{}')) WHERE key = 'assistant.janitor' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.model', 'profile:flash-max', '$.features', json('{"polish":{"model":"profile:sonnet-write"}}')) WHERE key = 'rater.options' AND json_valid(value);
UPDATE seeker_settings SET options = json_set(options, '$.model', 'profile:flash-max', '$.features',
  json('{"summary":{"model":"profile:sonnet-write"},"polish":{"model":"profile:sonnet-write"},"material":{"model":"profile:sonnet-write"}}'))
  WHERE json_valid(options);
