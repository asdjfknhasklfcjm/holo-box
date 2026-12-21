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
    apk=$(find "$products/apk" -type f -iname '*release*.apk' | head -1)
    bundle=$(find "$products/bundle" -type f -iname '*release*.aab' | head -1)
    test -n "$apk"
    test -n "$bundle"
    cp "$apk" "$out/Holo-Box-Android-unsigned.apk"
    cp "$bundle" "$out/Holo-Box-Android-unsigned.aab"
    bt=$(find "$ANDROID_HOME/build-tools" -name apksigner -type f | sort -V | tail -1)
    test -x "$bt"
    "$(dirname "$bt")/aapt" dump badging "$apk" | grep -E '^(package:|native-code:|uses-permission|sdkVersion|targetSdkVersion)'
    "$(dirname "$bt")/zipalign" -c -P 16 4 "$apk"
    python3 - "$apk" "$bundle" <<'PY'
import struct,sys,zipfile
for path in sys.argv[1:]:
    with zipfile.ZipFile(path) as apk:
        names = apk.namelist()
        for abi in ("arm64-v8a", "x86_64"):
            assert any(p.endswith("lib/"+abi+"/libholo_box_lib.so") for p in names), abi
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
PY
    ;;
  ios)
    rustup target add aarch64-apple-ios aarch64-apple-ios-sim
    if ! test -f src-tauri/gen/apple/project.yml; then
      pnpm exec tauri ios init --ci --skip-targets-install
    fi
    python3 scripts/prepare-mobile.py ios
    pnpm exec tauri ios build --ci --no-sign --archive-only -t aarch64
    bash scripts/collect-ios.sh device
    pnpm exec tauri ios build --ci --no-sign --archive-only -t aarch64-sim
    bash scripts/collect-ios.sh simulator
    ;;
  *) echo 'Specify android or ios' >&2; exit 2 ;;
esac
