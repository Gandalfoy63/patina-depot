-- Answers from IGDB, SteamGridDB, Steam, RetroAchievements and mod.io, as
-- they came. The key is a hash of the request, so many launchers asking the
-- same thing cost one request and no account id sits in a column.
CREATE TABLE source_answers (
    cache_key TEXT PRIMARY KEY NOT NULL,
    body TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE INDEX source_answers_expiry ON source_answers (expires_at);
