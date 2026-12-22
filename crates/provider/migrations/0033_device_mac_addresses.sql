-- Network adapters a launcher reports, a JSON array of `aa:bb:cc:dd:ee:ff`,
-- so the Depot can wake that PC for its owner (PATINA_DEPOT_WAKE_ON_LAN).
ALTER TABLE device_reports ADD COLUMN mac_addresses TEXT NOT NULL DEFAULT '[]';
