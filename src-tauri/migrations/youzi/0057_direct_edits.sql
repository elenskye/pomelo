-- youzi.db v57 (v2.1.0 P6, 2026-12-10 站主定): 柚子 changes a file that isn't open itself, with 一键撤销 (Pith's way).
-- file_edits.direct: written by 柚子 at the reply's end without a click (1), or a card that waits for a click (0: one
-- from before, one held for `held`, one whose writing failed). held: why it waits — open (Word / Excel / LibreOffice
-- has it open), protected (janitor/rules.rs's places), dev (mock mode, outside its own folders), big. after_sha256:
-- the file's sha256 right after Pomelo wrote it (撤销 asks first when it no longer matches). snapshot: the copy of the
-- file from before this reply wrote it, under the data folder's youzi-undo/ (kept 30 days; never in backups, exports
-- or ⌘Z). undone_at: when 撤销 put it back (state 'undone'). Older cards keep NULLs: shown as before, no 撤销.
ALTER TABLE file_edits ADD COLUMN direct INTEGER NOT NULL DEFAULT 0;
ALTER TABLE file_edits ADD COLUMN held TEXT;
ALTER TABLE file_edits ADD COLUMN after_sha256 TEXT;
ALTER TABLE file_edits ADD COLUMN snapshot TEXT;
ALTER TABLE file_edits ADD COLUMN undone_at TEXT;
