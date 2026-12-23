-- The connections of a connection plugin (RC-130-09): a server or storage only that plugin speaks
-- to, such as an S3-compatible one.
--
-- `plugin_connections` is one of them: the plugin, the public key it was signed with when the
-- person set the connection up - a package signed by another key is another plugin, whatever id it
-- carries -, the address they entered (the only one the plugin's `http` reaches), when they
-- approved it (NULL: not approved, so nothing is sent) and what they entered in the form's own
-- fields, a JSON object of texts by key. The fields are no secrets and are shown.
--
-- `plugin_connection_secrets` holds the values of the plugin's `secrets` slots: each `value_enc` an
-- rc-vault ciphertext with "plugin_connection_secrets/value_enc/<id>" as associated data, listed in
-- `rc_db::SECRET_COLUMNS`. The plugin never reads one; the host signs with it, or puts it into a
-- request to the approved address in place of a `{{secret:<slot>}}` marker.
--
-- A changed address or key drops the values with the approval. A removed plugin leaves its
-- connections, without values and approval, for when it is installed again.
CREATE TABLE plugin_connections (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    folder_id   INTEGER REFERENCES connection_folders (id) ON DELETE CASCADE,
    name        TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 255),
    plugin_id   TEXT NOT NULL CHECK (length(plugin_id) = 36),
    plugin_key  TEXT NOT NULL CHECK (length(plugin_key) BETWEEN 1 AND 256),
    address     TEXT NOT NULL CHECK (length(address) BETWEEN 1 AND 2048),
    fields      TEXT NOT NULL DEFAULT '{}' CHECK (json_valid(fields) AND length(fields) <= 65536),
    approved_at TEXT,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

-- A name once per folder, ignoring ASCII case; the root is folder 0.
CREATE UNIQUE INDEX plugin_connections_name
    ON plugin_connections (ifnull(folder_id, 0), name COLLATE NOCASE);

CREATE TABLE plugin_connection_secrets (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    connection_id INTEGER NOT NULL REFERENCES plugin_connections (id) ON DELETE CASCADE,
    slot          TEXT NOT NULL CHECK (length(slot) BETWEEN 1 AND 32),
    value_enc     BLOB NOT NULL,
    updated_at    TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

-- A slot once per connection.
CREATE UNIQUE INDEX plugin_connection_secrets_slot
    ON plugin_connection_secrets (connection_id, slot);

CREATE TRIGGER plugin_connections_plugin_removed AFTER DELETE ON plugins
BEGIN
    DELETE FROM plugin_connection_secrets WHERE connection_id IN
        (SELECT id FROM plugin_connections WHERE plugin_id = OLD.id);
    UPDATE plugin_connections SET approved_at = NULL WHERE plugin_id = OLD.id;
END;
