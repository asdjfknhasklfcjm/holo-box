#!/usr/bin/env bash
# Use only the isolated signing identity of this emulator session.
set -euo pipefail
test "$GITHUB_ACTIONS" = true && test "$RUNNER_OS" = Linux || exit 2
test "$ANDROID_SERIAL" = emulator-5580 && test "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" = 1
src=$(cd "$(dirname "$0")" && pwd)
work=$1
bt=$2
test -f "$work/check.p12"
test -x "$bt/d8"
test "$work" != "$RUNNER_TEMP"
case "$work" in "$RUNNER_TEMP"/hb-phone.*) ;; *) exit 2;; esac
cd "$work"
sdk=$(find "$ANDROID_HOME/platforms" -maxdepth 2 -name android.jar | sort -V | tail -1)
mkdir classes runner
javac -encoding UTF-8 --release 8 -classpath "$sdk" -d classes "$src/WindowTest.java"
"$bt/d8" --lib "$sdk" --min-api 29 --output runner classes/com/holobox/windowtest/*.class
"$bt/aapt" package -M "$src/AndroidManifest.xml" -I "$sdk" -F "$work/window-raw.apk"
(cd runner && "$bt/aapt" add "$work/window-raw.apk" classes.dex)
"$bt/zipalign" 4 window-raw.apk window-aligned.apk
"$bt/apksigner" sign --ks check.p12 --ks-pass pass:local-smoke --out window.apk window-aligned.apk
adb install --no-streaming window.apk
adb shell am force-stop com.holobox.mobile
timeout 225 adb shell am instrument -w -r com.holobox.windowtest/.WindowTest | tee result
grep -Fq 'livePaint=passed' result
grep -Fq 'windowTest=passed' result
grep -Fq 'INSTRUMENTATION_CODE: -1' result
echo 'Verified 27 live-cover samples, automatic window recovery, Back, repeated loss protection and a manual reload.'
