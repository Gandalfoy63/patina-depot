-- The level, badges and goals each person's launcher reports (section
-- 8.14), shown on the profile with the stats. `summary` is the JSON of
-- `ProgressionSummary`, checked before it is stored.
CREATE TABLE user_progression (
    user_id INTEGER PRIMARY KEY NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    summary TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
