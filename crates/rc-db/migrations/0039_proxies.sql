-- Proxies for SSH connections (RC-130-76): the address a session's first connection is made
-- through, kept once and used by any number of connections.
--
-- `kind` is 'socks5' or 'http' (the CONNECT method); a build that knows another kind adds it with
-- a migration of its own. `username` NULL uses the proxy without a login. The password is an
-- rc-vault ciphertext as a connection's is (migration 0006), with "proxies/password_enc/<id>" as
-- associated data, so a value copied into another row does not decrypt there;
-- `rc_db::SECRET_COLUMNS` lists the column, so a new master password re-encrypts it in the same
-- transaction as every other secret. Ids are AUTOINCREMENT and never reused, because the vault
-- binds a secret to its row id. Kept (`rc_db::DURABLE_TABLES`).
--
-- `connections.proxy_id` names the proxy a connection goes through; NULL uses none. The foreign
-- key takes no action: a proxy in use is not deleted, neither by the repository, which names its
-- users, nor behind it. The CHECK is the last line behind the repository's own: only an SSH
-- connection has a proxy, and never together with a jump host - the way to the first server of a
-- chain belongs to that server's entry.

CREATE TABLE proxies (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    name         TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 255),
    kind         TEXT NOT NULL CHECK (kind IN ('socks5', 'http')),
    host         TEXT NOT NULL CHECK (length(trim(host)) BETWEEN 1 AND 255),
    port         INTEGER NOT NULL CHECK (port BETWEEN 1 AND 65535),
    username     TEXT CHECK (username IS NULL OR length(username) BETWEEN 1 AND 255),
    password_enc BLOB,
    created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

-- A name once, ignoring ASCII case.
CREATE UNIQUE INDEX proxies_name ON proxies (name COLLATE NOCASE);

ALTER TABLE connections ADD COLUMN proxy_id INTEGER REFERENCES proxies (id)
    CHECK (proxy_id IS NULL OR (jump_id IS NULL AND kind = 'ssh'));

CREATE INDEX connections_proxy ON connections (proxy_id) WHERE proxy_id IS NOT NULL;
