#!/bin/bash
# Builds BridgeCraft.app into target/. Needs rsvg-convert (brew install librsvg).
# The app is signed for this Mac only, so it isn't ready to hand to other people.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --release --locked -p bridgecraft -p bridgecraft-mcp
version=$(sed -n 's/^version = "\(.*\)"/\1/p' app/Cargo.toml Cargo.toml | head -1)
app=target/BridgeCraft.app
rm -rf "$app" target/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" target/icon.iconset
cp target/release/bridgecraft "$app/Contents/MacOS/BridgeCraft"
cp target/release/bridgecraft-mcp "$app/Contents/MacOS/bridgecraft-mcp"
cp app/assets/OFL.txt LICENSE "$app/Contents/Resources/"
python3 packaging/notices.py "$app/Contents/Resources/THIRD-PARTY.txt"

# Apple leaves about a tenth of the canvas clear around an icon. Small sizes use the simpler drawing.
for size in 16 32 128 256 512; do
  for scale in 1 2; do
    px=$((size * scale)); art=$((px * 824 / 1024)); edge=$(((px - art) / 2))
    [ "$px" -lt 64 ] && drawing=favicon || drawing=mark
    [ "$scale" = 2 ] && suffix=@2x || suffix=
    rsvg-convert -w "$art" -h "$art" --page-width "$px" --page-height "$px" --left "$edge" --top "$edge" \
      "brand/logo/$drawing.svg" -o "target/icon.iconset/icon_${size}x${size}$suffix.png"
  done
done
iconutil -c icns target/icon.iconset -o "$app/Contents/Resources/BridgeCraft.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>BridgeCraft</string>
  <key>CFBundleIdentifier</key><string>io.github.jasonsutter87.bridgecraft</string>
  <key>CFBundleExecutable</key><string>BridgeCraft</string>
  <key>CFBundleIconFile</key><string>BridgeCraft</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.photography</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSDesktopFolderUsageDescription</key><string>BridgeCraft shows the files in the folders you open.</string>
  <key>NSDocumentsFolderUsageDescription</key><string>BridgeCraft shows the files in the folders you open.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>BridgeCraft shows the files in the folders you open.</string>
  <key>NSRemovableVolumesUsageDescription</key><string>BridgeCraft shows the files on the drives you open.</string>
</dict></plist>
PLIST
plutil -lint -s "$app/Contents/Info.plist"
# Inside first: signing the app covers what is in it.
codesign --force --sign - "$app/Contents/MacOS/bridgecraft-mcp"
codesign --force --sign - "$app"
codesign --verify --strict --deep "$app"
echo "Built $app ($version)"
