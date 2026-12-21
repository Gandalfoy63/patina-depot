-- People whose launchers get the Depot's health alerts, chosen by the owner.
ALTER TABLE users ADD COLUMN receives_alerts INTEGER NOT NULL DEFAULT 0;
