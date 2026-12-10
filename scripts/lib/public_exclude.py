"""The exclude list of the public exports, read once for both guards (RC-120-38).

public-links.py and public-names.py read scripts/public-exclude.txt the way export-public.sh
does: a path per line, `#` starts a comment, a trailing `/` is dropped, and an entry leaves out
itself and everything below it.
"""


def excluded_paths(listing):
    """The entries of the exclude list, the way export-public.sh reads them."""
    entries = []
    with open(listing, encoding="utf-8") as handle:
        for line in handle:
            path = line.split("#", 1)[0].strip().rstrip("/")
            if path:
                entries.append(path)
    return entries


def excluded_by(path, entries):
    """The entry that leaves `path` out, or None."""
    for entry in entries:
        if path == entry or path.startswith(entry + "/"):
            return entry
    return None
