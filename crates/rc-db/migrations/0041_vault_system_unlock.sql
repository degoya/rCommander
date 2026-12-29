-- Opening the vault through the system's keychain (RC-130-104), off until a person switches it on.
--
-- `vault_system_unlock` holds one of two halves: the vault's key, encrypted under a random key that
-- lies in the system's keychain and nowhere else. No row means off. `entry` is a random id made as it
-- is switched on; it names the keychain's entry and, with `salt` (the one of `vault_meta` it was made
-- under), is part of what the encryption checks, so the half fits no other database and no other
-- master password.
--
-- `vault_system_leftovers` names the keychain entries that are still to be deleted from `due_at` on,
-- tried again at each start; one that is just being written is due only later. `vault_locks` counts how often a vault locked, so a window whose vault never opened knows
-- that another one's was locked since.
CREATE TABLE vault_system_unlock (
    id          INTEGER PRIMARY KEY CHECK (id = 1),
    entry       TEXT NOT NULL CHECK (length(entry) = 32),
    salt        BLOB NOT NULL,
    sealed      BLOB NOT NULL,
    created_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE vault_system_leftovers (
    entry   TEXT PRIMARY KEY CHECK (length(entry) = 32),
    due_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now'))
) STRICT;

CREATE TABLE vault_locks (
    id     INTEGER PRIMARY KEY CHECK (id = 1),
    locks  INTEGER NOT NULL
) STRICT;
INSERT INTO vault_locks (id, locks) VALUES (1, 0);
