"""Copies a package with its bundled plugins exchanged (scripts/release-adopt.sh, RC-120-92).

swap_plugins.py <archive> <plugins dir> <target>: the zip or tar.gz <archive> entry by entry into
<target>, each `<stem>/plugins/<name>.rcplug` with the bytes of <plugins dir>/<name>.rcplug; every
other entry keeps its bytes, mode and time. Refuses other plugins than the archive has.
"""

import gzip
import io
import pathlib
import sys
import tarfile
import zipfile


def plugin_name(entry):
    parts = entry.split("/")
    if len(parts) == 3 and parts[1] == "plugins" and parts[2].endswith(".rcplug"):
        return parts[2]
    return None


def check(names, signed, archive):
    held = sorted(filter(None, map(plugin_name, names)))
    if held != sorted(signed):
        sys.exit(f"::error::{archive} holds the plugins {held}, not {sorted(signed)}")


def swap_zip(archive, signed, target):
    with zipfile.ZipFile(archive) as source, zipfile.ZipFile(target, "w") as copy:
        check(source.namelist(), signed, archive)
        for info in source.infolist():
            data = signed.get(plugin_name(info.filename))
            copy.writestr(info, source.read(info) if data is None else data)


def swap_tar(archive, signed, target):
    with (
        tarfile.open(archive) as source,
        open(target, "wb") as raw,
        gzip.GzipFile(filename="", mode="wb", fileobj=raw, mtime=0) as packed,
        tarfile.open(fileobj=packed, mode="w", format=tarfile.GNU_FORMAT) as copy,
    ):
        check(source.getnames(), signed, archive)
        for info in source:
            data = signed.get(plugin_name(info.name))
            if data is not None:
                info.size = len(data)
                copy.addfile(info, io.BytesIO(data))
            else:
                copy.addfile(info, source.extractfile(info) if info.isreg() else None)


def main():
    archive, plugins, target = map(pathlib.Path, sys.argv[1:4])
    signed = {path.name: path.read_bytes() for path in plugins.glob("*.rcplug")}
    if not signed:
        sys.exit(f"::error::no plugin in {plugins}")
    (swap_zip if zipfile.is_zipfile(archive) else swap_tar)(archive, signed, target)


main()
