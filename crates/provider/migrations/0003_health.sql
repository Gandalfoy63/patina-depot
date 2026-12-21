-- Health alerts for the owner. An alert is open until its cause is fixed;
-- at most one open alert per kind and subject.
CREATE TABLE alerts (
    id INTEGER PRIMARY KEY,
    -- disk_low, storage_unavailable, scan_failed or backup_failed.
    kind TEXT NOT NULL,
    -- What it is about, such as a storage path; '' when general.
    subject TEXT NOT NULL DEFAULT '',
    raised_at INTEGER NOT NULL,
    resolved_at INTEGER
);

CREATE UNIQUE INDEX alerts_open ON alerts (kind, subject) WHERE resolved_at IS NULL;
