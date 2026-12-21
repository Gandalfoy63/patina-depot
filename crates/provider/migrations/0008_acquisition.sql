-- Searching and downloading approved requests (Prowlarr or Torznab, then
-- qBittorrent). Download links are never stored: they can carry keys.
ALTER TABLE requests ADD COLUMN acquisition_note TEXT;
ALTER TABLE requests ADD COLUMN searched_at INTEGER;
ALTER TABLE requests ADD COLUMN grabbed_at INTEGER;
-- Where the download was imported, until that game is ready.
ALTER TABLE requests ADD COLUMN imported_folder TEXT;

-- The releases the last search found, with the verdict on each.
CREATE TABLE request_releases (
    id INTEGER PRIMARY KEY,
    request_id INTEGER NOT NULL REFERENCES requests (id) ON DELETE CASCADE,
    guid TEXT NOT NULL,
    title TEXT NOT NULL,
    source TEXT NOT NULL,
    size_bytes INTEGER,
    seeders INTEGER,
    published_at INTEGER,
    score INTEGER NOT NULL,
    -- JSON array of ReleaseRejection.
    rejections TEXT NOT NULL DEFAULT '[]',
    is_grabbed INTEGER NOT NULL DEFAULT 0,
    found_at INTEGER NOT NULL,
    UNIQUE (request_id, guid)
);
CREATE INDEX request_releases_request ON request_releases (request_id, score DESC);

-- Releases that failed for a request and are not tried again.
CREATE TABLE release_blocklist (
    request_id INTEGER NOT NULL REFERENCES requests (id) ON DELETE CASCADE,
    guid TEXT NOT NULL,
    title TEXT NOT NULL,
    blocked_at INTEGER NOT NULL,
    PRIMARY KEY (request_id, guid)
);
