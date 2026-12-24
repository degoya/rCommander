"""Write a generated page, or check it is current (RC-120-38); the anchor of a heading.

The last step every page generator shares - mcp_coverage.py, keyboard_reference.py and
settings_reference.py: the rendered page against the file, `--check` without writing.
"""

import re
import sys
from pathlib import Path


def anchor(heading: str) -> str:
    """The id GitHub and GitLab give a heading of plain text."""
    return re.sub(r"[^\w\- ]", "", heading.strip().lower()).replace(" ", "-")


def write_or_check(target: Path, page: str, check: bool, script: str, shown: object = None) -> int:
    """0 when the page is current or written, 1 when `check` finds it stale.

    `script` is the wrapper a stale page names; `shown` how the target is printed (the target
    itself unless given).
    """
    name = target if shown is None else shown
    current = target.read_text(encoding="utf-8") if target.exists() else None
    if check:
        if current != page:
            print(f"{name} is stale: run {script}", file=sys.stderr)
            return 1
        print(f"==> {name} is current")
        return 0
    if current == page:
        print(f"==> {name} was already current")
    else:
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(page, encoding="utf-8")
        print(f"==> wrote {name}")
    return 0
