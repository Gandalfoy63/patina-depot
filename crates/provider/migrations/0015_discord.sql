-- Signing in with Discord. A Discord account belongs to at most one person.
ALTER TABLE users ADD COLUMN discord_id TEXT;
ALTER TABLE users ADD COLUMN discord_name TEXT;
CREATE UNIQUE INDEX users_discord ON users (discord_id) WHERE discord_id IS NOT NULL;

-- A sign-in in progress. States and codes are stored as SHA-256 only.
CREATE TABLE discord_logins (
    state_hash TEXT PRIMARY KEY,
    -- SHA-256 of the launcher's verifier.
    challenge TEXT NOT NULL,
    label TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    -- Set by Discord's callback for a person who may sign in.
    code_hash TEXT UNIQUE,
    user_id INTEGER REFERENCES users (id) ON DELETE CASCADE,
    signed_in_at INTEGER
);

-- Discord accounts that signed in and wait for the owner.
CREATE TABLE discord_requests (
    id INTEGER PRIMARY KEY,
    discord_id TEXT NOT NULL UNIQUE,
    discord_name TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
