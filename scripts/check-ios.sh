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
xcodegen generate
udid=$(xcrun simctl list devices available -j | python3 -c 'import json,sys; print(next(v["udid"] for group in json.load(sys.stdin)["devices"].values() for v in group if "iPhone" in v["name"] and v["state"]=="Shutdown"))')
test -n "$udid"
xcrun simctl boot "$udid"
trap 'xcrun simctl shutdown "$udid" || true' EXIT
xcrun simctl bootstatus "$udid"
if xcrun simctl get_app_container "$udid" com.holobox.mobile data >/dev/null 2>&1; then
  echo "Refusing to open an existing profile" >&2
  exit 2
fi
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
sleep 2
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
    for platform, key, link, title in [
        ("youtube","M7lc1UVf-VE","https://www.youtube.com/watch?v=","YouTube sample"),
        ("bilibili","BV1qjwPevEHf","https://www.bilibili.com/video/","Bilibili sample"),
    ]:
        item = dict(id=platform+":"+key, platform=platform, kind="video", memberIds=[],
                    title=title, summary="", url=link+key, publisher="Sample", role="official",
                    publishedAt=1740000000, receivedAt=1740000001, youtubeVideoVerified=platform=="youtube")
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
        name = re.match(r"iPhone-(home|menu|calendar|settings|wide|opposite|horizontalmenu|members|return|missing|library|Bilibili|YouTube)",shot.get("suggestedHumanReadableName", ""))
        if name:
            original = folder / Path(shot["exportedFileName"]).name
            if original.read_bytes()[:8] == b'\x89PNG\r\n\x1a\n':
                shutil.copyfile(original,Path(sys.argv[1])/(name[0]+".png"))
                print(name[0])
PY
test "$result" = 0 || exit "$result"
echo "Verified More, calendar, settings, landscape, members and restart on iPhone Simulator"
