-- Launchers sharing installed builds on their local network.
CREATE TABLE lan_peers (
    key_id INTEGER PRIMARY KEY REFERENCES client_keys (id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    -- JSON list of private addresses.
    addresses TEXT NOT NULL,
    port INTEGER NOT NULL,
    fingerprint TEXT NOT NULL,
    scope TEXT NOT NULL CHECK (scope IN ('own_devices', 'depot_people')),
    updated_at INTEGER NOT NULL
);

CREATE TABLE lan_peer_builds (
    key_id INTEGER NOT NULL REFERENCES lan_peers (key_id) ON DELETE CASCADE,
    build_id TEXT NOT NULL,
    PRIMARY KEY (key_id, build_id)
);

CREATE INDEX lan_peer_builds_by_build ON lan_peer_builds (build_id);

-- One downloader may fetch one build from one peer until it expires. Only
-- the SHA-256 of the ticket is stored.
CREATE TABLE lan_tickets (
    ticket_hash TEXT PRIMARY KEY NOT NULL,
    requester_key_id INTEGER NOT NULL REFERENCES client_keys (id) ON DELETE CASCADE,
    peer_key_id INTEGER NOT NULL REFERENCES client_keys (id) ON DELETE CASCADE,
    build_id TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
