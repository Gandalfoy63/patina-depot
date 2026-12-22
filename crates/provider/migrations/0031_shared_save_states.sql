-- Save states a person sent to a friend (section 8.16). The file is kept
-- at <data>/save-states/<id>.state until the sender or the recipient
-- removes it. Counted in the sender's shared upload allowance.
CREATE TABLE shared_save_states (
    id INTEGER PRIMARY KEY NOT NULL,
    sender_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    recipient_id INTEGER NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    game_key TEXT NOT NULL,
    title TEXT NOT NULL,
    rom_crc32 TEXT NOT NULL,
    emulator_id TEXT NOT NULL,
    emulator_version TEXT NOT NULL,
    note TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    blake3 TEXT NOT NULL,
    created_at INTEGER NOT NULL
);

CREATE INDEX shared_save_states_by_recipient ON shared_save_states (recipient_id, created_at);
CREATE INDEX shared_save_states_by_sender ON shared_save_states (sender_id, created_at);
