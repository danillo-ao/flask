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
rm -rf "$dist" && mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"

cargo build --release
cp target/release/flask "$app/Contents/MacOS/flask"
sed "s/__VERSION__/$version/g" packaging/macos/Info.plist > "$app/Contents/Info.plist"

# Dock/Finder icon, built from the same PNG the window uses at runtime.
iconset=$(mktemp -d)/Flask.iconset && mkdir -p "$iconset"
for s in 16 32 128 256 512; do
  sips -z $s $s assets/app-icon.png --out "$iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) assets/app-icon.png --out "$iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Flask.icns"

if [[ -n "${FLASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --options runtime --timestamp --sign "$FLASK_SIGN_IDENTITY" "$app"
fi

dmg=$dist/Flask-$version.dmg
stage=$(mktemp -d)
cp -R "$app" "$stage/" && ln -s /Applications "$stage/Applications"

# Install window: background drawn from theme.rs, icons laid out over it by Finder. Points;
# dmg-background.swift draws to the same numbers. The drawing fills the top 400 pt: Finder's tab
# bar, when the user shows it, takes 40 pt of the window, so the last 40 pt are plain ground.
win_w=640 win_h=440 icon=128 icon_y=184 flask_x=176 apps_x=464
mkdir "$stage/.background"
swift packaging/macos/dmg-background.swift "$stage/.background/bg" $win_w $win_h $icon $icon_y $flask_x $apps_x
tiffutil -cathidpicheck "$stage/.background/bg.png" "$stage/.background/bg@2x.png" \
  -out "$stage/.background/background.tiff" 2>/dev/null
rm "$stage/.background/"bg*.png

# Finder only stores a window layout on a mounted, writable volume, found by its name.
vol=/Volumes/Flask
[[ ! -e $vol ]] || { echo "build-dmg: ejete o volume Flask montado antes de gerar o .dmg" >&2; exit 1; }
rw=$(mktemp -d)/Flask-rw.dmg
hdiutil create -volname "Flask" -srcfolder "$stage" -fs HFS+ -format UDRW "$rw" >/dev/null
rm -rf "$stage"
hdiutil attach -readwrite -noverify -noautoopen "$rw" >/dev/null
detach() { for _ in 1 2 3 4 5; do hdiutil detach "$vol" -quiet && return; sleep 1; done; hdiutil detach "$vol" -force; }
trap 'hdiutil detach "$vol" -force -quiet' EXIT

# Window bounds include the title bar (28 pt); positions are icon centres in the content area.
osascript <<EOF || { echo "build-dmg: o Finder recusou o layout; permita o controle do Finder em Ajustes do Sistema > Privacidade e Segurança > Automação" >&2; exit 1; }
tell application "Finder"
  tell disk "Flask"
    open
    set win to container window
    set current view of win to icon view
    set toolbar visible of win to false
    set statusbar visible of win to false
    set pathbar visible of win to false
    set bounds of win to {200, 120, 200 + $win_w, 120 + $win_h + 28}
    set opts to icon view options of win
    set arrangement of opts to not arranged
    set icon size of opts to $icon
    -- Finder's own names are black over a picture; small, on the black bench, they vanish.
    set label position of opts to bottom
    set text size of opts to 10
    set background picture of opts to file ".background:background.tiff"
    set position of item "Flask.app" of win to {$flask_x, $icon_y}
    set position of item "Applications" of win to {$apps_x, $icon_y}
    update without registering applications
    delay 1
    close
  end tell
end tell
EOF
for _ in $(seq 20); do [[ -f $vol/.DS_Store ]] && break; sleep 0.5; done
[[ -f $vol/.DS_Store ]] || { echo "build-dmg: o Finder não gravou o layout da janela" >&2; exit 1; }
rm -rf "$vol/.fseventsd"
detach
trap - EXIT
hdiutil convert "$rw" -format UDZO -imagekey zlib-level=9 -ov -o "$dmg" >/dev/null
rm -f "$rw"

if [[ -n "${FLASK_SIGN_IDENTITY:-}" ]]; then
  codesign --force --timestamp --sign "$FLASK_SIGN_IDENTITY" "$dmg"
  if [[ -n "${FLASK_NOTARY_PROFILE:-}" ]]; then
    xcrun notarytool submit "$dmg" --keychain-profile "$FLASK_NOTARY_PROFILE" --wait
    xcrun stapler staple "$dmg"
  fi
fi
echo "$dmg"
