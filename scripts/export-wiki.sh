#!/usr/bin/env bash
#
# Exports the user handbook to the public repository's GitHub wiki (RC-100-30). Copied and adapted
# from rDownloader's scripts/export-wiki.sh at commit 26c8592a6.
#
# The handbook is written in the private wiki (~/projects/rcommander.wiki, GitLab form: page
# folders, `home.md`, `_sidebar.md`, links with folder paths). The public one is
# github.com/degoya/rCommander/wiki, whose git repository is rCommander.wiki.git. This script
# takes `git archive HEAD` of the private wiki - its committed state, never an unsaved edit -
# converts it to GitHub-wiki form, refuses a private name (scripts/public-names.txt) outside the
# `wiki/` entries of scripts/public-names-allow.txt, warns about every remaining mention of
# `docs/`, scans it with gitleaks and replaces the tree of a local clone
# of the public wiki with it, keeping that clone's `.git`. The commit is "Handbook for
# <version>", a snapshot: the private wiki's history does not come along. It carries the identity
# set in that clone itself, which has to be the one of the public wiki's last commit (RC-120-98,
# lib/public-identity.sh); --push also wants `gh` signed in as the public repository's owner.
#
# The conversion:
#   * home.md becomes Home.md and _sidebar.md _Sidebar.md (at the root; GitHub's names).
#   * A page link loses its folder path: `(getting-started/installation)` and
#     `(../using/x.md#a)` become `(installation)` and `(x#a)`. GitHub resolves a page by its
#     base name in any folder, so the folders stay - and two pages sharing a base name are
#     refused, because one of them could never be linked.
#   * An image or other file link becomes relative to the wiki root: `../images/a.png` and
#     `images/a.png` both become `images/a.png`, which GitHub serves for every page.
#   * A link to a page, a heading (`page#heading`, `#heading`) or a file that does not exist is
#     refused rather than exported dead, and so is a link to the source repository at a path scripts/public-exclude.txt leaves out - all of
#     docs/ among them.
#   * The GitLab-only `.gitlab/` folder is left out.
#
# Private material stays in the one source, marked, and never leaves it:
#   * A page whose first line is `<!-- private page -->` is left out, and so is every list item
#     of `_sidebar.md` / `_footer.md` that links to it.
#   * The lines from a `<!-- private -->` line to the next `<!-- /private -->` line, both
#     included, are removed from the page. Each marker is a line of its own.
#   * Refused: a public page linking to a private page or to a heading inside a removed section,
#     an unclosed, nested or unopened marker, a page marker below the first line, and any marker
#     text left in the converted tree.
#
# --push publishes the handbook a run without it staged for the same version, even when the
# private wiki has moved on since (a release's stage-public, then its publish-public).
#
# Nothing leaves this machine without --push, and every push is the owner's word. A pre-release
# (`X.Y.Z-beta.N`) is refused: the public handbook describes the stable release and follows the
# next one.
#
# Usage:
#   scripts/export-wiki.sh 0.9.0           # convert, commit into the local clone
#   scripts/export-wiki.sh 0.9.0 --push    # ... and push it
#
# Environment:
#   RC_WIKI                  the private wiki (default: rcommander.wiki beside the main checkout,
#                            found from a worktree too, as scripts/keyboard-reference.sh does)
#   RC_PUBLIC_WIKI_DIR       the local clone (default: ~/projects/rCommander-public.wiki)
#   RC_PUBLIC_WIKI_REMOTE    where to clone it from (default: git@github.com:<RC_PUBLIC_REPO>.wiki.git)
#   RC_PUBLIC_WIKI_BRANCH    the branch GitHub renders (default: master)
#   RC_PUBLIC_REPO, RC_PUBLIC_IDENTITY_CHANGE  as for export-public.sh
#   GITLEAKS                 the gitleaks binary, as for export-public.sh
#   RC_PUBLIC_LOCK_WAIT      seconds to wait for another export in the same clone (default: 600)
#
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# shellcheck source=lib/common.sh
source "$ROOT/scripts/lib/common.sh"
# shellcheck source=lib/public.sh
source "$ROOT/scripts/lib/public.sh"
cd "$ROOT"

WIKI_SRC="$(rc_wiki_dir "$ROOT")"
WIKI_DIR="$PUBLIC_WIKI_DIR"
WIKI_REMOTE="${RC_PUBLIC_WIKI_REMOTE:-git@github.com:$PUBLIC_REPO.wiki.git}"
WIKI_BRANCH="$PUBLIC_WIKI_BRANCH"

VERSION=""
DO_PUSH=0
while [[ $# -gt 0 ]]; do
    case "$1" in
        --push) DO_PUSH=1; shift ;;
        -h|--help) rc_help_from_header "$0"; exit 0 ;;
        -*) echo "unknown argument: $1" >&2; exit 2 ;;
        *)
            [[ -z "$VERSION" ]] || { echo "unexpected argument: $1" >&2; exit 2; }
            VERSION="$1"; shift ;;
    esac
done
if ! rc_release_version "$VERSION"; then
    echo "usage: scripts/export-wiki.sh <version> [--push]" >&2
    exit 2
fi
if rc_is_prerelease "$VERSION"; then
    echo "$VERSION is a pre-release: the public wiki stays on the last stable release until the next one" >&2
    exit 2
fi

SOURCE_COMMIT="$(git -C "$WIKI_SRC" rev-parse --verify --quiet HEAD)" \
    || { echo "$WIKI_SRC is not a git checkout with a commit" >&2; exit 1; }
# --push exports the handbook the run without it staged for this version, not a HEAD a commit to
# the private wiki has moved since (the release's publish-public after its stage-public). The
# record stays in the clone's local config; nothing of it is pushed.
if [[ "$DO_PUSH" -eq 1 ]]; then
    staged="$(git -C "$WIKI_DIR" config --get rc-export.handbook 2> /dev/null || true)"
    if [[ "${staged%% *}" == "$VERSION" && -n "${staged#* }" ]]; then
        SOURCE_COMMIT="$(git -C "$WIKI_SRC" rev-parse --verify --quiet "${staged#* }^{commit}")" \
            || { echo "the handbook staged for $VERSION (${staged#* }) is not in $WIKI_SRC" >&2; exit 1; }
        echo "==> publishing the handbook staged for $VERSION; a run without --push stages a newer one"
    fi
fi
rc_public_find_gitleaks
[[ "$DO_PUSH" -eq 0 ]] || rc_public_account || exit 1

STAGE="$(mktemp -d "${TMPDIR:-/tmp}/rc-wiki-export.XXXXXX")"
trap 'rm -rf "$STAGE"' EXIT

echo "==> exporting the handbook at ${SOURCE_COMMIT:0:12} to a staging tree"
git -C "$WIKI_SRC" archive --format=tar "$SOURCE_COMMIT" | tar -x -C "$STAGE"
rm -rf "${STAGE:?}/.gitlab"

echo "==> converting to GitHub-wiki form"
python3 - "$STAGE" <<'PY'
import os
import posixpath
import re
import sys

root = sys.argv[1]
RENAMES = {"home.md": "Home.md", "_sidebar.md": "_Sidebar.md", "_footer.md": "_Footer.md"}

for old, new in RENAMES.items():
    if os.path.exists(os.path.join(root, old)):
        os.rename(os.path.join(root, old), os.path.join(root, new))

problems = []
LINK = re.compile(r'(!?\[[^\]]*\])\(([^)\s]+)((?:\s+"[^"]*")?)\)')
SCHEME = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")
PAGE_MARK, OPEN, CLOSE = "<!-- private page -->", "<!-- private -->", "<!-- /private -->"
MARKER_TEXT = re.compile(r"<!--\s*/?\s*private\b")
HEADING = re.compile(r"^#{1,6}\s+(.*?)\s*#*\s*$")
LIST_ITEM = re.compile(r"^\s*[-*+]\s")


def markdown_files():
    for directory, _, files in os.walk(root):
        for name in sorted(files):
            if name.endswith(".md"):
                full = os.path.join(directory, name)
                yield posixpath.relpath(full, root).replace(os.sep, "/"), full


def stem_of(path):
    return posixpath.splitext(posixpath.basename(path))[0].lower()


def anchor(heading):
    # GitHub's heading id: the text a link shows, lower case, punctuation dropped, spaces hyphens.
    shown = LINK.sub(lambda m: m.group(1).lstrip("!")[1:-1], heading)
    return re.sub(r"[^\w\- ]", "", shown.strip().lower()).replace(" ", "-")


# Private pages go first, so nothing below can see them as pages.
private_pages = {}  # lower-case base name -> path relative to the root
for relative, full in list(markdown_files()):
    with open(full, encoding="utf-8") as handle:
        if handle.readline().strip() == PAGE_MARK:
            private_pages[stem_of(relative)] = relative
            os.remove(full)


def private_page(target):
    if target.startswith("#") or SCHEME.match(target):
        return None
    path = target.partition("#")[0]
    if posixpath.splitext(path)[1] not in ("", ".md"):
        return None
    return private_pages.get(stem_of(path))


# Then the private sections, remembering the heading ids that went with them.
removed_anchors = {}  # lower-case base name -> ids no longer on the page
anchors = {}  # lower-case base name -> ids on the page, a repeated heading's `-1`, `-2` among them
sections = 0
for relative, full in markdown_files():
    with open(full, encoding="utf-8") as handle:
        lines = handle.read().split("\n")
    key = stem_of(relative)
    out, opened, joined, fenced, kept, gone = [], 0, False, False, {}, set()
    for number, line in enumerate(lines, 1):
        text = line.strip()
        if text == PAGE_MARK:
            problems.append(f"{relative}:{number}: {PAGE_MARK} counts only as the first line")
            continue
        if text == OPEN:
            if opened:
                problems.append(f"{relative}:{number}: private section opened inside the one from line {opened}")
            else:
                opened = number
            continue
        if text == CLOSE:
            if not opened:
                problems.append(f"{relative}:{number}: {CLOSE} without an open private section")
            else:
                opened, joined, sections = 0, True, sections + 1
            continue
        if text.startswith(("```", "~~~")):
            fenced = not fenced
        heading = None if fenced else HEADING.match(line)
        if opened:
            if heading:
                gone.add(anchor(heading.group(1)))
            continue
        if heading:
            name = anchor(heading.group(1))
            kept[name] = kept.get(name, 0) + 1
        if MARKER_TEXT.search(line):
            # The markers never reach the public wiki, not even quoted in a sentence.
            problems.append(f"{relative}:{number}: marker text outside a marker line would be published")
        if key in ("_sidebar", "_footer") and LIST_ITEM.match(line) \
                and any(private_page(m.group(2)) for m in LINK.finditer(line)):
            continue
        # One blank line where a section stood, not two.
        if joined and not text and out and not out[-1].strip():
            continue
        joined = False
        out.append(line)
    if opened:
        problems.append(f"{relative}:{opened}: private section never closed")
    if joined or len(out) < len(lines):
        # A section at the end would otherwise leave the page without its final newline.
        while out and not out[-1].strip():
            out.pop()
        out.append("")
    removed_anchors[key] = gone - kept.keys()
    anchors[key] = {f"{name}-{at}" if at else name for name, times in kept.items() for at in range(times)}
    with open(full, "w", encoding="utf-8") as handle:
        handle.write("\n".join(out))

pages = {}  # lower-case base name -> path relative to the root
for relative, _ in markdown_files():
    key = stem_of(relative)
    if key in pages:
        problems.append(f"two pages share the base name {posixpath.basename(relative)[:-3]!r}: {pages[key]} and {relative}")
    pages[key] = relative


def refuse_anchor(page, key, fragment, target):
    if fragment and fragment.lower() in removed_anchors.get(key, ()):
        problems.append(f"{page}: link into a private section: {target}")
    elif fragment and fragment not in anchors.get(key, ()):
        problems.append(f"{page}: link to a heading that does not exist: {target}")


def convert(page, target):
    if SCHEME.match(target):
        return target
    path, _, fragment = target.partition("#")
    if not path:
        refuse_anchor(page, stem_of(page), fragment, target)
        return target
    hidden = private_page(target)
    if hidden:
        problems.append(f"{page}: link to the private page {hidden}: {target}")
        return target
    base = posixpath.basename(path)
    stem, extension = posixpath.splitext(base)
    if extension in ("", ".md"):
        found = pages.get(stem.lower())
        if found is None:
            problems.append(f"{page}: link to a page that does not exist: {target}")
            return target
        refuse_anchor(page, stem.lower(), fragment, target)
        return posixpath.basename(found)[:-3] + ("#" + fragment if fragment else "")
    resolved = posixpath.normpath(posixpath.join(posixpath.dirname(page), path))
    if resolved.startswith("../") or not os.path.isfile(os.path.join(root, resolved)):
        problems.append(f"{page}: link to a file that does not exist: {target}")
        return target
    return resolved + ("#" + fragment if fragment else "")


for page in sorted(pages.values()):
    full = os.path.join(root, page)
    with open(full, encoding="utf-8") as handle:
        lines = handle.read().split("\n")
    # Links are rewritten per run of prose between code fences, not per line: a link whose
    # text wraps (`[the diagnostics\nlog](../operating/...)`) was missed line by line and reached
    # GitHub as a dead folder link (first real export, 2026-09-25).
    out, prose, fenced = [], [], False

    def flush():
        if prose:
            out.append(LINK.sub(
                lambda m: f"{m.group(1)}({convert(page, m.group(2))}{m.group(3)})",
                "\n".join(prose),
            ))
            prose.clear()

    for line in lines:
        fence = line.lstrip().startswith(("```", "~~~"))
        if fenced or fence:
            flush()
            out.append(line)
            if fence:
                fenced = not fenced
        else:
            prose.append(line)
    flush()
    with open(full, "w", encoding="utf-8") as handle:
        handle.write("\n".join(out))

if problems:
    print("!! the handbook cannot be exported as it is:", file=sys.stderr)
    for problem in problems:
        print("   " + problem, file=sys.stderr)
    sys.exit(1)
print(f"    {len(pages)} pages converted; left out: {len(private_pages)} private pages, "
      f"{sections} private sections")
PY

# The handbook is public; the developer documentation under docs/ and whatever else
# scripts/public-exclude.txt names is not, so a link to it would be dead on GitHub.
rc_public_check_links "$STAGE" "$ROOT/scripts/public-exclude.txt" --wiki
rc_public_check_names "$STAGE" --wiki
rc_public_scan "$STAGE"

# A path into docs/ named in prose is no link, but the reader cannot follow it either.
echo "==> mentions of docs/ that remain (a warning, not a refusal)"
warnings="$(cd "$STAGE" && { grep -rnE '(^|[^[:alnum:]_/.-])docs/' --include='*.md' . || true; })"
if [[ -n "$warnings" ]]; then
    echo "WARNING: $(wc -l <<< "$warnings") line(s) of the handbook name docs/:"
    while IFS= read -r line; do echo "    $line"; done <<< "$warnings"
else
    echo "    none"
fi

rc_public_prepare_clone "$WIKI_DIR" "$WIKI_REMOTE" "$WIKI_BRANCH"
rc_public_identity "$WIKI_DIR" "origin/$WIKI_BRANCH" || exit 1
rc_public_replace_tree "$WIKI_DIR" "$STAGE"

if pub rev-parse --verify --quiet HEAD > /dev/null && pub diff --cached --quiet HEAD; then
    echo "==> the public wiki already carries exactly this handbook"
else
    pub_as_author commit --quiet -m "Handbook for $VERSION"
    echo "==> committed $(pub rev-parse --short HEAD) on $WIKI_BRANCH"
fi
# Staged by an earlier run, it may carry another identity; refused here, before the chain's tag.
# A handbook the public wiki has already is as it is.
[[ "$(pub rev-parse HEAD)" == "$(pub rev-parse --verify --quiet "origin/$WIKI_BRANCH")" ]] \
    || rc_public_verify_identity "$WIKI_DIR" HEAD || exit 1
pub config rc-export.handbook "$VERSION $SOURCE_COMMIT"

if [[ "$DO_PUSH" -eq 1 ]]; then
    rc_public_verify_push HEAD
    # 4 is a refused push alone, everything before it green: the release chain hands it over.
    pub_push origin "$WIKI_BRANCH" || { echo "!! the push of $WIKI_BRANCH was refused" >&2; exit 4; }
    echo "==> pushed $WIKI_BRANCH to $WIKI_REMOTE"
else
    echo "==> not pushed. Publish with: git -C $WIKI_DIR push origin $WIKI_BRANCH"
fi
