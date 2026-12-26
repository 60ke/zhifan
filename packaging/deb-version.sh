#!/usr/bin/env bash
# Print a Debian version. Run from the source root, including for source ZIPs.
set -euo pipefail
version=$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')
case "${1:-}" in
    release) echo "$version"; exit 0 ;;
    debug) ;;
    *) echo "usage: $0 release|debug" >&2; exit 2 ;;
esac
stamp=${SOURCE_DATE_EPOCH-$(date +%s)}
[[ "$stamp" =~ ^[0-9]{1,12}$ ]] || { echo "Invalid SOURCE_DATE_EPOCH" >&2; exit 1; }
# Never label a source archive with its enclosing checkout's revision.
source=local
if [[ -e .git ]] && revision=$(git rev-parse --verify HEAD 2>/dev/null) &&
    changes=$(git status --porcelain --untracked-files=normal 2>/dev/null) &&
    [[ -z "$changes" ]]; then
    source="git${revision:0:12}"
fi
echo "$version~dev.$stamp+$source"
