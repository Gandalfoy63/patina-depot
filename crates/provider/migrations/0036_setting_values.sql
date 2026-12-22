-- Settings the owner saves in the admin page. They win over the environment.
-- Secrets are encrypted with the key in <data>/settings.key (AES-256-GCM-SIV,
-- a random nonce per value, the name as associated data), never in plain text.
CREATE TABLE setting_values (
    -- 'saved': what the page shows. 'working': what the Depot last started
    -- with, used when the saved values break a start.
    stage TEXT NOT NULL CHECK (stage IN ('saved', 'working')),
    name TEXT NOT NULL,
    plain_value TEXT,
    nonce BLOB,
    sealed_value BLOB,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (stage, name),
    CHECK ((plain_value IS NULL) <> (sealed_value IS NULL)),
    CHECK ((nonce IS NULL) = (sealed_value IS NULL))
);
