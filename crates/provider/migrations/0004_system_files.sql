-- 'game', or the kind of system files a row holds (switch_keys,
-- switch_firmware, ps2_bios). System files are scanned, checksummed and
-- served like games, but are listed only through their own endpoints.
ALTER TABLE games ADD COLUMN kind TEXT NOT NULL DEFAULT 'game';

CREATE INDEX games_kind ON games (kind);
