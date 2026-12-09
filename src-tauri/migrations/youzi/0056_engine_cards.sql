-- youzi.db v56 (v2.1.0): Excel 工具箱 by the installed engine's write tools (agent-engine 1.2.0). Such a card is a list of
-- steps, each one call of a write tool (its name and arguments, `file` left out), replayed from the original file when
-- written (a new workbook: from nothing). file_edit_items.step: the step an item came from (NULL: the other cards and
-- the older Excel ones, whose payload is excel.rs's `Op`); its payload is then the engine's item (op, index, follow,
-- kind, sheet, at, status, notes) as JSON.
CREATE TABLE file_edit_steps (
  run_id INTEGER NOT NULL REFERENCES file_edits(run_id) ON DELETE CASCADE,
  step   INTEGER NOT NULL,
  tool   TEXT NOT NULL,
  args   TEXT NOT NULL,
  PRIMARY KEY (run_id, step)
) STRICT;
ALTER TABLE file_edit_items ADD COLUMN step INTEGER;
-- artifacts.old_table: a table copy cut into segments the old way (rows counted from the first data row, a big one
-- pointing at the gone pomelo_table); files.rs `renew` cuts it again from the copy before it is next read.
ALTER TABLE artifacts ADD COLUMN old_table INTEGER NOT NULL DEFAULT 0;
UPDATE artifacts SET old_table = 1 WHERE media_type IN ('text/csv', 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet', 'application/vnd.ms-excel', 'application/vnd.oasis.opendocument.spreadsheet');
