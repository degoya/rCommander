"""The case tables of scripts/lib/perf.py: the shared reading of `<name>\t<value>` outputs, and
the cases of wave 120-w10, which perf.py hands on (`more`).

    python3 scripts/lib/perf.py thumbnails <thumbnails.txt>
    python3 scripts/lib/perf.py copy <system-copy.txt>
    python3 scripts/lib/perf.py watch <watch.txt>
    python3 scripts/lib/perf.py sizes <component-sizes.txt>
    python3 scripts/lib/perf.py packer <packer-extract.txt>

`thumbnails` makes the tables of the thumbnails case of RC-100-89 (`scripts/perf.sh
--thumbnails`: a folder of large JPEGs loaded as the grid loads it, then again from the disk
cache) and says whether the job's two figures it measures stay within its limits (the visible
tiles of the first screen in under 1 s, the memory rising by at most 64 MiB); since RC-120-48
also where the first screen's time goes - its loads' parts, summed over the loads that run
beside each other, and the same parts per tile over the pass - and the parts of the memory's
rise. `copy` makes the
two tables of RC-110-65 (`perf system-copy`, `scripts/perf.sh --copy`: one large file and many
files of 2 MiB, streamed and through the system's own copy). `watch` makes the table of RC-110-02
(`scripts/perf.sh --watch`: the watcher's engine tests on a real temporary folder). `sizes` makes
the table of the bundled plugins' component sizes (`scripts/perf.sh --plugins`, RC-100-81), from
`<plugin>\t<bytes>` lines, the largest first. `packer` makes the table of RC-120-40 (`perf
packer-extract`, `scripts/perf.sh --packer`: one stored entry through a packer plugin and out of
a zip) and says whether the plugin keeps its budget of half the zip's speed.
"""

from pathlib import Path

# The thumbnails case (RC-100-89): the first pass, on a new disk cache.
THUMBS_COLUMNS = (
    ("Photo (MiB)", "thumbs_photo_mib", "dec"),
    ("Visible tiles, first screen (ms)", "thumbs_first_visible", "ms"),
    ("With the row below (ms)", "thumbs_first_asked", "ms"),
    ("Paging (tiles/s)", "thumbs_scroll_tiles_per_s", "dec"),
    ("Longest screen (ms)", "thumbs_scroll_screen_max", "ms"),
    ("Lookups per frame (us)", "thumbs_frame_cache_us", "dec"),
    ("Tiles held (MiB)", "thumbs_cache_mib", "dec"),
    ("RSS rise (MiB)", "rss_rise_kib", "kib"),
    ("Peak rise (MiB)", "rss_peak_rise_kib", "kib"),
)
# The second pass: a restart, the tiles from the disk cache.
THUMBS_DISK_COLUMNS = (
    ("Visible tiles, first screen (ms)", "thumbs_disk_first_visible", "ms"),
    ("With the row below (ms)", "thumbs_disk_first_asked", "ms"),
    ("Paging (tiles/s)", "thumbs_disk_scroll_tiles_per_s", "dec"),
    ("Longest screen (ms)", "thumbs_disk_scroll_screen_max", "ms"),
    ("Disk cache (MiB)", "thumbs_disk_mib", "dec"),
)
# Where the first screen's time goes (RC-120-48): each part summed over the screen's loads.
THUMBS_SPLIT_COLUMNS = (
    ("Loads at once", "thumbs_at_once", "count"),
    ("Tiles", "thumbs_first_tiles", "count"),
    ("Disk cache lookups (ms)", "thumbs_first_sum_lookup", "ms"),
    ("Reading (ms)", "thumbs_first_sum_read", "ms"),
    ("Decoding (ms)", "thumbs_first_sum_decode", "ms"),
    ("Scaling (ms)", "thumbs_first_sum_scale", "ms"),
    ("Disk cache writes (ms)", "thumbs_first_sum_write", "ms"),
)
# The same parts for one tile, over the whole first pass.
THUMBS_TILE_COLUMNS = (
    ("Disk cache lookup (us)", "thumbs_tile_lookup_us", "dec"),
    ("Reading (us)", "thumbs_tile_read_us", "dec"),
    ("Decoding (us)", "thumbs_tile_decode_us", "dec"),
    ("Scaling (us)", "thumbs_tile_scale_us", "dec"),
    ("Disk cache write (us)", "thumbs_tile_write_us", "dec"),
)
# The memory's rise in its parts, as far as /proc/self/status tells them apart.
THUMBS_MEMORY_COLUMNS = (
    ("After the first screen (MiB)", "rss_first_rise_kib", "kib"),
    ("After the pass (MiB)", "rss_rise_kib", "kib"),
    ("Anonymous (MiB)", "rss_anon_rise_kib", "kib"),
    ("File-backed (MiB)", "rss_file_rise_kib", "kib"),
    ("Tiles held (MiB)", "thumbs_cache_mib", "dec"),
    ("With the tiles let go (MiB)", "rss_dropped_rise_kib", "kib"),
    ("Peak (MiB)", "rss_peak_rise_kib", "kib"),
)
THUMBS_KEY = ("Photos", "thumbs_files")
# The job's limits the case measures: (what, line, limit, unit; a KiB line is held in MiB).
THUMBS_LIMITS = (
    ("the visible tiles of the first screen", "thumbs_first_visible", 1000, "ms"),
    ("the memory's rise at its peak", "rss_peak_rise_kib", 64, "MiB"),
)


def copy_columns(payload):
    """The columns of one payload of the system copy case (RC-110-65)."""
    return (
        ("Stream (MB/s)", f"copy_{payload}_stream_mb_s", "dec"),
        ("System copy (MB/s)", f"copy_{payload}_system_mb_s", "dec"),
        ("Stream, flushed (ms)", f"copy_{payload}_stream_flushed", "ms"),
        ("System copy, flushed (ms)", f"copy_{payload}_system_flushed", "ms"),
        ("Stream, job (ms)", f"copy_{payload}_stream", "ms"),
        ("System copy, job (ms)", f"copy_{payload}_system", "ms"),
        ("Files by the system", f"copy_{payload}_system_files", "count"),
    )


COPY_ONE_KEY = ("One file (MiB)", "copy_one_mib")
COPY_MANY_KEY = ("Files of 2 MiB", "copy_many_files")

# The watcher case (RC-110-02): the criterion is 500 ms for the new file (the test's limit 2 s).
WATCH_COLUMNS = (
    ("New file listed (ms)", "watch_new_file_ms", "ms"),
    ("Burst listed (ms)", "watch_burst_listed_ms", "ms"),
    ("Readings for the burst", "watch_burst_readings", "count"),
)
WATCH_KEY = ("Files in the burst", "watch_burst_files")

# The packer plugin case (RC-120-40; docs/plugins.md, the budget of stage 2).
PACKER_COLUMNS = (
    ("Unpack, zip (MB/s)", "packer_extract_zip_mb_s", "dec"),
    ("Unpack, plugin (MB/s)", "packer_extract_plugin_mb_s", "dec"),
    ("Percent of the zip", "packer_extract_percent", "dec"),
    ("Test, zip (MB/s)", "packer_test_zip_mb_s", "dec"),
    ("Test, plugin (MB/s)", "packer_test_plugin_mb_s", "dec"),
    ("Percent of the zip", "packer_test_percent", "dec"),
    ("Peak RSS (MiB)", "rss_peak_packer_kib", "kib"),
)
PACKER_KEY = ("Entry (MiB)", "packer_mib")
PACKER_LEAST = 50


def mib(kib):
    """KiB as MiB with one decimal, or a dash when unknown."""
    return "-" if kib is None else f"{kib / 1024:.1f}"


def read_lines(path):
    """`<name>\t<value>` lines as {name: float}."""
    values = {}
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        fields = line.split("\t")
        if len(fields) >= 2:
            values[fields[0]] = float(fields[1])
    return values


def case_table(path, key, columns):
    """One case's table: its key column, then each column's value or a dash."""
    values = read_lines(path)
    if key[1] not in values:
        raise ValueError(f"{path}: no {key[1]} line")
    head = [key[0]] + [title for title, _, _ in columns]
    cells = [f"{values[key[1]]:,.0f}".replace(",", " ")]
    for _, name, unit in columns:
        if name not in values:
            cells.append("-")
        elif unit == "kib":
            cells.append(mib(values[name]))
        elif unit == "count":
            cells.append(f"{values[name]:.0f}")
        else:
            cells.append(f"{values[name]:.1f}")
    return "\n".join([
        "| " + " | ".join(head) + " |",
        "| " + " | ".join("---:" for _ in head) + " |",
        "| " + " | ".join(cells) + " |",
    ])


def thumbs_limits(path):
    """One line per limit of RC-100-89 the thumbnails case measures: kept, exceeded or not
    measured."""
    values = read_lines(path)
    lines = []
    for what, name, limit, unit in THUMBS_LIMITS:
        value = values.get(name)
        if value is not None and name.endswith("_kib"):
            value /= 1024
        if value is None:
            verdict = "not measured"
        elif value <= limit:
            verdict = f"kept, {value:.1f} {unit}"
        else:
            verdict = f"EXCEEDED, {value:.1f} {unit}"
        lines.append(f"- {what}, at most {limit} {unit}: {verdict}")
    return "\n".join(lines)


def packer_budget(path):
    """Whether unpacking through the plugin keeps the budget; the test, which writes nothing, is
    judged beside it, as the disk can hide the plugin's share of an unpacking."""
    values = read_lines(path)
    lines = []
    for what, name in (
        ("unpacking (the budget)", "packer_extract_percent"),
        ("the archive test, nothing written", "packer_test_percent"),
    ):
        value = values.get(name)
        if value is None:
            verdict = "not measured"
        else:
            verdict = f"{'kept' if value >= PACKER_LEAST else 'MISSED'}, {value:.1f} %"
        lines.append(f"- {what}, at least {PACKER_LEAST} % of the zip's speed: {verdict}")
    return "\n".join(lines)


def sizes_table(path):
    """The components' sizes, the largest first, from `<plugin>\t<bytes>` lines."""
    sizes = []
    for line in Path(path).read_text(encoding="utf-8").splitlines():
        fields = line.split("\t")
        if len(fields) == 2 and fields[1].isdigit():
            sizes.append((fields[0], int(fields[1])))
    if not sizes:
        raise ValueError(f"{path}: no <plugin>\\t<bytes> line")
    lines = ["| Plugin | Component (KiB) |", "| --- | ---: |"]
    for name, size in sorted(sizes, key=lambda item: (-item[1], item[0])):
        lines.append(f"| `{name}` | {size / 1024:,.1f} |".replace(",", " "))
    return "\n".join(lines)


def tables(argv):
    """The tables of `argv` (a command of this module and its output), or None for a command
    that is not this module's."""
    if len(argv) != 2:
        return None
    command, path = argv
    if command == "thumbnails":
        return "\n\n".join([
            case_table(path, THUMBS_KEY, THUMBS_COLUMNS),
            "The first screen's loads in their parts, each summed over the loads:",
            case_table(path, THUMBS_KEY, THUMBS_SPLIT_COLUMNS),
            "One tile's parts, over the whole pass:",
            case_table(path, THUMBS_KEY, THUMBS_TILE_COLUMNS),
            "The memory's rise in its parts:",
            case_table(path, THUMBS_KEY, THUMBS_MEMORY_COLUMNS),
            "From the disk cache, after a restart:",
            case_table(path, THUMBS_KEY, THUMBS_DISK_COLUMNS),
            thumbs_limits(path),
        ])
    if command == "copy":
        return "\n\n".join([
            case_table(path, COPY_ONE_KEY, copy_columns("one")),
            case_table(path, COPY_MANY_KEY, copy_columns("many")),
        ])
    if command == "watch":
        return case_table(path, WATCH_KEY, WATCH_COLUMNS)
    if command == "packer":
        return "\n\n".join([case_table(path, PACKER_KEY, PACKER_COLUMNS), packer_budget(path)])
    if command == "sizes":
        return sizes_table(path)
    return None
