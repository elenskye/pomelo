-- 柚子 v47 (Pomelo 1.2.6): v46 reset Translator's and Pub2MD's model choices at the top of their preference, but
-- they live under `settings`: the old model codes stayed there (Rust already read them as 柚子现在选的 / 不用, the
-- pages showed 已删除). Same reset where they really are (a profile picked since stays); the stray top-level keys go.
UPDATE preferences SET value = json_remove(value, '$.model') WHERE key = 'assistant.translate' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.settings.model', json('null'))
  WHERE key = 'assistant.translate' AND json_valid(value) AND json_type(value, '$.settings.model') = 'text' AND json_extract(value, '$.settings.model') NOT LIKE 'profile:%';
UPDATE preferences SET value = json_remove(value, '$.worker', '$.supervisor', '$.backup') WHERE key = 'assistant.pub2md' AND json_valid(value);
UPDATE preferences SET value = json_set(value, '$.settings.worker', json('null'))
  WHERE key = 'assistant.pub2md' AND json_valid(value) AND json_type(value, '$.settings.worker') = 'text' AND json_extract(value, '$.settings.worker') NOT LIKE 'profile:%';
UPDATE preferences SET value = json_set(value, '$.settings.supervisor', json('null'))
  WHERE key = 'assistant.pub2md' AND json_valid(value) AND json_type(value, '$.settings.supervisor') = 'text' AND json_extract(value, '$.settings.supervisor') NOT LIKE 'profile:%';
UPDATE preferences SET value = json_set(value, '$.settings.backup', '')
  WHERE key = 'assistant.pub2md' AND json_valid(value) AND json_type(value, '$.settings.backup') = 'text' AND json_extract(value, '$.settings.backup') NOT LIKE 'profile:%';
