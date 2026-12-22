"""Exchanges the plugins of an ad hoc signed rCommander.app off a Mac (scripts/release-adopt.sh,
RC-120-99).

bundle_seal.py <rCommander.app> <plugins dir>: Contents/Resources/plugins/<name>.rcplug with the
bytes of <plugins dir>/<name>.rcplug, and the signature `codesign --sign -` wrote on the Mac brought
up to date: each plugin's hashes in Contents/_CodeSignature/CodeResources, and that file's SHA-256 in
the binary's code directory. Nothing else of an ad hoc signature depends on a plugin, so the result
is byte for byte what `codesign --force --deep --sign -` writes (measured on both 0.45.0 bundles).

Before and after, everything the signature covers is hashed again and compared, as `codesign
--verify --deep --strict` does. It knows the one form rCommander's bundles have - a thin 64-bit
binary, one SHA-256 code directory, no nested code and no link - and refuses any other.
"""

import base64
import hashlib
import pathlib
import plistlib
import re
import struct
import sys

SEAL = "_CodeSignature/CodeResources"
# <mach-o/loader.h> and the kernel's <kern/cs_blobs.h>.
MH_MAGIC_64, LC_CODE_SIGNATURE = 0xFEEDFACF, 0x1D
SUPERBLOB, CODE_DIRECTORY, CMS_WRAPPER = 0xFADE0CC0, 0xFADE0C02, 0xFADE0B01
SLOT_DIRECTORY, SLOT_REQUIREMENTS, SLOT_CMS = 0, 2, 0x10000
ADHOC, SHA256, HASH_SIZE = 0x2, 2, 32


def refuse(reason):
    sys.exit(f"::error::{sys.argv[1]}: {reason}")


def sha256(data):
    return hashlib.sha256(data).digest()


class Signature:
    """The embedded signature of the thin 64-bit Mach-O `code`."""

    def __init__(self, code):
        magic, *_, commands, _, _, _ = struct.unpack_from("<8I", code)
        if magic != MH_MAGIC_64:
            refuse("the program is no thin 64-bit Mach-O")
        at, found = 32, []
        for _ in range(commands):
            command, size = struct.unpack_from("<2I", code, at)
            if command == LC_CODE_SIGNATURE:
                found.append(struct.unpack_from("<2I", code, at + 8))
            at += size
        if len(found) != 1 or sum(found[0]) != len(code):
            refuse("the program does not end with one code signature")
        self.start = found[0][0]
        magic, _, count = struct.unpack_from(">3I", code, self.start)
        if magic != SUPERBLOB:
            refuse("the program's signature cannot be read")
        self.blobs = {}
        for index in range(count):
            slot, offset = struct.unpack_from(">2I", code, self.start + 12 + 8 * index)
            magic, length = struct.unpack_from(">2I", code, self.start + offset)
            self.blobs[slot] = (magic, self.start + offset, length)
        if sorted(self.blobs) != [SLOT_DIRECTORY, SLOT_REQUIREMENTS, SLOT_CMS]:
            refuse(f"the signature has the parts {sorted(self.blobs)}, not an ad hoc one's three")
        magic, self.directory, _ = self.blobs[SLOT_DIRECTORY]
        fields = struct.unpack_from(">9I4B2I", code, self.directory)
        self.flags, hashes, identifier, self.special, self.pages, self.limit = fields[3:9]
        size, kind, _, page, _, scatter = fields[9:]
        if (magic, size, kind, scatter) != (CODE_DIRECTORY, HASH_SIZE, SHA256, 0):
            refuse("the signature's code directory is not the plain SHA-256 one")
        if self.flags != ADHOC or self.blobs[SLOT_CMS][0::2] != (CMS_WRAPPER, 8):
            refuse("the signature is not a plain ad hoc one")
        self.page = 1 << page
        self.hashes = self.directory + hashes
        name = self.directory + identifier
        self.identifier = bytes(code[name : code.index(b"\0", name)]).decode()

    def slot(self, number):
        """Where the code directory keeps the hash of special slot `number`."""
        return self.hashes - number * HASH_SIZE


def program(app):
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    return app / "Contents/MacOS" / info["CFBundleExecutable"], info["CFBundleIdentifier"]


def check_program(app):
    path, identifier = program(app)
    code = path.read_bytes()
    signature = Signature(code)
    if signature.identifier != identifier:
        refuse(f"the signature is {signature.identifier}'s, not {identifier}'s")
    _, start, length = signature.blobs[SLOT_REQUIREMENTS]
    special = {
        1: sha256((app / "Contents/Info.plist").read_bytes()),
        2: sha256(code[start : start + length]),
        3: sha256((app / "Contents" / SEAL).read_bytes()),
    }
    if signature.special < 3:
        refuse("the signature does not cover the bundle")
    for number in range(1, signature.special + 1):
        at = signature.slot(number)
        if code[at : at + HASH_SIZE] != special.get(number, bytes(HASH_SIZE)):
            refuse(f"the signature's special slot {number} does not match the bundle")
    if signature.limit != signature.start or signature.pages != -(-signature.limit // signature.page):
        refuse("the signature does not cover the whole program")
    for index in range(signature.pages):
        at = signature.hashes + index * HASH_SIZE
        begin = index * signature.page
        page = code[begin : min(begin + signature.page, signature.limit)]
        if code[at : at + HASH_SIZE] != sha256(page):
            refuse(f"page {index} of the program does not match the signature")


def check_resources(app):
    contents = app / "Contents"
    outside = {"Info.plist", SEAL, program(app)[0].relative_to(contents).as_posix()}
    held = {}
    if [path.name for path in app.iterdir()] != ["Contents"] or contents.is_symlink():
        refuse("holds something beside Contents")
    for path in contents.rglob("*"):
        name = path.relative_to(contents).as_posix()
        if path.is_symlink() or not (path.is_dir() or path.is_file()):
            refuse(f"{name} is neither a file nor a folder")
        if path.is_file() and name not in outside:
            held[name] = path.read_bytes()
    seal = plistlib.loads((contents / SEAL).read_bytes())
    if seal["files2"] != {name: {"hash2": sha256(data)} for name, data in held.items()}:
        refuse("the bundle's files do not match its seal")
    first = {n: hashlib.sha1(d).digest() for n, d in held.items() if n.startswith("Resources/")}
    if seal["files"] != first:
        refuse("the bundle's files do not match its seal's first list")


def check(app):
    check_resources(app)
    check_program(app)


def exchange(app, signed):
    held = app / "Contents/Resources/plugins"
    names = sorted(path.name for path in held.iterdir())
    if names != sorted(signed):
        refuse(f"holds the plugins {names}, not {sorted(signed)}")
    seal = (app / "Contents" / SEAL).read_bytes()
    for name, data in signed.items():
        (held / name).write_bytes(data)
        key = re.escape(f"<key>Resources/plugins/{name}</key>".encode())
        # Once in `files`, where the hash follows the name, and once in `files2`.
        for between, digest in (
            (rb"\s*<data>\s*", hashlib.sha1(data).digest()),
            (rb"\s*<dict>\s*<key>hash2</key>\s*<data>\s*", sha256(data)),
        ):
            pattern = rb"(" + key + between + rb")[A-Za-z0-9+/=]+"
            new = base64.b64encode(digest)
            seal, count = re.subn(pattern, lambda found, new=new: found[1] + new, seal)
            if count != 1:
                refuse(f"the seal names {name} {count} times")
    (app / "Contents" / SEAL).write_bytes(seal)
    path, _ = program(app)
    code = path.read_bytes()
    at = Signature(code).slot(3)
    path.write_bytes(code[:at] + sha256(seal) + code[at + HASH_SIZE :])


def main():
    app, plugins = map(pathlib.Path, sys.argv[1:3])
    signed = {path.name: path.read_bytes() for path in plugins.glob("*.rcplug")}
    if not signed:
        refuse(f"no plugin in {plugins}")
    try:
        check(app)
        exchange(app, signed)
        check(app)
    except (OSError, KeyError, ValueError, struct.error, plistlib.InvalidFileException) as error:
        refuse(f"the bundle cannot be read: {type(error).__name__}: {error}")


main()
