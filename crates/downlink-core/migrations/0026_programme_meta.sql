-- Guide metadata that not every source carries in its main guide call: categories, content
-- rating, and the repeat / last-chance flags. Kept apart from `programme` so a windowed guide
-- refresh (Dispatcharr's grid has none of these) never wipes what a richer feed filled in; reads
-- LEFT JOIN it on the programme key and end time.
CREATE TABLE programme_meta (
  channel_id INTEGER NOT NULL REFERENCES channel(id) ON DELETE CASCADE,
  start_utc  INTEGER NOT NULL,
  end_utc    INTEGER NOT NULL,
  -- Raw category strings, unit-separator (U+001F) joined, deduplicated, at most 8. NULL when none.
  categories TEXT,
  rating     TEXT,
  -- REPEAT / LAST_CHANCE bits of `source::flags`.
  flags      INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (channel_id, start_utc)
) WITHOUT ROWID;
CREATE INDEX programme_meta_end_idx ON programme_meta (end_utc);
