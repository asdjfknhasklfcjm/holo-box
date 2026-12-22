#!/usr/bin/env bash
# Select only this build's release archive, never a similarly named product
# from DerivedData, another project, a Debug build or a previous invocation.
set -euo pipefail
mode=$1
marker=$2
out=output/native
archive=src-tauri/gen/apple/build/holo-box_iOS.xcarchive
source_app="$archive/Products/Applications/Holo Box.app"
id=com.holobox.mobile
privacy=src-tauri/portable/ios/PrivacyInfo.xcprivacy
python3 - "$marker" "$archive/Info.plist" <<'PY'
import pathlib, sys
before, current = map(pathlib.Path, sys.argv[1:])
if not current.is_file() or current.stat().st_mtime_ns <= before.stat().st_mtime_ns:
    sys.exit("Expected a new Holo Box Xcode archive from this build")
PY
test -d "$source_app" && test ! -L "$source_app"
mkdir -p "$out"
temp=$(mktemp -d "$out/ios-check.XXXXXXXX")
booted=""
cleanup() {
  if test -n "$booted"; then xcrun simctl shutdown "$booted" || true; fi
  rm -rf "$temp"
}
trap cleanup EXIT
app="$temp/Holo Box.app"
ditto "$source_app" "$app"
info="$app/Info.plist"
read_field() { plutil -extract "$1" raw -o - "$info"; }
test "$(read_field CFBundleIdentifier)" = "$id"
test "$(read_field CFBundleShortVersionString)" = "$(plutil -extract version raw -o - src-tauri/tauri.conf.json)"
test "$(read_field CFBundleVersion)" = "$(plutil -extract bundle.iOS.bundleVersion raw -o - src-tauri/tauri.ios.conf.json)"
exe=$(read_field CFBundleExecutable)
test "$exe" = 'Holo Box'
target=$(read_field DTPlatformName)
case "$mode/$target" in
  simulator/iphonesimulator) suffix=Simulator-arm64 ;;
  device/iphoneos) suffix=Device-unsigned ;;
  *) echo "Wrong iOS platform in $archive" >&2; exit 1 ;;
esac
test -s "$app/$exe"
test -s "$app/Assets.car"
test -n "$(read_field NSLocalNetworkUsageDescription)"
test -n "$(read_field NSCameraUsageDescription)"
sips -s format png "$app/AppIcon60x60@2x.png" --out "$temp/icon.png" >/dev/null
swift scripts/check-app-icon.swift "$temp/icon.png"
test ! -e "$app/embedded.mobileprovision"
# Old locally generated projects may lack the resource phase. Only the
# unsigned copy can be supplemented. Never modify a signed device archive.
if ! test -f "$app/PrivacyInfo.xcprivacy"; then
  if test "${GITHUB_ACTIONS:-}" = true || codesign -d "$app" 2>/dev/null; then
    echo "Missing privacy manifest in the Xcode target" >&2; exit 1
  fi
  cp "$privacy" "$app/PrivacyInfo.xcprivacy"
fi
python3 - "$privacy" "$app/PrivacyInfo.xcprivacy" <<'PY'
import pathlib, plistlib, sys
expected, actual = (plistlib.loads(pathlib.Path(p).read_bytes()) for p in sys.argv[1:])
if expected != actual:
    sys.exit("Different privacy manifest in the Xcode target")
PY
plutil -lint "$app/PrivacyInfo.xcprivacy"
echo "Verified $target $id version $(read_field CFBundleShortVersionString) ($(read_field CFBundleVersion))"
test "$(lipo -archs "$app/$exe")" = arm64
if find "$app" \( -name '*.sqlite3*' -o -name media-tools -o -name collector.json \) | grep .; then exit 1; fi
if [ "$mode" = device ]; then
  mkdir -p "$temp/Payload"
  ditto "$app" "$temp/Payload/Holo Box.app"
  ditto -c -k --norsrc --keepParent "$temp/Payload" "$temp/device.ipa"
  mv "$temp/device.ipa" "$out/Holo-Box-iPhone-unsigned.ipa"
fi
if [ "$mode" = simulator ]; then
  codesign --force --deep --sign - "$app"
  codesign --verify --deep --strict "$app"
fi
ditto -c -k --keepParent "$app" "$temp/$suffix.zip"
mv "$temp/$suffix.zip" "$out/Holo-Box-iOS-$suffix.zip"
if [ "$mode" = simulator ] && [ "${CI_SMOKE:-0}" = 1 ]; then
  python3 scripts/ios-simulator.py > "$temp/simulator"
  udid=$(head -1 "$temp/simulator")
  swift_libs=$(sed -n '2p' "$temp/simulator")
  if test -n "$swift_libs"; then
    export SIMCTL_CHILD_DYLD_FALLBACK_LIBRARY_PATH="$swift_libs"
  fi
  if test -n "$udid"; then
    xcrun simctl boot "$udid"
    booted=$udid
    xcrun simctl bootstatus "$udid" -b
    if xcrun simctl get_app_container "$udid" "$id" data >/dev/null 2>&1; then
      echo "This simulator already has Holo Box data. Refusing to overwrite it." >&2
      exit 1
    fi
    xcrun simctl install "$udid" "$app"
    bash scripts/launch-ios-simulator.sh "$udid" "$id"
    sleep 12
    xcrun simctl io "$udid" screenshot "$out/Simulator-start.png"
    data=$(xcrun simctl get_app_container "$udid" "$id" data)
    find "$data" -name holo-box.sqlite3 -size +0 | grep -q holo-box
    python3 - "$data" <<'PY'
import pathlib,sqlite3,sys
p=next(pathlib.Path(sys.argv[1]).rglob('holo-box.sqlite3'))
con=sqlite3.connect(f"file:{p}?mode=ro", uri=True)
assert con.execute("pragma quick_check").fetchone()==("ok",)
print("SQLite health check passed")
PY
    xcrun simctl terminate "$udid" "$id"
    if [ "${GITHUB_ACTIONS:-}" = "true" ] && [ "${RUNNER_OS:-}" = "macOS" ]; then
      # Isolated simulator only. A malformed collector config must show the
      # recovery screen, never reset the account or terminate on startup.
      profile=$(dirname "$(find "$data" -name holo-box.sqlite3 -type f -print -quit)")
      test -n "$profile" && test "$profile" != "."
      test ! -e "$profile/collector.json"
      printf '{' > "$profile/collector.json"
      xcrun simctl launch "$udid" "$id"
      sleep 4
      xcrun simctl io "$udid" screenshot "$out/Simulator-recovery.png"
      xcrun simctl terminate "$udid" "$id"
      test "$(cat "$profile/collector.json")" = '{'
      rm "$profile/collector.json"
      xcrun simctl launch "$udid" "$id"
      sleep 6
      xcrun simctl io "$udid" screenshot "$out/Simulator-return.png"
      xcrun simctl terminate "$udid" "$id"
    fi
    xcrun simctl shutdown "$udid"
    booted=""
  else
    echo "No iPhone simulator is installed" >&2
    exit 1
  fi
fi
