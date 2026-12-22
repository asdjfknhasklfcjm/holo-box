#!/usr/bin/env bash
# Run manually on the matching SDK host. Never stores a distribution key.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export CI=true
out="output/native"
mkdir -p "$out"
case "$1" in
  android)
    : "Requires a configured Android SDK and NDK."
    export ANDROID_HOME=${ANDROID_HOME:-${ANDROID_SDK_ROOT:-}}
    export NDK_HOME=${NDK_HOME:-${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:-}}}
    test -d "$ANDROID_HOME/platforms"
    test -f "$NDK_HOME/source.properties"
    rustup target add aarch64-linux-android x86_64-linux-android
    if ! test -x src-tauri/gen/android/gradlew; then
      pnpm exec tauri android init --ci --skip-targets-install
    fi
    python3 scripts/prepare-mobile.py android
    pnpm exec tauri android build --ci --apk --aab --target aarch64 x86_64
    # The release must include the lost-renderer handler. Fail closed when
    # a future wry update changes its Kotlin template extension points.
    client=$(find src-tauri/gen/android/app/src -name RustWebViewClient.kt -print -quit)
    test -f "$client" && grep -Fq 'RenderRecovery.gone' "$client" || {
      echo "Missing Holo Box renderer recovery integration"; exit 1
    }
    products=src-tauri/gen/android/app/build/outputs
    apk="$products/apk/universal/release/app-universal-release-unsigned.apk"
    bundle="$products/bundle/universalRelease/app-universal-release.aab"
    test -s "$apk" && test ! -L "$apk" || exit 1
    test -s "$bundle" && test ! -L "$bundle" || exit 1
    bt=$(find "$ANDROID_HOME/build-tools" -name apksigner -type f | sort -V | tail -1)
    test -x "$bt"
    info=$("$(dirname "$bt")/aapt" dump badging "$apk")
    printf '%s\n' "$info" | grep -E '^(package:|native-code:|uses-permission|sdkVersion|targetSdkVersion)'
    HB_PACKAGE_INFO=$info python3 - <<'PY'
import json, os
from pathlib import Path
base=json.loads(Path("src-tauri/tauri.conf.json").read_text())
mobile=json.loads(Path("src-tauri/tauri.android.conf.json").read_text())
android=mobile["bundle"]["android"]
info=os.environ["HB_PACKAGE_INFO"].splitlines()
expected="package: name='{}' versionCode='{}' versionName='{}'".format(mobile['identifier'],android['versionCode'],base['version'])
if not any(line.startswith(expected) for line in info) or "sdkVersion:'{}'".format(android["minSdkVersion"]) not in info:
    raise SystemExit("Incorrect Android package, version or minimum SDK")
if not any("android.permission.ACCESS_LOCAL_NETWORK" in line for line in info):
    raise SystemExit("Missing permission for local device linking on Android 17")
PY
    "$(dirname "$bt")/zipalign" -c -P 16 4 "$apk"
    python3 - "$apk" "$bundle" <<'PY'
import hashlib,struct,sys,zipfile
libraries=[]
for path in sys.argv[1:]:
    with zipfile.ZipFile(path) as apk:
        names = apk.namelist()
        if len(names)!=len(set(names)) or any(n.startswith("META-INF/") and n.upper().endswith((".RSA",".DSA",".EC",".SF")) for n in names):
            sys.exit("Expected an unsigned package without duplicate entries")
        mapping={}
        for abi in ("arm64-v8a", "x86_64"):
            key=("base/" if path.endswith(".aab") else "")+"lib/"+abi+"/libholo_box_lib.so"
            mapping[abi]=hashlib.sha256(apk.read(key)).digest()
        libraries.append(mapping)
        assert not any(p.endswith((".sqlite3", ".exe", ".keystore", ".jks")) or "/media-tools/" in p for p in names)
        for name in (n for n in names if n.endswith(".so")):
            lib = apk.read(name)
            assert lib[:6] == b"\x7fELF\x02\x01", name
            offset, = struct.unpack_from("<Q", lib, 32)
            size, count = struct.unpack_from("<HH", lib, 54)
            segments = [struct.unpack_from("<IIQQQQQQ", lib, offset + i * size) for i in range(count)]
            loads = [s for s in segments if s[0] == 1]
            if not loads or any(s[-1] < 16384 or (s[2] - s[3]) % 16384 for s in loads):
                sys.exit(f"{name} cannot load with 16 KiB pages")
            print(name, "16 KiB ELF alignment checked")
if libraries[0]!=libraries[1]:
    sys.exit("Android APK and app bundle have different native binaries")
PY
    cp "$apk" "$out/Holo-Box-Android-unsigned.apk"
    cp "$bundle" "$out/Holo-Box-Android-unsigned.aab"
    ;;
  ios|ios-device)
    # Signing is opt-in and stays on a Mac with an existing Xcode identity.
    if test "$1" = ios-device; then python3 scripts/check-ios-export.py --preflight; fi
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    if ! test -f src-tauri/gen/apple/project.yml; then
      pnpm exec tauri ios init --ci --skip-targets-install
      # Only regenerate a freshly created project. Existing developer projects
      # can have user-managed signing and custom build phases.
      mkdir -p src-tauri/gen/apple/Sources
      cp src-tauri/portable/ios/PrivacyInfo.xcprivacy src-tauri/gen/apple/Sources/
      (cd src-tauri/gen/apple && xcodegen generate)
    fi
    python3 scripts/prepare-mobile.py ios
    marker=$(mktemp "$out/ios-start.XXXXXXXX")
    trap 'rm -f "$marker"' EXIT
    if test "$1" = ios-device; then
      grep -q 'PrivacyInfo.xcprivacy in Resources' src-tauri/gen/apple/*.xcodeproj/project.pbxproj || {
        echo "Add PrivacyInfo.xcprivacy to the iOS target in Xcode before exporting"; exit 1
      }
      pnpm exec tauri ios build --ci --export-method debugging -t aarch64
      python3 scripts/check-ios-export.py "$marker"
      exit 0
    fi
    pnpm exec tauri ios build --ci --no-sign --archive-only -t aarch64
    bash scripts/collect-ios.sh device "$marker"
    # Intel Xcode hosts can archive a physical arm64 iPhone app but cannot
    # run the arm64 simulator bundle used by our Apple silicon smoke test.
    if test "${GITHUB_ACTIONS:-}" = "true" && test "$(uname -m)" = "x86_64"; then
      echo "Intel host: verified physical iPhone package only."
      exit 0
    fi
    touch "$marker"
    pnpm exec tauri ios build --ci --no-sign --archive-only -t aarch64-sim
    bash scripts/collect-ios.sh simulator "$marker"
    ;;
  *) echo 'Specify android, ios or ios-device' >&2; exit 2 ;;
esac
