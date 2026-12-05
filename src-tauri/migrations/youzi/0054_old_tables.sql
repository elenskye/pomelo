-- 2.0: what 1.3's projects, old memories, 全局指令, manual lists, 压缩摘要 and per-conversation settings left behind,
-- read and written by nothing any more. 48 emptied most of it (the 全局指令 went into the persona); a Rater record's or
-- DevJanitor's conversation (kind agent, kept by 48) may still have a 压缩摘要, no longer read.
-- Children before their parents (foreign keys are on). projects and presets stay: sessions.project_id / preset_id point
-- at them, and dropping a parent a kept table points at would make every later write to sessions fail.
DROP TABLE message_project_files;
DROP TABLE project_file_versions;
DROP TABLE project_files;
DROP TABLE project_libraries;
DROP TABLE memory_projects;
DROP TABLE memories;
DROP TABLE global_instructions;
DROP TABLE manual_lists;
DROP TABLE context_summaries;

DROP INDEX sessions_by_project;
ALTER TABLE sessions DROP COLUMN pinned_at;
ALTER TABLE sessions DROP COLUMN archived_at;
ALTER TABLE sessions DROP COLUMN memory_disabled;
ALTER TABLE sessions DROP COLUMN unseen;
ALTER TABLE sessions DROP COLUMN thinking;
ALTER TABLE sessions DROP COLUMN effort;
ALTER TABLE schedules DROP COLUMN thinking;
ALTER TABLE schedules DROP COLUMN effort;

DELETE FROM preferences WHERE key IN ('memory.enabled', 'ui.archive_open', 'ui.collapsed_projects', 'ui.folded_lists');
DELETE FROM prompt_overrides WHERE key = 'tidy.summary';
