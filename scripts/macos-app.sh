#!/usr/bin/env bash
# Package Rustyard as a universal macOS app bundle.
#
#   scripts/macos-app.sh <version> <aarch64 binary> <x86_64 binary> <out dir>
#
# Writes <out dir>/Rustyard-<version>-macos-universal.zip (Rustyard.app) and
# its .sha256 file. The bundle is ad-hoc signed; it is not notarized.
set -euo pipefail

version=${1:?version, for example v0.3.1}
arm=${2:?aarch64-apple-darwin binary}
intel=${3:?x86_64-apple-darwin binary}
out=${4:?output directory}

root=$(cd "$(dirname "$0")/.." && pwd)
plain=${version#v}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app=$work/Rustyard.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

# One binary for both architectures.
lipo -create -output "$app/Contents/MacOS/rustyard" "$arm" "$intel"

# Icon: the logo is 256 px, so larger slots reuse the largest image.
iconset=$work/Rustyard.iconset
mkdir "$iconset"
logo=$root/crates/rustyard/assets/logo-256.png
for size in 16 32 128 256; do
  sips -z "$size" "$size" "$logo" --out "$iconset/icon_${size}x${size}.png" > /dev/null
  double=$((size * 2))
  [ "$double" -gt 256 ] && double=256
  sips -z "$double" "$double" "$logo" --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Rustyard.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Rustyard</string>
  <key>CFBundleDisplayName</key><string>Rustyard</string>
  <key>CFBundleIdentifier</key><string>io.github.rustyardorg.rustyard</string>
  <key>CFBundleExecutable</key><string>rustyard</string>
  <key>CFBundleIconFile</key><string>Rustyard</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${plain}</string>
  <key>CFBundleVersion</key><string>${plain}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSHumanReadableCopyright</key><string>MIT License</string>
</dict>
</plist>
PLIST
plutil -lint "$app/Contents/Info.plist" > /dev/null

codesign --force --deep --sign - "$app"
codesign --verify --strict "$app"

mkdir -p "$out"
asset=Rustyard-$version-macos-universal.zip
ditto -c -k --keepParent "$app" "$out/$asset"
(cd "$out" && shasum -a 256 "$asset" > "$asset.sha256")
echo "$out/$asset"
