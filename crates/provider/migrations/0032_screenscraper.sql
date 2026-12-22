-- ScreenScraper answers, kept so one game file costs one request.
-- A NULL title records that ScreenScraper does not know the file.
CREATE TABLE screenscraper_games (
    id INTEGER PRIMARY KEY,
    system_id INTEGER NOT NULL,
    rom_crc32 TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    title TEXT,
    fetched_at INTEGER NOT NULL,
    UNIQUE (system_id, rom_crc32, size_bytes)
);

-- Media of a known game. `url` never holds account values: they are
-- removed before it is stored and added again for each download.
CREATE TABLE screenscraper_media (
    id INTEGER PRIMARY KEY,
    game_row_id INTEGER NOT NULL REFERENCES screenscraper_games (id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    region TEXT NOT NULL,
    format TEXT NOT NULL,
    url TEXT NOT NULL,
    -- Set once the Depot holds the file.
    blake3 TEXT,
    UNIQUE (game_row_id, kind, region)
);
