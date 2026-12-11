-- 柚子 v58 (Pomelo 2.1.1): no local language models any more. Profiles on one (`"model": "local:<key>"`) go; a list
-- left empty goes too (the recommended profiles are seeded again on the next read). A choice that named a removed
-- profile reads as 柚子现在选的, as a deleted one always has. The last local model picked (`model.last_local`) goes.
-- Runs and bills keep the `local:<key>` they were made with.
UPDATE preferences SET value = (
    SELECT coalesce(json_group_array(json(p.value)), '[]') FROM json_each(preferences.value) AS p
    WHERE coalesce(json_extract(p.value, '$.model'), '') NOT LIKE 'local:%'
  )
  WHERE key = 'ai.profiles' AND json_valid(value) AND json_type(value) = 'array';
DELETE FROM preferences WHERE key = 'ai.profiles' AND json_valid(value) AND json_array_length(value) = 0;
DELETE FROM preferences WHERE key = 'model.last_local';
