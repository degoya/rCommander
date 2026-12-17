#!/usr/bin/env bash
#
# The hardening of the workflows that actionlint does not check (RC-120-37): every checkout of
# .github/ leaves no token in .git/config (`persist-credentials: false`) but one that clones with
# a deploy key (`ssh-key:`) for a push; a gate - `release-channels.sh gate`,
# `release-repositories.sh gate`, `release-publish.sh require-key` - sees only whether its secret
# is set (`secrets.X != ''`), never the secret; a secret is named, never computed
# (`secrets[...]` or `toJSON(secrets)` hands the runner every secret, RC-120-84); and the package job is defined once, in
# package.yml, which ci.yml and release.yml call.
#
# Python's standard library over the lines of the files, no YAML parser: it runs at once.
# check.sh --preflight runs it.
#
#   scripts/tests/workflows.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
# shellcheck source=lib/expect.sh
source "$ROOT/scripts/tests/lib/expect.sh"
cd "$ROOT"

if [[ ! -d .github/workflows ]]; then
    echo "skip .github/workflows is not in this tree"
    finish_tests workflows
    exit 0
fi

# One line per finding, `<file>:<line>: <what>`; nothing when every step keeps to the rules.
findings="$(python3 -I - .github/workflows/*.yml .github/actions/*/action.yml << 'EOF'
import re
import sys

GATES = ("release-channels.sh gate", "release-repositories.sh gate", "release-publish.sh require-key")


def steps(lines):
    """Each step as (first line number, its lines): from `- ` to the next line indented as far."""
    start = None
    indent = 0
    for number, line in enumerate(lines + ["<end>"], 1):
        stripped = line.lstrip(" ")
        depth = len(line) - len(stripped)
        if start is not None and (line == "<end>" or (stripped and depth <= indent)):
            yield start, lines[start - 1 : number - 1]
            start = None
        if stripped.startswith("- ") and ("uses:" in stripped or "name:" in stripped or "run:" in stripped):
            if start is None:
                start, indent = number, depth


for path in sys.argv[1:]:
    with open(path, encoding="utf-8") as handle:
        lines = handle.read().split("\n")
    for number, line in enumerate(lines, 1):
        code = line.split("#", 1)[0]
        if re.search(r"\$\{\{[^}]*\bsecrets\s*(\[|\))|secrets:\s*inherit", code):
            print(f"{path}:{number}: a computed secret hands the runner all of them: {line.strip()}")
    for first, block in steps(lines):
        text = "\n".join(block)
        if re.search(r"uses: actions/checkout@", text):
            if "ssh-key:" not in text and "persist-credentials: false" not in text:
                print(f"{path}:{first}: a checkout keeps its token (persist-credentials: false)")
            if "ssh-key:" in text and "persist-credentials: false" in text:
                print(f"{path}:{first}: a deploy-key checkout for a push cannot drop its credentials")
        if any(gate in text for gate in GATES):
            for line in block:
                if "secrets" in line and "!= ''" not in line:
                    print(f"{path}:{first}: a gate gets a secret, not whether it is set: {line.strip()}")
EOF
)"
expect "every checkout drops its token but a deploy key's, no gate sees a secret, every secret is named" "" "$findings"

# The update key's, the three channels' and the apt and dnf repository's two.
has_pattern="HAS_[A-Z_]+: [$][{][{] secrets[.][A-Z_]+ != '' [}][}]"
expect "release.yml's gates get HAS_ variables" 6 "$(grep -cE "$has_pattern" .github/workflows/release.yml || true)"
# A channel's secret is in its own job alone (RC-120-84): the job each name appears in.
expect "each channel's secret is in its own job alone" \
    "bucket:SCOOP_BUCKET_DEPLOY_KEY tap:HOMEBREW_TAP_DEPLOY_KEY winget:WINGET_TOKEN " \
    "$(awk '/^  [a-z-]+:$/ { job = $1; sub(/:$/, "", job) }
        /^ *#/ { next }
        match($0, /secrets[.](HOMEBREW_TAP_DEPLOY_KEY|SCOOP_BUCKET_DEPLOY_KEY|WINGET_TOKEN)/) {
            print job ":" substr($0, RSTART + 8, RLENGTH - 8)
        }' .github/workflows/release.yml | sort -u | tr '\n' ' ')"
expect "the package job is package.yml's, called by ci.yml and release.yml" \
    ".github/workflows/ci.yml .github/workflows/release.yml " \
    "$(grep -l 'uses: \./\.github/workflows/package\.yml' .github/workflows/*.yml | tr '\n' ' ')"
expect "and neither writes out a package matrix of its own" "" \
    "$(grep -nE 'package: scripts/package-(windows|linux|macos)\.sh' .github/workflows/ci.yml .github/workflows/release.yml || true)"

finish_tests workflows
