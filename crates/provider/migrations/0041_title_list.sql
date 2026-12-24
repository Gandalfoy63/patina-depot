-- What was released for Switch games: the newest version of every update and
-- DLC, from a public list. It says nothing about the library.
CREATE TABLE title_list (
    title_id TEXT PRIMARY KEY NOT NULL,
    -- The game an update or DLC belongs to; its own id for a game.
    base_id TEXT NOT NULL,
    -- base, update or dlc.
    part TEXT NOT NULL,
    version INTEGER NOT NULL,
    released TEXT,
    name TEXT
);
CREATE INDEX title_list_base ON title_list (base_id);

-- One row once a list was fetched.
CREATE TABLE title_list_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    -- The ETags of the files, as a JSON object.
    etags TEXT NOT NULL,
    checked_at INTEGER NOT NULL
);
