CREATE TABLE note (
  id TEXT PRIMARY KEY,
  created_at TEXT NOT NULL,       -- UTC, ISO 8601
  app TEXT NOT NULL,
  app_version TEXT,
  screen TEXT NOT NULL,
  view TEXT NOT NULL,
  subject TEXT,                   -- the record that the view showed
  overlay TEXT,
  text TEXT NOT NULL,             -- what the reviewer wrote
  target TEXT,                    -- the ID of the control or region under the pin
  target_kind TEXT,
  target_label TEXT,
  target_text TEXT,               -- what the target showed
  resolved_at TEXT,
  resolution TEXT,                -- what was done about it
  screen_text TEXT,               -- all text on screen
  place TEXT NOT NULL,            -- JSON: the pin, the window size, the scroll offsets and the theme
  state TEXT,                     -- JSON: what the shell and the app report about themselves
  actions TEXT,                   -- JSON: the last keys and clicks, without typed text
  picture_at TEXT,
  picture BLOB                    -- PNG of the window before the review bar opened. Last, because
                                  -- SQLite reads through it to reach a later column.
) STRICT;
CREATE INDEX note_open ON note (app, screen) WHERE resolved_at IS NULL;
PRAGMA user_version = 1;
