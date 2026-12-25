#!/bin/bash
# Signs with Apple's certificate and has Apple look at the result ("notarize"), so that a
# Mac opens it without a warning. For the release workflow only; docs/SIGNING.md names the secrets.
#   packaging/sign-mac.sh app    target/BridgeCraft.app     packaging/sign-mac.sh dmg FILE
set -euo pipefail
what=$1; file=${2:-target/BridgeCraft.app}
sign() { codesign --force --options runtime --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$1"; }
notarize() { xcrun notarytool submit "$1" --apple-id "$APPLE_ID" --password "$APPLE_PASSWORD" --team-id "$APPLE_TEAM_ID" --wait --timeout 30m; }

if [ "$what" = app ]; then
  chain="$RUNNER_TEMP/signing.keychain-db"; password=$(uuidgen)
  (umask 077; base64 --decode <<< "$APPLE_CERTIFICATE" > "$RUNNER_TEMP/certificate.p12")
  security create-keychain -p "$password" "$chain"
  security set-keychain-settings -lut 7200 "$chain"
  security unlock-keychain -p "$password" "$chain"
  security import "$RUNNER_TEMP/certificate.p12" -k "$chain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  rm "$RUNNER_TEMP/certificate.p12"
  security set-key-partition-list -S apple-tool:,apple: -s -k "$password" "$chain" > /dev/null
  security list-keychains -d user -s "$chain" login.keychain-db
  # Inside first: signing the app covers what is in it.
  sign "$file/Contents/MacOS/bridgecraft-mcp"; sign "$file"
  ditto -c -k --keepParent "$file" "$RUNNER_TEMP/app.zip"
  notarize "$RUNNER_TEMP/app.zip"
else
  sign "$file"; notarize "$file"
fi
xcrun stapler staple "$file"
[ "$what" = dmg ] || { codesign --verify --strict --deep "$file"; spctl --assess --type execute "$file"; }
