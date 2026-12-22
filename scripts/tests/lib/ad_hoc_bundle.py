"""A small rCommander.app with a valid ad hoc signature, for scripts/tests/release-candidate.sh.

`sealed(files)` takes the bundle's files by their path in the archive, without a program, and
answers them with Info.plist, a program of a few pages and the signature in the form codesign
gives rCommander's bundles.
"""

import hashlib
import plistlib
import struct

CONTENTS = "rCommander.app/Contents/"
IDENTIFIER = "net.rcommander.app"
PAGE = 4096


def sha256(data):
    return hashlib.sha256(data).digest()


def program(info, seal):
    limit = 2 * PAGE + 512
    requirements = struct.pack(">3I", 0xFADE0C01, 12, 0)
    name = IDENTIFIER.encode() + b"\0"
    pages, special = -(-limit // PAGE), 3
    hashes = 88 + len(name) + 32 * special
    directory_length = hashes + 32 * pages
    starts = [12 + 3 * 8]
    starts += [starts[0] + directory_length, starts[0] + directory_length + len(requirements)]
    length = starts[2] + 8
    code = struct.pack("<8I", 0xFEEDFACF, 0x0100000C, 0, 2, 1, 16, 0, 0)
    code += struct.pack("<4I", 0x1D, 16, limit, length + 24)
    code += bytes(index % 251 for index in range(limit - len(code)))
    directory = struct.pack(">9I4B2I", 0xFADE0C02, directory_length, 0x20400, 2, hashes, 88,
                            special, pages, limit, 32, 2, 0, 12, 0, 0)
    directory += bytes(88 - len(directory)) + name
    directory += sha256(seal) + sha256(requirements) + sha256(info)
    directory += b"".join(sha256(code[at : at + PAGE]) for at in range(0, limit, PAGE))
    blobs = struct.pack(">3I", 0xFADE0CC0, length, 3)
    for slot, start in zip((0, 2, 0x10000), starts):
        blobs += struct.pack(">2I", slot, start)
    return code + blobs + directory + requirements + struct.pack(">2I", 0xFADE0B01, 8) + bytes(24)


def sealed(files):
    names = {path.removeprefix(CONTENTS): data for path, data in files.items()}
    info = plistlib.dumps({"CFBundleExecutable": "rcommander", "CFBundleIdentifier": IDENTIFIER})
    seal = plistlib.dumps({
        "files": {name: hashlib.sha1(data).digest() for name, data in names.items()},
        "files2": {name: {"hash2": sha256(data)} for name, data in names.items()},
    })
    return {
        f"{CONTENTS}Info.plist": info,
        f"{CONTENTS}MacOS/rcommander": program(info, seal),
        f"{CONTENTS}_CodeSignature/CodeResources": seal,
        **files,
    }
