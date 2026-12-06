-- A connection's one-time code from a password manager (RC-060-08, the licensed path): a
-- reference of kind `totp_seed` in `secret_sources` (migration 0017). The source hands out the
-- current code (the plugin field `totp`, RC-100-33); the seed stays in the manager and never
-- reaches rCommander. The kind keeps the name of the vault's slot (`totp_seed_enc`, migration
-- 0025), which the reference stands in for. Only a plugin source holds one: the Windows
-- credential manager keeps a fixed value, no code, so `wincred` is refused for this kind.
--
-- SQLite cannot change a CHECK in place, so the table is rebuilt with the same columns, keys and
-- rows; nothing refers to it.
CREATE TABLE secret_sources_new (
    connection_id INTEGER NOT NULL REFERENCES connections (id) ON DELETE CASCADE,
    kind          TEXT NOT NULL CHECK (kind IN ('password', 'key', 'passphrase', 'totp_seed')),
    source        TEXT NOT NULL
                  CHECK (source = 'wincred' OR (source GLOB 'plugin:*' AND length(source) = 43)),
    entry_id      TEXT NOT NULL CHECK (length(entry_id) BETWEEN 1 AND 256),
    entry_label   TEXT NOT NULL CHECK (length(entry_label) <= 512),
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    PRIMARY KEY (connection_id, kind),
    CHECK (kind <> 'totp_seed' OR source <> 'wincred')
) STRICT;

INSERT INTO secret_sources_new (connection_id, kind, source, entry_id, entry_label, updated_at)
    SELECT connection_id, kind, source, entry_id, entry_label, updated_at FROM secret_sources;

DROP TABLE secret_sources;

ALTER TABLE secret_sources_new RENAME TO secret_sources;
