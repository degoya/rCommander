# S3 storage

rCommander's bundled plugin for S3-compatible object storage (RC-130-10), the first of the
`connection` kind: a bucket as a drive, with the address, the region and the keys of a connection.

| Field | What it is |
| --- | --- |
| Address | the server's: `https://s3.eu-central-1.amazonaws.com`, or that of your own server |
| Region | what the server calls its region; `us-east-1` where it does not matter |
| Bucket | with one, the drive is its contents; without one, `/` lists the buckets the key may see |
| Access key ID, secret access key | kept in the vault; rCommander signs every request with them |
| Session token | only for temporary keys |

rCommander signs (`sign = aws-sigv4` in the manifest). The plugin describes requests with relative
addresses and sees neither a key nor a signature.

## What it does

- **Listing**: `ListObjectsV2` with the delimiter `/`, 1000 keys a page. An empty object whose key
  ends with `/` marks a folder and is not shown inside it. A key that is no path - `a//b`, `../x`, a
  control character or a backslash - is left out and counted in the log, never shown under another
  name. A key outside the folder that was asked for makes the whole answer a wrong one.
- **Reading**: from any position. Each request names the `ETag` the reading began with, so a file
  replaced in between ends it with an error instead of putting two versions together - also by one of
  the same size within the same second, and when the reading goes on in another session.
- **Writing**: up to 16 MiB in one request, larger files as a multipart upload with parts of 16 MiB,
  growing up to 64 MiB so that 10 000 parts suffice: 625 GiB at most. The file is there when it is
  complete, and not before.
- **Renaming** a file: a copy on the server, then the removal of the original - only after the server
  confirmed the copy and when the original is still what was copied.
- **Moving and overwriting**: the original is removed, and a target replaced, only while it is the
  version rCommander saw. The request says so with `If-Match`, after a last look. One that got no
  answer is sent again after another look. When the file is another one then, it may be the one just
  written or somebody else's, and an `ETag` does not prove which: nothing is written over it. A
  renaming ends with "not confirmed" then, an upload with the lost connection.
- **A lost connection**: rCommander waits and sends the file again from its start. When every byte was
  sent and only the answer is missing, it reads both files first and compares them: the same one is
  not sent again, another one is not replaced.
- **Folders**: an empty object `name/`. Only an empty one is removed.
- A request is repeated at most twice, and only when it may run twice, the server says that it did
  nothing, or a look shows that it did nothing.

## Limits worth knowing

- **Addresses are path-style** (`/bucket/key`). A provider that takes the bucket only in the host
  name does not work.
- **A new file that must not replace one** is written with `If-None-Match: *`, after a look whether
  the name is free. A server that says it does not know the condition (`501` or `NotImplemented`;
  a general `400` is a refusal) gets the file after another look alone:
  what another program writes in the moment between is replaced then. Where the key may not look
  either, nothing is written.
- **A server that ignores `If-Match`** when it removes, writes or copies leaves the last look alone:
  what another program writes in the moment between is lost then.
- **A proxy that takes the `ETag` off what it sends**, as one that compresses may, leaves an answer
  that does not say which version it is. Such a file is read when the server is known to compare
  `If-Match`: it is asked once for a byte of a version that does not exist and has to refuse with
  `412`. Otherwise the reading ends with an error.
- **The version is the `ETag`**, compared for equality and never read as a checksum. The same bytes
  written again keep it. A server without one, or with only weak ones (`W/`), is compared by size and
  time, where a file of the same size written within the same second goes unnoticed.
- **Unfinished uploads.** An upload that fails or is stopped is aborted, and its parts are gone; an
  abort that fails is tried again before rCommander lets the connection go. When
  rCommander itself is killed or the connection stays away, parts can be left behind: no listing
  shows them, and they are paid for. A lifecycle rule on the bucket
  (`AbortIncompleteMultipartUpload`, after a day or a few) removes them.
- **Renaming** works up to 5 GB, what the server copies at once; a larger file has to be copied and
  deleted. A folder is renamed file by file. The copy keeps the metadata, and the storage class where
  it is no archive; it does not keep access rules of its own (ACL).
- **A folder without its marker** exists as long as something is in it, and is gone with its last
  file.
- A file's time is the server's and cannot be set. Buckets are neither made nor removed here.
- An archived object (Glacier) is shown but not readable until it is restored in the provider's
  console.
- The live tests run against Garage; nothing here has been tried against AWS itself. Garage (live run
  of 2026-12-23) refuses a read of another version with `412`, but ignores `If-Match` when it writes or
  removes: there the last look alone protects.

Give the key only the buckets it needs: `ListBucket`, `GetObject`, `PutObject`, `DeleteObject` and
`AbortMultipartUpload`; `ListAllMyBuckets` only for a drive without a bucket.

## Hostile servers

An answer is read without DTD and entities, at most 16 deep, with bounded text, elements and keys. An
error inside a `200` is an error. A token that repeats itself ends the listing. The server's own
message is never shown, since it repeats the key ID; its code and region only when they are plain
words.

## What is here

- `src/lib.rs` - the storage, one method per call of the contract
- `src/path.rs` - paths, keys and addresses
- `src/request.rs` - one request, its repeats and conditions; `src/errors.rs` - the failure codes
- `src/versions.rs` - a file read and removed as one version
- `src/list.rs`, `src/object.rs`, `src/read.rs`, `src/write.rs`, `src/multipart.rs`,
  `src/rename.rs` - the calls
- `src/xml.rs`, `src/answers.rs`, `src/time.rs` - the server's answers
- `src/types.rs` - the shapes of the contract the logic uses, written from the WIT
- `src/guest.rs` - the translation into the connection world of `crates/rc-plugin-api/wit`, only for
  `wasm32`
- `src/test_support.rs` - a small S3 in memory for the tests
- `tests/live_s3/` - the tests against a real server, `#[ignore]`d
- `manifest.toml`, `locales/` (`en`, `de`, `fr`, `es`), `CHANGES.md`

## Test and build

```bash
cargo test -p rc-plugin-s3-storage
scripts/live-tests.sh s3                # against Garage in a rootless Docker
scripts/build-plugins.sh s3-storage     # component, signed package
```

Licence: MIT.
