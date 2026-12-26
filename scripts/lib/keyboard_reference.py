"""The wiki's keyboard pages, written from the keymap data: reference/keyboard-shortcuts.md, the
keys by task, and reference/commands-without-a-key.md, how every other command is reached.

The sources are read without compiling: the keymap (crates/rc-engine/keymap/default.json), the
names of its rows (the `keys.` entries of crates/rcommander/locales/en.json, which the command
palette shows too), how each command without a key is reached (reach.json of the palette), the
registry's commands and summaries (read as scripts/lib/mcp_coverage.py reads them) and the keys inside dialogs, which
crates/rc-engine/keymap/contexts.md keeps by hand. The Rust tests hold the same data against the compiled
keymap and registry (keymap_window_tests, keymap_tc_tests, palette/reach_tests, palette_tests),
so the pages cannot name a key the program does not have. keyboard_reference_groups.py sorts the
keys and the commands under their headings. The pages compare rCommander with no
other program (RC-120-07): keymap/tc.json, the keys' reasons against Total Commander's, is the
tests' and the developers', not the pages'.

    python3 scripts/lib/keyboard_reference.py <repo root> <wiki dir> [--check]

Exit 0 when written (or, with --check, current or no wiki to check); 1 when --check finds a
page stale; 2 when the data does not fit: a command without a key and without a reach row, a
row for a command with a key or for none, a name without its words, a key in no group or in two,
a file that does not read.
"""

import json
import sys
from pathlib import Path

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
import mcp_coverage  # noqa: E402
from keyboard_reference_groups import GROUPS, MOST_USED, OTHER_PLACES, PLACES  # noqa: E402
from page_io import anchor, write_or_check  # noqa: E402

KEYMAP = "crates/rc-engine/keymap/default.json"
REACH = "crates/rcommander/src/app/palette/reach.json"
CATALOGUE = "crates/rcommander/locales/en.json"
CONTEXTS = "crates/rc-engine/keymap/contexts.md"
PAGE = "reference/keyboard-shortcuts.md"
COMMANDS_PAGE = "reference/commands-without-a-key.md"
# A heading of contexts.md that stands for the links to it, with nothing to look up.
KEPT_HEADING = "Planned keys"

HEADER = """# Keyboard shortcuts

All standard keys of rCommander. The first table has the ones you need most. Below it, every key is
sorted by task.

**Ctrl+Shift+P opens the command palette.** Type a few letters of what you want to do and press
Enter. It also finds commands that have no key.

To change a key, open **Settings > Keyboard > Shortcuts**. There you can change, add or remove keys.
The menus and the command palette then show your keys.
"""

KEY_NAMES = """## Key names, other keyboards and macOS

**Num** means a key of the number pad, **Menu** the context-menu key.

A key written like **Ctrl+\u00d6 / Ctrl+;** is one key with a different print on each keyboard. What
counts is its place, also after you switch the layout. The menus and the palette show what your
layout prints on it.

| Place of the key | German | US | Others |
| --- | --- | --- | --- |
| Right of L | Ctrl+\u00d6 | Ctrl+; | Ctrl+\u00d1 on a Spanish keyboard |
| Left of 1 | Ctrl+^ | Ctrl+\\` | Ctrl+\u00b2 on a French keyboard |

**On macOS, Cmd does what Ctrl does.** Cmd+R refreshes, for example, and Cmd+Shift+P opens the
palette. Ctrl still works. The menus and the palette write the keys as the Mac does: Ctrl+Shift+F
is \u21e7\u2318F.

If you want to leave Cmd to the system, turn off **Settings > Keyboard > Keys > Cmd works as Ctrl on
macOS**. Ctrl then shows as \u2303.
"""

PANEL_KEYS = """## Keys of the panels

These keys work while the active panel shows its files. While it shows a terminal, the keys go to the
shell, except those marked *also in a terminal* or *only in a terminal*.

*Name* is what you enter for a key's action in a [command of your own](../using/commands).
"""

COMMANDS_HEADER = """# Commands without a key

Most commands of rCommander have no key of their own. This page says how you reach each of them.

**The quickest way:** press **Ctrl+Shift+P** and type a few letters of what you want to do.

You need this page only to look something up. The keys are on
[Keyboard shortcuts](keyboard-shortcuts). The first column has the internal name of a command.
"""

# How the commands without a key are reached: the kinds of reach.json under one heading, the
# lines under it, the head of the second column.
PALETTE = ("In the command palette", "Press **Ctrl+Shift+P** and type the name.", "Name in the palette")
VIA = ("In a dialog, a menu or a list", "Sorted by the place where you find them.", "How")
KINDS = [
    ("asked", "When rCommander asks", "rCommander opens these questions by itself.", "The question"),
    ("shown", "Shown in the window", "You need no command for these: the window shows them.", "Where you see it"),
    ("omitted", "Not in the window", "These have no way in, each for the reason given.", "Why"),
]

GENERATED = """> Generated by `scripts/keyboard-reference.sh` from the program's own list of keys and commands. Do not
> edit this page by hand.
"""

# The keys whose name in the keymap is no word a keyboard prints, as the pages write them.
READABLE = {
    "ArrowUp": "Up",
    "ArrowDown": "Down",
    "ArrowLeft": "Left",
    "ArrowRight": "Right",
    "PageUp": "PgUp",
    "PageDown": "PgDn",
    "Delete": "Del",
    "Escape": "Esc",
    "ContextMenu": "Menu",
    "NumAdd": "Num +",
    "NumSubtract": "Num -",
    "NumMultiply": "Num *",
    "NumDivide": "Num /",
}

# The keys a chord names by where they sit (crates/rc-engine/src/keymap/physical.rs, written
# `[Code]`), as a German and a US keyboard print them.
PHYSICAL = {
    "Backquote": ("^", "`"),
    "Minus": ("\u00df", "-"),
    "Equal": ("\u00b4", "="),
    "BracketLeft": ("\u00dc", "["),
    "BracketRight": ("Plus", "]"),
    "Semicolon": ("\u00d6", ";"),
    "Quote": ("\u00c4", "'"),
    "Comma": (",", ","),
    "Period": (".", "."),
    "Slash": ("-", "/"),
}


class DataError(ValueError):
    """The data does not fit together."""


def chord(text: str) -> str:
    """A chord as a reader knows it: Ctrl, Alt, Shift, then the key by its READABLE name, one
    character in upper case; a key named by where it sits as a German and a US keyboard print it
    (`Ctrl+[Semicolon]` is `Ctrl+\u00d6 / Ctrl+;`)."""
    modifiers, _, key = text.rpartition("+")
    held = {part.lower() for part in modifiers.split("+") if part}
    if not key:
        raise DataError(f"{text!r} is not a chord")
    unknown = held - {"ctrl", "shift", "alt"}
    if unknown:
        raise DataError(f"{text!r}: unknown modifier {sorted(unknown)}")
    names = [name for name in ("Ctrl", "Alt", "Shift") if name.lower() in held]
    if key.startswith("[") and key.endswith("]"):
        if key[1:-1] not in PHYSICAL:
            raise DataError(f"{text!r}: no key is named {key}")
        german, us = PHYSICAL[key[1:-1]]
        printed = [german] if german == us else [german, us]
        return " / ".join("+".join(names + [shown]) for shown in printed)
    return "+".join(names + [key.upper() if len(key) == 1 else READABLE.get(key, key)])


def cell(text: str) -> str:
    """`text` safe in a table cell.

    Its own, not the other generators' cell(): only the backslash, the backtick and the pipe are
    escaped, so a chord's `*` or `_` (Num *, Shift+_) reads as typed.
    """
    return text.replace("\\", "\\\\").replace("`", "\\`").replace("|", "\\|")


def keys_cell(chords: list[str]) -> str:
    return ", ".join(cell(chord_text) for chord_text in chords)


def load(root: Path, name: str):
    try:
        return json.loads((root / name).read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise DataError(f"{name}: {error}") from error


def label(names: dict, name: str) -> str:
    key = f"keys.{name}"
    if key not in names:
        raise DataError(f"{CATALOGUE}: no {key}")
    return names[key]


def rows_by_name(keymap: list, names: dict) -> list[dict]:
    """The keymap's commands and window keys, one row per name in the order written."""
    rows: list[dict] = []
    for row in keymap:
        if "command" in row:
            name = row.get("name", row["command"])
        elif "window" in row:
            name = row["window"]
        else:
            continue
        keys = chord(row["keys"])
        always = row.get("when") == "always"
        # "terminal": a chord only a terminal has.
        terminal = row.get("when") == "terminal"
        known = next((known for known in rows if known["name"] == name), None)
        if known:
            known["keys"].append(keys)
            known["always"] = known["always"] or always
            known["terminal"] = known["terminal"] or terminal
        else:
            rows.append(
                {
                    "name": name,
                    "keys": [keys],
                    "label": label(names, name),
                    "always": always,
                    "terminal": terminal,
                }
            )
    return rows


def check_groups(rows: list[dict]) -> None:
    """Every name of the keymap stands in one group, and the groups name no other."""
    known = [row["name"] for row in rows]
    placed = [name for _, _, group in GROUPS for name in group]
    problems = [f"{name} stands in no group" for name in known if name not in placed]
    problems += [f"{name} stands in two groups" for name in set(placed) if placed.count(name) > 1]
    problems += [f"{name} is no name of the keymap" for name in {*placed, *MOST_USED} if name not in known]
    if problems:
        raise DataError("scripts/lib/keyboard_reference_groups.py: " + "; ".join(sorted(problems)))


def action(row: dict) -> str:
    where = " (also in a terminal)" if row["always"] else " (only in a terminal)" if row["terminal"] else ""
    return cell(row["label"]) + where


def sentence(text: str) -> str:
    """`text` with a capital first letter, safe in a table cell."""
    return cell(text[:1].upper() + text[1:])


def check_reach(specs: list, keymap: list, reach: list) -> None:
    ids = [spec[0] for spec in specs]
    bound = {row["command"] for row in keymap if "command" in row}
    listed = [row["command"] for row in reach]
    problems = [f"{id_} has no key and no row in {REACH}" for id_ in ids if id_ not in bound and id_ not in listed]
    problems += [f"{id_} has a key: drop its row from {REACH}" for id_ in listed if id_ in bound]
    problems += [f"{id_} is not a command of the registry" for id_ in listed if id_ not in ids]
    problems += [f"{id_} has two rows in {REACH}" for id_ in set(listed) if listed.count(id_) > 1]
    if problems:
        raise DataError("; ".join(sorted(problems)))


def contexts(root: Path) -> str:
    """crates/rc-engine/keymap/contexts.md without its leading comment."""
    try:
        text = (root / CONTEXTS).read_text(encoding="utf-8")
    except OSError as error:
        raise DataError(f"{CONTEXTS}: {error}") from error
    if text.startswith("<!--"):
        text = text[text.index("-->") + 3 :]
    return text.strip() + "\n"


def contents(text: str, level: str) -> str:
    """The headings of `level` in `text` as links in one paragraph, but the one kept for old links."""
    titles = [line[len(level) + 1 :] for line in text.splitlines() if line.startswith(level + " ")]
    titles = [title for title in titles if title != KEPT_HEADING]
    return " \u00b7\n".join(f"[{title}](#{anchor(title)})" for title in titles) + "\n"


def render_keys(keymap: list, names: dict, inside: str) -> str:
    """The page of the keys, `inside` (contexts.md) among them."""
    rows = rows_by_name(keymap, names)
    check_groups(rows)
    by_name = {row["name"]: row for row in rows}

    groups = ""
    for title, lines, group in GROUPS:
        groups += f"\n### {title}\n\n" + (f"{lines}\n\n" if lines else "")
        groups += "| Key | Action | Name |\n| --- | --- | --- |\n"
        for name in group:
            row = by_name[name]
            groups += f"| {keys_cell(row['keys'])} | {action(row)} | `{name}` |\n"

    page = HEADER
    page += "\n## The most important keys\n\n| Key | Action |\n| --- | --- |\n"
    for name in MOST_USED:
        page += f"| {keys_cell(by_name[name]['keys'])} | {action(by_name[name])} |\n"
    page += "\n## All keys\n\n**In the panels:** " + contents(groups, "###")
    page += "\n**In dialogs and windows:** " + contents(inside, "###")
    page += "\n" + KEY_NAMES + "\n" + PANEL_KEYS + groups

    reserved = [row for row in keymap if "reserved" in row]
    if reserved:
        page += "\n## Reserved keys\n\nThese keys do nothing yet.\n\n"
        page += "| Key | Kept for |\n| --- | --- |\n"
        for row in reserved:
            page += f"| {cell(chord(row['keys']))} | {cell(row['reserved'])} |\n"

    page += "\n## Commands without a key\n\n"
    page += "[Commands without a key](commands-without-a-key) says how you reach every other command.\n"
    return page + "\n" + inside + "\n" + GENERATED


def render_commands(specs: list, keymap: list, reach: list, names: dict) -> str:
    """The page of the commands: those without a key by how they are reached, then the others."""
    summaries = {spec[0]: spec[2] for spec in specs}
    reach = sorted(reach, key=lambda row: row["command"])

    def table(rows: list[dict], head: str, how) -> str:
        text = f"\n| Command | {head} | What it does |\n| --- | --- | --- |\n"
        for row in rows:
            text += f"| `{row['command']}` | {how(row)} | {cell(summaries[row['command']])} |\n"
        return text

    def in_palette(row: dict) -> str:
        return f"*{cell(label(names, row['command']))}*" if row.get("palette") else sentence(row["listed"])

    title, lines, head = PALETTE
    listed = [row for row in reach if row.get("palette") or "listed" in row]
    body = f"\n## {title}\n\n{lines}\n" + table(listed, head, in_palette)

    title, lines, head = VIA
    via = [row for row in reach if "via" in row]
    body += f"\n## {title}\n\n{lines}\n"
    known = {target for target, _ in PLACES}
    places = [(place, [row for row in via if row["via"] == target]) for target, place in PLACES]
    places.append((OTHER_PLACES, [row for row in via if row["via"] not in known]))
    for place, found in places:
        if found:
            body += f"\n### {place}\n" + table(found, head, lambda row: sentence(row["how"]))

    shown = len(listed) + len(via)
    for kind, title, lines, head in KINDS:
        found = [row for row in reach if kind in row]
        shown += len(found)
        if found:
            body += f"\n## {title}\n\n{lines}\n" + table(found, head, lambda row, kind=kind: sentence(row[kind]))
    if shown != len(reach):
        raise DataError(f"{REACH}: every row says one way its command is reached")

    keys: dict[str, list[str]] = {}
    for row in keymap:
        if "command" in row:
            keys.setdefault(row["command"], []).append(chord(row["keys"]))
    body += "\n## Commands with a key\n\n"
    body += "What each key does is on [Keyboard shortcuts](keyboard-shortcuts#keys-of-the-panels).\n\n"
    body += "| Command | Keys |\n| --- | --- |\n"
    for command in sorted(keys):
        body += f"| `{command}` | {keys_cell(keys[command])} |\n"

    count = f"\n{len(specs)} commands: {len(keys)} with a key, {len(reach)} without one.\n\n"
    return COMMANDS_HEADER + "\n**On this page:** " + contents(body, "##") + body + count + GENERATED


def render(root: Path) -> dict[str, str]:
    """Both pages, by their path in the wiki."""
    keymap = load(root, KEYMAP)
    names = load(root, CATALOGUE)
    reach = load(root, REACH)
    specs = mcp_coverage.commands(root)
    check_reach(specs, keymap, reach)
    return {
        PAGE: render_keys(keymap, names, contexts(root)),
        COMMANDS_PAGE: render_commands(specs, keymap, reach, names),
    }


def main(argv: list[str]) -> int:
    if len(argv) < 3 or any(arg != "--check" for arg in argv[3:]):
        print("usage: keyboard_reference.py <repo root> <wiki dir> [--check]", file=sys.stderr)
        return 2
    root, wiki = Path(argv[1]), Path(argv[2])
    check = "--check" in argv[3:]
    try:
        pages = render(root)
    except (DataError, OSError, ValueError, KeyError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 2
    if not wiki.is_dir():
        if check:
            print(f"==> no wiki at {wiki}: the keymap data fits, the pages are not checked")
            return 0
        print(f"error: no wiki at {wiki} (set RC_WIKI)", file=sys.stderr)
        return 2
    script = "scripts/keyboard-reference.sh"
    return max([write_or_check(wiki / name, page, check, script) for name, page in pages.items()])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
