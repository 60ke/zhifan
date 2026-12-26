#!/usr/bin/env bash
# Exercise version sorting and source labels without installing anything.
set -euo pipefail
cd "$(dirname "$0")/.."
script="$PWD/packaging/deb-version.sh"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
cp Cargo.toml "$work/"
cd "$work"
export SOURCE_DATE_EPOCH=1700000000
release=$("$script" release)
first=$("$script" debug)
[[ "$first" == "$release~dev.1700000000+local" ]]
dpkg --compare-versions "$release~dev" lt "$first"
git init -q
git add Cargo.toml
git -c user.email=test@example.invalid -c user.name=Test -c commit.gpgsign=false commit -qm test
export SOURCE_DATE_EPOCH=1700000001
second=$("$script" debug)
hash=$(git rev-parse HEAD)
[[ "$second" == "$release~dev.1700000001+git${hash:0:12}" ]]
dpkg --compare-versions "$first" lt "$second"
dpkg --compare-versions "$second" lt "$release"
echo '# changed' >> Cargo.toml
[[ $("$script" debug) == "$release~dev.1700000001+local" ]]
mkdir source
cp Cargo.toml source/
cd source
[[ $("$script" debug) == "$release~dev.1700000001+local" ]]
if SOURCE_DATE_EPOCH=bad "$script" debug 2>/dev/null; then exit 1; fi
echo "Debian version order and source labels OK"
