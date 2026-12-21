-- Download allowances per key, counted over a rolling window from `downloads`.
ALTER TABLE client_keys ADD COLUMN quota_bytes INTEGER;
ALTER TABLE client_keys ADD COLUMN quota_period TEXT CHECK (quota_period IN ('day', 'month'));

CREATE INDEX downloads_key ON downloads (key_id, requested_at);
