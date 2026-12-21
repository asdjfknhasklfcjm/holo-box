#!/usr/bin/env bash
set -eu
mode=$1
out=output/native
mkdir -p "$out"
roots=(src-tauri/gen/apple src-tauri/target)
if test -d "$HOME/Library/Developer/Xcode/DerivedData"; then
  roots+=("$HOME/Library/Developer/Xcode/DerivedData")
fi
while IFS= read -r -d '' app; do
  info="$app/Info.plist"
  test -f "$info" || continue
  id=$(plutil -extract CFBundleIdentifier raw -o - "$info" 2>/dev/null || true)
  test "$id" = "com.holobox.mobile" || continue
  exe=$(plutil -extract CFBundleExecutable raw -o - "$info")
  target=$(plutil -extract DTPlatformName raw -o - "$info")
  echo "Checking native product $target $id"
  if [ "$mode" = simulator ]; then
    test "$target" = iphonesimulator || continue
    suffix=Simulator-arm64
  else
    test "$target" = iphoneos || continue
    suffix=Device-unsigned
  fi
  test -s "$app/$exe"
  # These are unsigned products at this point. Never patch a signed distribution.
  cp src-tauri/portable/ios/PrivacyInfo.xcprivacy "$app/PrivacyInfo.xcprivacy"
  plutil -lint "$app/PrivacyInfo.xcprivacy"
  echo "Bundle version $(plutil -extract CFBundleVersion raw -o - "$info") · $(plutil -extract CFBundleShortVersionString raw -o - "$info")"
  lipo -archs "$app/$exe" | grep arm64
  if find "$app" -name '*.sqlite3' -o -name media-tools | grep .; then exit 1; fi
  if [ "$mode" = simulator ]; then
    codesign --force --deep --sign - "$app"
    codesign --verify --deep --strict "$app"
  fi
  ditto -c -k --keepParent "$app" "$out/Holo-Box-iOS-$suffix.zip"
  if [ "$mode" = simulator ] && [ "${CI_SMOKE:-0}" = 1 ]; then
    udid=$(xcrun simctl list devices available -j | python3 -c 'import json,sys; print(next((v["udid"] for group in json.load(sys.stdin)["devices"].values() for v in group if "iPhone" in v["name"]), ""))')
    if test -n "$udid"; then
      xcrun simctl boot "$udid" || true
      xcrun simctl bootstatus "$udid" -b
      xcrun simctl install "$udid" "$app"
      xcrun simctl launch "$udid" "$id"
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
      if [ "$GITHUB_ACTIONS" = "true" ] && [ "$RUNNER_OS" = "macOS" ]; then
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
    else
      echo "No iPhone simulator is installed" >&2
      exit 1
    fi
  fi
  exit 0
done < <(find "${roots[@]}" -type d -name '*.app' -print0)
echo "No matching $mode product found" >&2
exit 1
