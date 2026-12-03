#!/usr/bin/env bash
# Build Mis Planos.app around the release binary and pack it in a .dmg
# (with a link to /Applications). macOS only: uses sips, iconutil, plutil,
# codesign and hdiutil.
#
# Usage: packaging/macos/build-dmg.sh <version> <constructcraft binary> <output .dmg>
# Run from the repository root. <version> is the release version without the
# leading "v"; the bundle gets its numeric part (1.2.0-rc.1 -> 1.2.0).
set -euo pipefail

version=${1%%[-+]*}
binary=$2
out=$3

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root="$work/dmg"
app="$root/Mis Planos.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/mybim"
chmod 755 "$app/Contents/MacOS/mybim"
mkdir -p "$app/Contents/Resources/Licenses"
cp LICENSE "$app/Contents/Resources/Licenses/Mis-Planos-GPL.txt"
cp assets/guanacaste/LICENSE "$app/Contents/Resources/Licenses/Guanacaste-3D-MIT.txt"
cp assets/guanacaste/ATTRIBUTION.md "$app/Contents/Resources/Licenses/Guanacaste-3D-assets.md"
cp vendor/accesskit_macos/LICENSE-MIT "$app/Contents/Resources/Licenses/AccessKit-MIT.txt"
cp vendor/accesskit_macos/LICENSE-APACHE "$app/Contents/Resources/Licenses/AccessKit-APACHE.txt"
# The command line (and MCP server) beside the app, when it was built too.
ccad="$(dirname "$binary")/ccad"
if [ -x "$ccad" ]; then cp "$ccad" "$app/Contents/MacOS/ccad"; fi
sed "s/@VERSION@/$version/g" packaging/macos/Info.plist.in > "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
printf 'APPL????' > "$app/Contents/PkgInfo"

# The icon, from the 1024 px application icon.
iconset="$work/MyBIM.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icons/app-icon.png --out "$iconset/icon_${size}x${size}.png" > /dev/null
    double=$((size * 2))
    if [ "$double" -le 1024 ]; then
        sips -z "$double" "$double" assets/icons/app-icon.png --out "$iconset/icon_${size}x${size}@2x.png" > /dev/null
    fi
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/MyBIM.icns"

# Not notarized: an ad-hoc signature seals the bundle, so Apple silicon Macs
# run it and Gatekeeper asks once instead of calling it damaged.
codesign --force --deep --sign - "$app"

ln -s /Applications "$root/Applications"
mkdir -p "$(dirname "$out")"
# hdiutil sizes the image from the folder and now and then fails on CI
# runners with "No space left on device" (the 0.11.0 build did): give it the
# size with room to spare, and try again a few times.
size_mb=$(( $(du -sm "$root" | cut -f1) + 64 ))
for attempt in 1 2 3; do
    if hdiutil create -volname "Mis Planos" -srcfolder "$root" -size "${size_mb}m" -ov -format UDZO "$out"; then
        exit 0
    fi
    echo "hdiutil create failed (attempt $attempt), retrying" >&2
    sleep 10
done
echo "hdiutil create failed" >&2
exit 1
