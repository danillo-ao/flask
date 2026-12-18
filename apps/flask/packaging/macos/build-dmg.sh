#!/usr/bin/env bash
# Builds target/dist/Flask-<version>.dmg (ADR-0005, ADR-0007).
# Signing and notarization run only when the variables below are set:
#   FLASK_SIGN_IDENTITY  e.g. "Developer ID Application: Nome (TEAMID)"
#   FLASK_NOTARY_PROFILE profile created with `xcrun notarytool store-credentials`
set -euo pipefail
cd "$(dirname "$0")/../.."

version=$(cargo pkgid | sed 's/.*[#@]//')
dist=target/dist
app=$dist/Flask.app
rm -rf "$dist" && mkdir -p "$app/Contents/MacOS"

cargo build --release
cp target/release/flask "$app/Contents/MacOS/flask"
sed "s/__VERSION__/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

if [[ -n "${FLASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$FLASK_SIGN_IDENTITY" "$app"
fi

dmg=$dist/Flask-$version.dmg
stage=$(mktemp -d)
cp -R "$app" "$stage/" && ln -s /Applications "$stage/Applications"
hdiutil create -volname "Flask" -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
rm -rf "$stage"

if [[ -n "${FLASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$FLASK_SIGN_IDENTITY" "$dmg"
  if [[ -n "${FLASK_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "$dmg" --keychain-profile "$FLASK_NOTARY_PROFILE" --wait
    xcrun stapler staple "$dmg"
  fi
fi
echo "$dmg"
