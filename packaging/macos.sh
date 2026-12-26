#!/usr/bin/env bash
# Local, ad-hoc signed application for the current Mac architecture.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Darwin ]] || { echo 'Requires macOS and Xcode' >&2; exit 1; }
cargo build --locked --release
target=${CARGO_TARGET_DIR:-target}
stage=$(mktemp -d "$target/zhifan.XXXXXXXX")
app="$stage/知返.app"
contents="$app/Contents"
icons="$stage/zhifan.iconset"
mkdir -p "$contents/MacOS" "$contents/Resources" "$icons"
install -m755 "$target/release/zhifan" "$contents/MacOS/zhifan"
install -m644 README.md LICENSE "$contents/Resources/"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" design/B0.png --out "$icons/icon_${size}x${size}.png" >/dev/null
  double=$((size*2))
  sips -z "$double" "$double" design/B0.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$contents/Resources/zhifan.icns"
version=$(awk -F'"' '/^version = /{print $2;exit}' Cargo.toml)
cat >"$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.github.60ke.zhifan</string>
<key>CFBundleName</key><string>知返</string>
<key>CFBundleExecutable</key><string>zhifan</string>
<key>CFBundleIconFile</key><string>zhifan.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
name="zhifan-macos-$(uname -m).zip"
ditto -c -k --keepParent "$app" "$stage/$name"
check=$(mktemp -d "$stage/check.XXXXXXXX")
trap 'rm -rf -- "$check"' EXIT
ditto -x -k "$stage/$name" "$check"
codesign --verify --strict "$check/知返.app"
actual=$("$check/知返.app/Contents/MacOS/zhifan" --version)
[[ "$actual" == "zhifan $version" ]] || { echo "Package version mismatch" >&2; exit 1; }
"$check/知返.app/Contents/MacOS/zhifan" --self-test
if [[ -n ${ZHIFAN_NATIVE_REVISION:-} ]]; then
  build=$("$check/知返.app/Contents/MacOS/zhifan" --build-info)
  [[ "$build" == "zhifan $version (git ${ZHIFAN_NATIVE_REVISION:0:12})" ]] || { echo "Wrong commit" >&2; exit 1; }
fi
(cd "$stage" && shasum -a 256 "$name" | tee "$name.sha256")
echo "$stage"
