# Changes

## 0.2.2

- An upload whose last answer got lost ends as a lost connection, not as "not confirmed". rCommander
  waits for the connection, compares the file that is there and sends it again if it has to.

## 0.2.1

- Keys that are no path in rCommander are still not shown, but rCommander is told how many there are, so a
  comparison of folders knows that something is missing.
- A listing that names keys outside the folder asked for is refused as a wrong answer.

## 0.2.0

- A file is told by its `ETag` (plugin contract 0.10.0): one replaced by another of the same size within
  the same second no longer passes for the first. A move removes the original, and an overwrite
  replaces the target, only while it is the version seen; the server compares where it knows the
  condition.
- Renaming removes the original under the same condition.
- Such a request is tried again after a look when its answer is lost, and ends with "not confirmed"
  where nobody can tell whose file is there. Without the condition nothing is written but right
  after a look, and a general `400` no longer counts as a server that does not know it.
- A file whose `ETag` a proxy takes off is read where the server is known to compare it.
- A weak `ETag` is no longer sent as a condition: it never holds, so no file
  could be renamed on a server that has only those.

## 0.1.0

The first release: buckets of S3-compatible object storage as a drive. Folders are listed page by
page, files read from any position, written whole or in parts, renamed on the server and deleted.
