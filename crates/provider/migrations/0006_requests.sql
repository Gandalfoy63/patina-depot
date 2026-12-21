-- Requests: people ask the owner for a game or a system file. Several
-- people asking for the same thing follow one request.
CREATE TABLE requests (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL CHECK (kind IN ('game', 'system_file')),
    title TEXT NOT NULL,
    platform TEXT NOT NULL,
    -- The launcher's catalog key (`steam:620`), when the game came from Discover.
    catalog_key TEXT,
    system_kind TEXT,
    -- Lowercase title, or the system kind, to join a request without a catalog key.
    match_key TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'requested',
    progress REAL,
    -- The game family that answers the request, once ready.
    game_id TEXT,
    decline_reason TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX requests_status ON requests (status);
CREATE INDEX requests_match ON requests (kind, platform, match_key);
CREATE INDEX requests_catalog ON requests (catalog_key);

CREATE TABLE request_followers (
    request_id INTEGER NOT NULL REFERENCES requests (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    is_requester INTEGER NOT NULL DEFAULT 0,
    note TEXT,
    followed_at INTEGER NOT NULL,
    PRIMARY KEY (request_id, user_id)
);
CREATE INDEX request_followers_user ON request_followers (user_id);

CREATE TABLE request_events (
    id INTEGER PRIMARY KEY,
    request_id INTEGER NOT NULL REFERENCES requests (id) ON DELETE CASCADE,
    status TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX request_events_request ON request_events (request_id, at);
