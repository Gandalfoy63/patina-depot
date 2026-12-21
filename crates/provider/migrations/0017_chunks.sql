-- Content-defined chunks of large game files, for delta updates. A row is
-- used only while `blake3` matches the file's current hash.
CREATE TABLE file_chunks (
    game_id TEXT NOT NULL REFERENCES games (id) ON DELETE CASCADE,
    path TEXT NOT NULL,
    blake3 TEXT NOT NULL,
    -- 36 bytes per chunk: length (u32 little endian) and BLAKE3.
    chunks BLOB NOT NULL,
    PRIMARY KEY (game_id, path)
);
