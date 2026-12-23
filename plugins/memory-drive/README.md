# Memory drive

A file system held in the plugin's memory (RC-120-41), and the example of a file system plugin: it
lists, reads and writes, continues a file, renames files and folders, creates and deletes, keeps
times and attributes and says how much room is left.

- The drive holds 32 MiB in at most 10,000 files and folders. A file that does not fit is refused
  before its first byte when its size is known.
- Nothing is kept: the contents live in the plugin's store and are gone when rCommander closes it -
  when it ends, when the plugin is updated or switched off, and when a call of the plugin is
  stopped by force.
- Names differ by case. A name may not be empty, `.` or `..`, hold `/`, `\` or a control character,
  or be longer than 255 bytes.
- An overwritten file loses its old contents first; a write that is stopped leaves what arrived.
- Every write is a version of its own, from a count that starts anew with each drive: rCommander tells
  a file from one of the same size and time by it.
- `max_concurrent` is 1. Stores share no memory, so a second one would be a second drive.

It needs no capability: it reads and writes what it is handed and nothing else.
