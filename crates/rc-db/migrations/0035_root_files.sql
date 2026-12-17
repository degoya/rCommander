-- A connection's files as root (RC-120-78): a row of its own, not columns of `connections`, so an
-- import, an inventory or an MCP call that writes a connection never touches it. No row is the
-- default: the login's own files. `server_path` is the server's `sftp-server` where it is at none
-- of the known places; the engine holds it to letters no shell reads as anything but a path.
CREATE TABLE connection_root_files (
    connection_id INTEGER PRIMARY KEY REFERENCES connections (id) ON DELETE CASCADE,
    enabled       INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    server_path   TEXT CHECK (length(server_path) BETWEEN 2 AND 255)
) STRICT;
