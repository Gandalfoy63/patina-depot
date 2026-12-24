-- What describes each game: found at outside services, or typed by the
-- owner. One row per game that was looked up or edited.
CREATE TABLE game_metadata (
    family_id TEXT PRIMARY KEY NOT NULL,
    -- What was looked up: another title or platform is looked up again.
    title TEXT NOT NULL,
    platform TEXT NOT NULL,
    -- waiting, recognised, unrecognised or failed.
    state TEXT NOT NULL,
    -- Set when the owner chose: the match below, or none when it is NULL.
    is_chosen INTEGER NOT NULL DEFAULT 0,
    chosen_service TEXT,
    chosen_id INTEGER,
    chosen_title TEXT,
    -- Goes up with every choice, so a lookup that began before one never
    -- writes over it.
    revision INTEGER NOT NULL DEFAULT 0,
    -- GameDetails as JSON.
    found TEXT,
    -- MetadataMatch[] as JSON.
    matches TEXT NOT NULL DEFAULT '[]',
    -- OwnGameDetails as JSON. No lookup ever writes it.
    own TEXT,
    -- The services asked: a new one is a reason to ask again.
    services TEXT NOT NULL DEFAULT '',
    -- Lookups in a row that a service did not answer.
    attempts INTEGER NOT NULL DEFAULT 0,
    looked_up_at INTEGER,
    -- NULL: not looked up again by itself.
    next_try_at INTEGER
);
