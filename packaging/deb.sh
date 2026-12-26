#!/usr/bin/env bash
# Build a local test package, without installing or modifying the host.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
profile=${1:-release}
case "$profile" in
    release) flags=(--release) ;;
    debug) flags=() ;;
    *) echo "usage: $0 [release|debug]" >&2; exit 2 ;;
esac
desktop-file-validate packaging/zhifan.desktop
version=$(packaging/deb-version.sh "$profile")
ZHIFAN_DEB_VERSION="$version" cargo build --locked "${flags[@]}"
target=${CARGO_TARGET_DIR:-target}
app_version=${version%%~dev.*}
if [[ "$profile" == debug ]]; then
    dpkg --compare-versions "$app_version~dev" lt "$version"
    dpkg --compare-versions "$version" lt "$app_version"
fi
arch=$(dpkg --print-architecture)
work=$(mktemp -d "$target/deb.XXXXXXXX")
trap 'rm -rf -- "$work"' EXIT
staging="$work/debian/zhifan"
install -Dm755 "$target/$profile/zhifan" "$staging/usr/bin/zhifan"
strip --strip-unneeded "$staging/usr/bin/zhifan"
install -Dm644 packaging/zhifan.desktop "$staging/usr/share/applications/zhifan.desktop"
install -Dm644 assets/zhifan.svg "$staging/usr/share/icons/hicolor/scalable/apps/zhifan.svg"
install -Dm644 LICENSE "$staging/usr/share/doc/zhifan/copyright"
install -Dm644 README.md "$staging/usr/share/doc/zhifan/README.md"
mkdir -p "$staging/DEBIAN"
# Derive minimum versions from the stripped executable. Keep libraries
# loaded dynamically by GPUI and the graphics backend explicit.
printf 'Source: zhifan\n\nPackage: zhifan\nArchitecture: any\n' >"$work/debian/control"
deps=$(cd "$work" && dpkg-shlibdeps -O debian/zhifan/usr/bin/zhifan | sed -n 's/^shlibs:Depends=//p')
[[ -n "$deps" ]] || { echo "Could not determine shared libraries" >&2; exit 1; }
for lib in libwayland-client0 libvulkan1 libfontconfig1; do
    if [[ ! ", $deps," =~ ", $lib"[[:space:],] ]]; then
        deps+=", $lib"
    fi
done
cat >"$staging/DEBIAN/control" <<CONTROL
Package: zhifan
Version: $version
Section: utils
Priority: optional
Architecture: $arch
Maintainer: Zhifan contributors <10956315+60ke@users.noreply.github.com>
Homepage: https://github.com/60ke/zhifan
Installed-Size: $(du -sk "$staging/usr" | cut -f1)
Depends: $deps
Recommends: fonts-noto-cjk, wl-clipboard
Description: Zhifan desktop clipboard manager
 Local text and PNG history with search, tags and opt-in MCP access.
CONTROL
chmod 0755 "$staging"
name="zhifan_${version}_${arch}.deb"
dpkg-deb --root-owner-group -Zxz -z3 --build "$staging" "$work/$name"
dpkg-deb -x "$work/$name" "$work/check"
actual=$(env -u DISPLAY -u WAYLAND_DISPLAY -u LD_LIBRARY_PATH XDG_DATA_HOME="$(realpath "$work")/data" "$work/check/usr/bin/zhifan" --version)
[[ "$actual" == "zhifan $app_version" ]] || { echo "Package version mismatch" >&2; exit 1; }
[[ "$(dpkg-deb -f "$work/$name" Version)" == "$version" ]]
build=$(env -u DISPLAY -u WAYLAND_DISPLAY -u LD_LIBRARY_PATH XDG_DATA_HOME="$(realpath "$work")/data" "$work/check/usr/bin/zhifan" --build-info)
[[ "$build" == "zhifan $app_version (deb $version)" ]] || { echo "Build metadata mismatch" >&2; exit 1; }
env -u DISPLAY -u WAYLAND_DISPLAY -u LD_LIBRARY_PATH XDG_DATA_HOME="$(realpath "$work")/data" "$work/check/usr/bin/zhifan" --self-test
desktop-file-validate "$work/check/usr/share/applications/zhifan.desktop"
mv "$work/$name" "$target/$name"
(cd "$target" && sha256sum "$name" | tee "$name.sha256")
