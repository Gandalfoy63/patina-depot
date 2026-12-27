-- A launcher asks once per file, and a game can hold tens of thousands: what
-- runs for each file must not read every row of the game or of the key.

-- Whether a game still has unchecked files, without reading all its files.
DROP INDEX game_files_unhashed;
CREATE INDEX game_files_unhashed_by_game ON game_files (game_id) WHERE blake3 IS NULL;

-- A game's size and file count from the index alone.
CREATE INDEX game_files_sizes ON game_files (game_id, size_bytes);

-- What a key downloaded in its allowance's window, from the index alone.
DROP INDEX downloads_key;
CREATE INDEX downloads_key ON downloads (key_id, requested_at, bytes);
