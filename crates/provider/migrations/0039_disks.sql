-- Folders of the shares tree the owner lets the Depot look through for games.
CREATE TABLE import_disks (
    name TEXT PRIMARY KEY NOT NULL,
    -- Relative to the shares tree.
    path TEXT NOT NULL UNIQUE,
    mode TEXT NOT NULL DEFAULT 'move' CHECK (mode IN ('move', 'copy')),
    is_automatic INTEGER NOT NULL DEFAULT 1,
    -- A JSON list of folders relative to the disk.
    skipped_folders TEXT NOT NULL DEFAULT '[]',
    added_at INTEGER NOT NULL,
    scanned_at INTEGER,
    -- NULL: as soon as possible, on a disk that is not paused.
    next_scan_at INTEGER,
    -- Asked for by the owner, so also on a paused disk. Kept until the scan
    -- ends: a restart in the middle begins it again.
    is_scan_requested INTEGER NOT NULL DEFAULT 1,
    -- The owner pressed stop: nothing by itself before this.
    stopped_until INTEGER,
    -- Why the last scan or import could not go on: a word of DiskProblem.
    failure TEXT
);

-- The plan: what a scan found, kept while the disk is away.
CREATE TABLE disk_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    disk TEXT NOT NULL REFERENCES import_disks (name) ON DELETE CASCADE,
    -- Relative to the disk: the folder or the main file.
    path TEXT NOT NULL,
    -- How it is read: 'pc_folder', 'switch_file', 'rom'.
    form TEXT NOT NULL,
    kind TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    -- JSON: where each file is, and its place in the game's folder.
    files TEXT NOT NULL,
    -- Changes when any file does.
    shape TEXT NOT NULL,
    shape_since INTEGER NOT NULL,
    -- The shape that was read. NULL: to be read.
    read_shape TEXT,
    -- JSON of what the files say (title, platform, ids).
    reading TEXT,
    -- JSON list of what the services answered. NULL: not asked yet.
    matches TEXT,
    -- The services those answers came from. Another list asks again, and what
    -- was answered is shown until then.
    matched_by TEXT,
    -- JSON of the owner's import request.
    answer TEXT,
    is_left_by_owner INTEGER NOT NULL DEFAULT 0,
    is_requested INTEGER NOT NULL DEFAULT 0,
    goes_with TEXT,
    destination TEXT,
    same_as TEXT NOT NULL DEFAULT '[]',
    status TEXT NOT NULL CHECK (status IN ('found', 'ready', 'needs_answer', 'duplicate',
        'left_alone', 'importing', 'imported', 'failed')),
    -- The reason of 'left_alone', or the DiskProblem of 'failed'.
    reason TEXT,
    -- For searches.
    title TEXT NOT NULL,
    UNIQUE (disk, path)
);
CREATE INDEX disk_items_by_status ON disk_items (disk, status, id);

-- What a name search answered, so hundreds of files ask once per name.
CREATE TABLE disk_lookups (
    platform TEXT NOT NULL,
    title TEXT NOT NULL,
    -- Which services were asked: a new key can know more.
    services TEXT NOT NULL,
    matches TEXT NOT NULL,
    looked_up_at INTEGER NOT NULL,
    PRIMARY KEY (platform, title, services)
);

-- How many mounts lay on the way to a library folder (a full path) or a disk
-- (a path in the shares tree) when it was last known to be there. Fewer means
-- that its share is not mounted.
CREATE TABLE known_mounts (
    path TEXT PRIMARY KEY NOT NULL,
    depth INTEGER NOT NULL
);

-- Every move, written before its first file is touched: the journal a restart
-- finishes or undoes, and the history the owner reads. It outlives the disk.
CREATE TABLE disk_moves (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    disk TEXT NOT NULL,
    disk_path TEXT NOT NULL,
    item_path TEXT NOT NULL,
    title TEXT NOT NULL,
    kind TEXT NOT NULL,
    title_id TEXT,
    version TEXT,
    -- In full: the owner's folders can change later.
    destination TEXT NOT NULL,
    -- JSON of the files with their places on both sides.
    plan TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    was_copied INTEGER NOT NULL,
    state TEXT NOT NULL CHECK (state IN ('staging', 'placing', 'clearing', 'done', 'undoing', 'undone', 'failed')),
    reason TEXT,
    started_at INTEGER NOT NULL,
    finished_at INTEGER
);
CREATE INDEX disk_moves_unfinished ON disk_moves (state) WHERE state IN ('staging', 'placing', 'clearing', 'undoing');
CREATE INDEX disk_moves_by_title ON disk_moves (title_id) WHERE title_id IS NOT NULL;
