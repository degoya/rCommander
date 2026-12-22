"""The logic of scripts/prune-target.sh: which builds in cargo's target directories go.

prune_target.py <keep> <dry run, 0 or 1> <target directory>...

Cargo's layout since Rust 1.100: `<profile>/build/<package>/<16 hex>/` with `out/` and
`fingerprint/`, where <profile> is below the target directory or below a target triple in it. In
`fingerprint/` each unit has `<unit>.json`, what it was made of, and `<unit>`, the hash of that; the
`deps` of a unit name the hashes of the units it was built with.
"""

import fcntl
import json
import os
import re
import shutil
import sys

HASH = re.compile(r"^[0-9a-f]{16}$")
# What makes two builds the same thing: all but the compiler and the dependencies.
SAME = ("path", "target", "features", "profile", "compile_kind")
# Target directories of their own inside a target directory, named to this script one by one.
OWN = ("lanes", "fuzz")


def names(path):
    return sorted(os.listdir(path)) if os.path.isdir(path) else []


def profiles(target):
    """Every profile directory: one with builds, two levels deep at most."""
    for first in names(target):
        level = os.path.join(target, first)
        if first in OWN or first == "build":
            continue
        for path in [level] + [os.path.join(level, name) for name in names(level) if name != "build"]:
            if os.path.isdir(os.path.join(path, "build")):
                yield path


def lock(profile):
    """Cargo's own locks of a profile, taken; None while a cargo holds one."""
    held = []
    for name in (".cargo-lock", ".cargo-build-lock"):
        path = os.path.join(profile, name)
        if not os.path.isfile(path):
            continue
        handle = open(path, "rb")
        held.append(handle)
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            for opened in held:
                opened.close()
            return None
    return held


class Build:
    """One build directory; `known` is false when its fingerprint does not read, and it stays."""

    def __init__(self, profile, path):
        self.profile, self.path = profile, path
        self.hashes, self.deps, key, self.newest = [], [], [profile], 0.0
        folder = os.path.join(path, "fingerprint")
        for name in names(folder):
            file = os.path.join(folder, name)
            self.newest = max(self.newest, os.lstat(file).st_mtime)
            if not name.endswith(".json"):
                continue
            try:
                with open(file, encoding="utf-8") as text:
                    unit = json.load(text)
                with open(file.removesuffix(".json"), encoding="ascii") as text:
                    self.hashes.append(int.from_bytes(bytes.fromhex(text.read()), "little"))
                self.deps += [dep[3] for dep in unit["deps"]]
                key.append((name,) + tuple(str(unit[field]) for field in SAME))
            except (OSError, ValueError, KeyError, IndexError, TypeError):
                self.hashes = []
                break
        self.known = bool(self.hashes)
        self.key = tuple(key)


def doomed(builds, keep):
    """The builds nothing current was built with. Current are, of the builds no other one uses (the
    programs, the tests, the checked crates), the newest `keep` of the same thing, and every build
    they were made with, down to the last dependency."""
    by_hash = {}
    for build in builds:
        for value in build.hashes:
            by_hash.setdefault(value, []).append(build)
    used = {dep for build in builds for dep in build.deps}
    ends = {}
    for build in builds:
        if build.known and used.isdisjoint(build.hashes):
            ends.setdefault(build.key, []).append(build)
    todo = [build for build in builds if not build.known]
    for same in ends.values():
        todo += sorted(same, key=lambda build: (build.newest, build.path), reverse=True)[:keep]
    current = set()
    while todo:
        build = todo.pop()
        if build.path not in current:
            current.add(build.path)
            for dep in build.deps:
                todo += by_hash.get(dep, [])
    return [build for build in builds if build.path not in current]


def size_of(path):
    return sum(
        os.lstat(os.path.join(base, name)).st_size for base, _, files in os.walk(path) for name in files
    )


def prune(target, keep, dry_run):
    """Prunes one target directory, whose profiles use each other's builds; answers the bytes."""
    found = list(profiles(target))
    held = []
    if not dry_run:
        for profile in found:
            locks = lock(profile)
            if locks is None:
                print(f"{target}: a cargo is building in {profile}; left alone")
                return 0
            held += locks
    builds = [
        Build(profile, os.path.join(profile, "build", package, name))
        for profile in found
        for package in names(os.path.join(profile, "build"))
        for name in names(os.path.join(profile, "build", package))
        if HASH.match(name)
    ]
    old = doomed(builds, keep)
    paths = [build.path for build in old]
    paths += [os.path.join(profile, "incremental") for profile in found]
    freed = sum(size_of(path) for path in paths)
    if not dry_run:
        for path in paths:
            if os.path.isdir(path):
                shutil.rmtree(path)
    for handle in held:
        handle.close()
    verb = "would remove" if dry_run else "removed"
    print(f"{target}: {verb} {len(old)} of {len(builds)} builds, {freed / 2**20:.0f} MiB")
    return freed


def main():
    keep, dry_run = int(sys.argv[1]), sys.argv[2] == "1"
    total = sum(prune(target, keep, dry_run) for target in sys.argv[3:])
    print(f"==> {'would free' if dry_run else 'freed'} {total / 2**30:.1f} GiB")


if __name__ == "__main__":
    main()
