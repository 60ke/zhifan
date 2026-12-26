#!/usr/bin/env bash
# Build a local test package, without installing or modifying the host.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
profile=${1:-release}
case "$profile" in
    release) flags=(--release); suffix="" ;;
    debug) flags=(); suffix="~dev" ;;
    *) echo "usage: $0 [release|debug]" >&2; exit 2 ;;
esac
desktop-file-validate packaging/zhifan.desktop
cargo build --locked "${flags[@]}"
target=${CARGO_TARGET_DIR:-target}
version=$(python3 -c 'import tomllib;print(tomllib.load(open("Cargo.toml","rb"))["package"]["version"])')$suffix
arch=$(dpkg --print-architecture)
staging=$(mktemp -d "$target/deb.XXXXXXXX")
trap 'rm -rf -- "$staging"' EXIT
install -Dm755 "$target/$profile/zhifan" "$staging/usr/bin/zhifan"
strip --strip-unneeded "$staging/usr/bin/zhifan"
install -Dm644 packaging/zhifan.desktop "$staging/usr/share/applications/zhifan.desktop"
install -Dm644 assets/zhifan.svg "$staging/usr/share/icons/hicolor/scalable/apps/zhifan.svg"
install -Dm644 LICENSE "$staging/usr/share/doc/zhifan/copyright"
install -Dm644 README.md "$staging/usr/share/doc/zhifan/README.md"
mkdir -p "$staging/DEBIAN"
cat >"$staging/DEBIAN/control" <<CONTROL
Package: zhifan
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: Zhifan contributors <10956315+60ke@users.noreply.github.com>
Homepage: https://github.com/60ke/zhifan
Installed-Size: $(du -sk "$staging/usr" | cut -f1)
Depends: libc6 (>= 2.39), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libvulkan1, libfontconfig1
Recommends: fonts-noto-cjk, wl-clipboard
Description: Zhifan desktop clipboard manager
 Local text and PNG history with search, tags and opt-in MCP access.
CONTROL
chmod 0755 "$staging"
dpkg-deb --root-owner-group -Zxz -z3 --build "$staging" "$target/zhifan_${version}_${arch}.deb"
