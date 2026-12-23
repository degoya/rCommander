-- The access of a secret source that answers on an address only the person knows (RC-130-11):
-- a vault that lends secrets, in the person's network.
--
-- `secret_source_access` is one such source, a plugin with `net_http = { entered = true }`: the
-- address the person entered, when they approved it (NULL: not approved, so the source reaches
-- nothing) and the public key the plugin was signed with then - a package signed by another key
-- is another plugin, whatever id it carries. The connections name the source as `plugin:<id>`
-- (`secret_sources`), so there is one address per plugin.
--
-- `secret_source_access_secrets` holds the values of the plugin's `secrets` slots, the access to
-- that address: each `value_enc` an rc-vault ciphertext with
-- "secret_source_access_secrets/value_enc/<id>" as associated data, listed in
-- `rc_db::SECRET_COLUMNS`. The plugin never reads one; the host puts it into a request to the
-- approved address in place of a `{{secret:<slot>}}` marker. A changed address or key drops them
-- with the approval, a removed plugin takes its row along.
CREATE TABLE secret_source_access (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    plugin_id   TEXT NOT NULL UNIQUE CHECK (length(plugin_id) = 36),
    plugin_key  TEXT NOT NULL CHECK (length(plugin_key) BETWEEN 1 AND 256),
    address     TEXT NOT NULL CHECK (length(address) BETWEEN 1 AND 2048),
    approved_at TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE secret_source_access_secrets (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    access_id  INTEGER NOT NULL REFERENCES secret_source_access (id) ON DELETE CASCADE,
    slot       TEXT NOT NULL CHECK (length(slot) BETWEEN 1 AND 32),
    value_enc  BLOB NOT NULL,
    updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

-- A slot once per source.
CREATE UNIQUE INDEX secret_source_access_secrets_slot
    ON secret_source_access_secrets (access_id, slot);

CREATE TRIGGER secret_source_access_plugin_removed AFTER DELETE ON plugins
BEGIN
    DELETE FROM secret_source_access WHERE plugin_id = OLD.id;
END;
