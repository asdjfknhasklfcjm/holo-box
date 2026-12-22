#!/usr/bin/env bash
# A throwaway XCTest host drives the unmodified simulator build via accessibility.
set -euo pipefail
test "$GITHUB_ACTIONS" = true && test "$RUNNER_OS" = macOS || exit 2
test -d "$RUNNER_TEMP"
src="$PWD"
out="$src/output/native"
archive="$out/Holo-Box-iOS-Simulator-arm64.zip"
test -s "$archive"
test "$(shasum -a 256 "$archive" | cut -d ' ' -f1)" = "$HB_CI_SIM_HASH"
cd "$(mktemp -d "$RUNNER_TEMP/iphone.XXXXXXXX")"
ditto -x -k "$archive" .
app="Holo Box.app"
test "$(plutil -extract CFBundleIdentifier raw -o - "$app/Info.plist")" = com.holobox.mobile
test "$(plutil -extract DTPlatformName raw -o - "$app/Info.plist")" = iphonesimulator
codesign --verify --deep --strict "$app"
mkdir Host Tests
cp "$src/scripts/ios-smoke.swift" Tests/
cat > Host/Host.swift <<'SWIFT'
import UIKit
@main final class Host: UIResponder, UIApplicationDelegate {
    var window: UIWindow?
}
SWIFT
cat > project.yml <<'YAML'
name: HoloTest
options:
  deploymentTarget:
    iOS: "16.0"
settings:
  base:
    GENERATE_INFOPLIST_FILE: YES
    SWIFT_VERSION: "5.0"
targets:
  Host:
    type: application
    platform: iOS
    sources: [Host]
    settings:
      PRODUCT_BUNDLE_IDENTIFIER: com.holobox.qahost
  Flow:
    type: bundle.ui-testing
    platform: iOS
    sources: [Tests]
    dependencies:
      - target: Host
    settings:
      PRODUCT_BUNDLE_IDENTIFIER: com.holobox.qahost.tests
      TEST_TARGET_NAME: Host
schemes:
  PhoneFlow:
    build:
      targets:
        Host: all
        Flow: [test]
    test:
      targets: [Flow]
YAML
python3 "$src/scripts/ios-simulator.py" > simulator
udid=$(head -1 simulator)
swift_libs=$(sed -n '2p' simulator)
if test -n "$swift_libs"; then
  export SIMCTL_CHILD_DYLD_FALLBACK_LIBRARY_PATH="$swift_libs"
  echo 'Configured iOS 18.5 simulator Swift WebKit library directory'
fi
python3 -c 'import json,sys; print("let simulatorSwiftPath = "+json.dumps(sys.argv[1], ensure_ascii=False))' "$swift_libs" > Tests/Simulator.swift
xcodegen generate
test -n "$udid"
xcrun simctl boot "$udid"
finish() {
  local rc=$?
  if [ "$rc" -ne 0 ]; then
    # Only the new empty simulator on the CI host. Keep failure evidence even
    # when the system cannot launch the app before the UI test starts.
    xcrun simctl io "$udid" screenshot "$out/iPhone-diagnostic.png" || true
    xcrun simctl spawn "$udid" log show --last 5m --style compact --predicate \
      '(process == "Holo Box" OR eventMessage CONTAINS "com.holobox.mobile") AND (messageType == error OR messageType == fault OR eventMessage CONTAINS "watchdog" OR eventMessage CONTAINS "termination")' | tail -30 | cut -c1-300 || true
    python3 - <<'PY' || true
import json, pathlib
folder = pathlib.Path.home() / 'Library/Logs/DiagnosticReports'
for path in sorted(folder.glob('Holo Box*.ips'))[-2:]:
    report=json.loads(path.read_text().split('\n',1)[1])
    for key in ['exception','termination','asi']:
        print(key, str(report.get(key))[:600])
    for thread in report.get("threads",[]):
        if thread.get("triggered"):
            print([f.get("symbol",f.get("imageOffset")) for f in thread["frames"][:12]])
PY
  fi
  xcrun simctl shutdown "$udid" || true
}
trap finish EXIT
xcrun simctl bootstatus "$udid"
if xcrun simctl get_app_container "$udid" com.holobox.mobile data >/dev/null 2>&1; then
  echo "Refusing to open an existing profile" >&2
  exit 2
fi
# Boot completion can precede SpringBoard becoming responsive on a cold CI
# host. Wait for the simulator to open its own Settings before cold launching.
xcrun simctl launch "$udid" com.apple.Preferences
sleep 4
xcrun simctl terminate "$udid" com.apple.Preferences || true
xcrun simctl install "$udid" "$app"
# Only ever seed the disposable simulator just installed above. Make the app
# create its own schema first. No test mode or sample data ships in the IPA.
bash "$src/scripts/launch-ios-simulator.sh" "$udid" com.holobox.mobile -AppleLanguages '(en)' -AppleLocale en_US
profile=$(xcrun simctl get_app_container "$udid" com.holobox.mobile data)
test -d "$profile" && test -n "$profile" || exit 2
for round in {1..20}; do
  [ -n "$(find "$profile" -name holo-box.sqlite3 -print -quit)" ] && break
  sleep 1
done
sleep 10
xcrun simctl io "$udid" screenshot "$out/iPhone-first-open.png"
xcrun simctl terminate "$udid" com.holobox.mobile
python3 - "$profile" <<'PY'
from pathlib import Path
import json, sqlite3, sys
root = Path(sys.argv[1]).resolve(strict=True)
assert "CoreSimulator" in root.parts and "Application" in root.parts
db, = root.rglob("holo-box.sqlite3")
assert db.resolve().is_relative_to(root)
with sqlite3.connect(db.as_uri()+"?mode=rw", uri=True) as conn:
    assert conn.execute("SELECT count(*) FROM bookmarks").fetchone()[0] == 0
    for platform, key, link, title, kind in [
        ("youtube","tMXPRujJZO8","https://www.youtube.com/watch?v=","YouTube sample","video"),
        ("bilibili","BV1qjwPevEHf","https://www.bilibili.com/video/","Bilibili sample","video"),
        ("youtube","rFjiBE-W0OY","https://www.youtube.com/shorts/","Short sample","short"),
    ]:
        item = dict(id=platform+":"+key, platform=platform, kind=kind, memberIds=[],
                    title=title, summary="", url=link+key, publisher="Sample", role="official",
                    publishedAt=1740000000, receivedAt=1740000001,
                    youtubeVideoVerified=platform=="youtube" and kind=="video")
        # Use an actual classified record, as the normal bookmark flow does.
        # Otherwise a fresh unclassified feed row can mask a bookmark-only Short.
        if platform=="youtube":
            conn.execute("INSERT OR REPLACE INTO activities(id,published,received,data) VALUES (?,?,?,?)",
                         (item["id"],item["publishedAt"],item["receivedAt"],json.dumps(item)))
        conn.execute("INSERT INTO bookmarks(activity_id,data) VALUES (?,?)",(item["id"],json.dumps(item)))
PY
result=0
xcodebuild -quiet test -project HoloTest.xcodeproj -scheme PhoneFlow -destination "platform=iOS Simulator,id=$udid" \
  -parallel-testing-enabled NO -derivedDataPath "$PWD/Derived" -resultBundlePath Report.xcresult || result=$?
if [ "$result" != 0 ]; then
  xcrun simctl io "$udid" screenshot "$out/iPhone-failure.png"
  xcrun xcresulttool get test-results summary --path Report.xcresult | python3 -c '
import json,sys
for test in json.load(sys.stdin).get("testFailures", []):
    print(test.get("failureText","")[:160])'
fi
xcrun xcresulttool export attachments --path Report.xcresult --output-path Attachments
python3 - "$out" <<'PY'
import sys, json, shutil, re
from pathlib import Path
folder = Path("Attachments")
for test in json.loads((folder/"manifest.json").read_text()):
    for shot in test.get("attachments", []):
        name = re.match(r"iPhone-(home|menu|calendar|settings|wide|opposite|horizontalmenu|members|return|missing|library|official|(?:Bilibili|YouTube|Shorts)(?:-ready|-played|-later)?)",shot.get("suggestedHumanReadableName", ""))
        if name:
            original = folder / Path(shot["exportedFileName"]).name
            if original.read_bytes()[:8] == b'\x89PNG\r\n\x1a\n':
                shutil.copyfile(original,Path(sys.argv[1])/(name[0]+".png"))
                print(name[0])
PY
test "$result" = 0 || exit "$result"
echo "Verified More, calendar, settings, landscape, members and restart on iPhone Simulator"
