# cpio archives

rCommander's bundled packer plugin for `.cpio` archives (RC-120-40), and the example of a plugin
that writes: it packs, adds to an archive and deletes from it.

It reads and writes the "newc" format (`cpio -H newc`, magic `070701`), which Linux uses for its
initial RAM disk and for the contents of an RPM package, and the same format with a checksum per
file (`070702`). The older formats - `odc` and the binary one - are refused.

- An archive packed by `find . | cpio -o -H newc` states its own root, `.`; it is not listed and
  stays in the archive when it is changed.
- Hard links are listed with the contents they share. Deleting the entry that holds the contents
  while another link to them stays is refused.
- Symbolic links are listed as links; devices, sockets and named pipes are listed and not read.
- A checksum that does not fit fails that entry, when it is unpacked and in the archive test.
- Only the first archive of a file is read. A file in which something follows it - an initial RAM
  disk with a compressed second part - is opened and not changed.
- A file in an archive is smaller than 4 GiB: the format has 32 bits for its size. There is no
  compression, so the level of the pack dialog changes nothing.

It needs no capability: it reads and writes what it is handed and nothing else.
