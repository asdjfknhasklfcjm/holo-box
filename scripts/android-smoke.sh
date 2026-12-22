#!/usr/bin/env bash
# Isolated CI exercise only. Never install on a developer's connected phone.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true && test "${RUNNER_OS:-}" = Linux || exit 2
test -d "${RUNNER_TEMP:?}"
export ANDROID_HOME="${ANDROID_HOME:-${ANDROID_SDK_ROOT:?}}"
export ANDROID_AVD_HOME="$RUNNER_TEMP/avd"
mkdir -p "$ANDROID_AVD_HOME"
export PATH="$ANDROID_HOME/platform-tools:$ANDROID_HOME/emulator:$ANDROID_HOME/cmdline-tools/latest/bin:$PATH"
pages16=false
case "${HB_TEST_EMULATOR:-standard}" in
  large-pages|upgrade) api=36; pages16=true ;;
  large-pages-35) api=35; pages16=true ;;
  large-pages-37) api=37.2; pages16=true ;;
  api-37) api=37.2 ;;
  standard|renderer) api=35 ;;
  *) echo "Unknown emulator configuration"; exit 2 ;;
esac
target="system-images;android-$api;google_apis;x86_64"
if $pages16; then target="system-images;android-$api;google_apis_ps16k;x86_64"; fi
echo "Testing $target"
work=$(mktemp -d "$RUNNER_TEMP/hb-phone.XXXXXXXX")
out="$PWD/output/native"
apk="$out/Holo-Box-Android-unsigned.apk"
bt=$(find "$ANDROID_HOME/build-tools" -name apksigner -type f | sort -V | tail -1)
test -x "$bt"
if test -s "$out/Holo-Box-Android.apk"; then
  test "$GITHUB_ACTIONS" = true && test "$HB_TEST_EMULATOR" != renderer
  cp "$out/Holo-Box-Android.apk" "$work/check.apk"
  "$bt" verify --verbose --print-certs "$work/check.apk" | tee "$work/cert"
  grep -Fq 'certificate SHA-256 digest: f36b2c11004071aa3fb00f10ae85521c82c9f377078de487fc8df10561ba3296' "$work/cert"
  signature="release"
else
  test -s "$apk"
  signature="ephemeral"
  # Ephemeral device check only. The distribution key is never sent to CI.
  keytool -genkeypair -keystore "$work/check.p12" -storetype PKCS12 -alias check -keyalg RSA -keysize 2048 -validity 2 -dname 'CN=Holo Box CI' -storepass local-smoke -keypass local-smoke
  "$bt" sign --ks "$work/check.p12" --ks-pass pass:local-smoke --out "$work/check.apk" "$apk"
  "$bt" verify --verbose "$work/check.apk"
fi
"$(dirname "$bt")/zipalign" -c -P 16 4 "$work/check.apk"
df -h .
if ! test -w /dev/kvm; then
  test -c /dev/kvm
  sudo chgrp "$(id -gn)" /dev/kvm
  sudo chmod g+rw /dev/kvm
fi
sdkmanager --install emulator "$target" </dev/null >"$work/sdk.log" || { tail -c 700 "$work/sdk.log";exit 1; }
# Some new 16 KiB images require more than 7 GiB for userdata, even with
# a smaller partition configured. This is a fresh, test-only hosted runner,
# separate from the build job. Never remove a local developer's SDKs.
if [ "${RUNNER_ENVIRONMENT:-}" = github-hosted ] && [ "$ANDROID_HOME" = /usr/local/lib/android/sdk ]; then
  for ndk in "$ANDROID_HOME"/ndk/*; do
    [ "$(df -Pk "$ANDROID_AVD_HOME" | awk 'END{print $4}')" -ge 10300000 ] && break
    [ -f "$ndk/source.properties" ] || continue
    sdkmanager --uninstall "ndk;$(basename "$ndk")" </dev/null >"$work/remove.log"
  done
fi
printf 'no\n' | avdmanager create avd --force --name HoloSmoke --package "$target" --device pixel_5
# Do not let a growing default Pixel userdata disk crowd the test runner.
sed -i 's/^disk.dataPartition.size *=.*/disk.dataPartition.size=3072M/' "$ANDROID_AVD_HOME/HoloSmoke.avd/config.ini"
df -h "$ANDROID_AVD_HOME"
export ANDROID_SERIAL=emulator-5580
mem=4096
if $pages16 && [ "$(awk '/^MemTotal:/{print $2}' /proc/meminfo)" -ge 6500000 ]; then mem=5120; fi
# Use GLES on the CPU-only test VM. Vulkan in recent experimental
# large-page images can leave stale tiles or stop SurfaceFlinger.
features=-Vulkan
if [[ "$api" = 37.* ]]; then
  # GoldfishMapper on this image requires readColorBufferDMA even for
  # system screenshots. The emulator host exposes it when both flags
  # below are enabled (AOSP gfxstream/host/RenderControl.cpp).
  features+=,GLDirectMem,HasSharedSlotsHostMemoryAllocator
fi
emulator -avd HoloSmoke -port 5580 -no-window -gpu software -feature "$features" -noaudio -no-boot-anim -no-snapshot -no-metrics -cores 2 -memory "$mem" -camera-back none -camera-front none -no-snapshot-save >"$work/emulator.log" 2>&1 &
pid=$!
cleanup() {
  code=$?
  if [ "$code" != 0 ]; then
    set +e
    timeout 8 adb exec-out screencap -p >"$out/Android-failure.png"
    timeout 8 adb shell dumpsys activity exit-info com.holobox.mobile | head -30
    timeout 8 adb logcat -d -b system -b main -b events | grep -E 'am_(crash|anr|kill|proc_died)|lmkd|Killing |Fatal signal|FATAL EXCEPTION|AndroidRuntime|lowmemorykiller|process .*has died|WebView.*[Cc]rash' | cut -c1-260 | tail -35
    tail -14 "$work/emulator.log"
    timeout 8 adb shell dumpsys activity activities | grep -Ei '(resumedActivity|topResumed|mFocusedApp)' | tail -10 || true
    if test -s "$work/app.log"; then
      grep -Ei 'HoloBoxLaunch|CSP|[ EWF] (Wry|WebView|tauri|chromium)|fatal|error|message.|exception|CONSOLE|holobox|page|scheme|policy|invoke|denied' "$work/app.log" | cut -c1-380 | head -65 || true
      tail -20 "$work/app.log" | cut -c1-320
    fi
    # ExitInfo distinguishes the host app from an isolated renderer.
    # Capture native module names and frames before unrelated system
    # failures push the original cause past the end of the log.
    timeout 8 adb logcat -d -b crash | grep -E ' [FE] (DEBUG |libc |AndroidRuntime: (Process:|FATAL EXCEPTION))' | grep -E 'signal |Process:|FATAL EXCEPTION|pid: |backtrace:|#[0-9]+ pc|Cmdline:|Abort message:' | cut -c1-300 | tail -150 || true
  fi
  timeout 6 adb emu kill || true
  kill "$pid" 2>/dev/null || true
  rm -f "$work/check.p12" "$work/check.apk"
}
trap cleanup EXIT
timeout 100 adb wait-for-device
for _ in $(seq 1 100); do
  if test "$(adb shell getprop sys.boot_completed | tr -d '\r')" = 1; then break; fi
  sleep 2
done
test "$(adb shell getprop sys.boot_completed | tr -d '\r')" = 1
pages="$(adb shell getconf PAGE_SIZE | tr -d '\r')"
echo "Emulator page size: $pages bytes"
if $pages16; then test "$pages" = 16384; fi
adb shell input keyevent 82
adb shell settings put global window_animation_scale 0
adb shell settings put global transition_animation_scale 0
adb shell settings put global animator_duration_scale 0
adb shell wm size 1080x2240
adb shell wm density 420
adb shell cat /proc/meminfo | head -6
# Let the first boot of the emulator finish installing system packages.
sleep 12
# Cold boot and density changes can keep Pixel Launcher busy.
sleep 10
id=com.holobox.mobile
if [[ "$HB_TEST_EMULATOR" = upgrade ]]; then
  # Exercise the system's ordinary update path using only the current
  # emulator's test key. Never share this path with release signing.
  test "$signature" = ephemeral
  test "$ANDROID_SERIAL" = emulator-5580
  test "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" = 1
  prior="$PWD/output/previous/Holo-Box-Android-unsigned.apk"
  test -s "$prior" && test ! -L "$prior"
  "$bt" sign --ks "$work/check.p12" --ks-pass pass:local-smoke --out "$work/prior.apk" "$prior"
  package_code() {
    "$(dirname "$bt")/aapt" dump badging "$1" |
      sed -n "s/^package: name='com\.holobox\.mobile' versionCode='\([0-9]*\)'.*/\1/p"
  }
  older=$(package_code "$work/prior.apk")
  newer=$(package_code "$work/check.apk")
  test "$older" -lt "$newer"
  echo "Checking offline upgrade from $older to $newer"
  adb shell svc wifi disable
  adb shell svc data disable
  adb install --no-streaming "$work/prior.apk"
else
  adb install --no-streaming "$work/check.apk"
fi
adb logcat -c
adb shell dumpsys webviewupdate | head -18 || true
adb logcat -G 12M || true
adb shell am start -W -n "$id/.MainActivity"
phone_pid="$(adb shell pidof "$id" | tr -d '\r')"
adb logcat --pid="$phone_pid" >"$work/app.log" 2>&1 &
# A live native process may still be displaying an empty web view.
cat >"$work/content.py" <<'PY'
import collections,struct,sys
data=sys.stdin.buffer.read()
if len(data)<1080*2240*4+12: sys.exit(1)
w,h,fmt=struct.unpack_from("<III",data)
assert fmt in (1,2) and w==1080 and h==2240,(fmt,w,h)
rgb=memoryview(data)[-w*h*4:]
pixels=collections.Counter(bytes(rgb[i:i+3]) for i in range(w*4*120,w*4*(h-140),4*43))
ink=sum(n for c,n in pixels.items() if max(c)-min(c)>34)
print("Unique colors",len(pixels),"accent pixels",ink)
if len(sys.argv)>1:
    # Accessibility alone missed a stale tile on the first installation.
    # Sample the heading/date and the first two lines of the welcome card.
    # These are fixed regions of the test device, not user-supplied text.
    def contrast(x,y,right,bottom):
        values=sorted(rgb[(w*row+col)*4] for row in range(y,bottom,2) for col in range(x,right,2))
        return values[len(values)*90//100]-values[len(values)*2//100]
    if sys.argv[1] == "home":
        spans=(contrast(36,160,520,306),contrast(76,414,776,628))
        print("Home heading and welcome contrast",*spans)
    else:
        # After a change of language or orientation the controls may
        # survive while text in the upper-left tile is not painted.
        spans=(contrast(36,114,424,270),)
        print(sys.argv[1],"heading contrast",*spans)
    if min(spans)<110: sys.exit("Missing painted text: "+sys.argv[1])
    if sys.argv[1] in ("home","offline"):
        # Check actual paint on the fixed-size emulator. A stale WebView
        # tile can leave the menu but lose the cover to its right. No live
        # streams, a slow image and an empty feed are all valid states.
        run=longest=0
        for y in range(1320,1890,4):
            def pixel(x):
                i=(y*w+x)*4
                return rgb[i:i+3]
            bg=pixel(6)
            if (all(pixel(x)==bg for x in range(242,1000,8))
                    and sum(pixel(x)!=bg for x in range(64,202,6))>=17):
                run+=4
                longest=max(longest,run)
            else:
                run=0
        print("Longest unpainted band beside a foreground element",longest)
        if longest>=108: sys.exit("Missing painted live cover: "+sys.argv[1])
# Settings screens have almost no colored pixels. Their localized
# heading and distinct shades are the signal, not the home accent.
expect_accent = len(sys.argv)==1 or sys.argv[1]=="home"
sys.exit(0 if len(pixels)>125 and (ink>100 or not expect_accent) else 1)
PY
dump_view() {
  local file="$1"
  # UiAutomationBridge can report "null root node" with exit status zero
  # during a cold start. Never reuse the XML from a previous window.
  adb shell rm -f /sdcard/hb.xml || return 1
  timeout 15 adb shell uiautomator dump /sdcard/hb.xml >/dev/null || return 1
  adb exec-out cat /sdcard/hb.xml >"$file" || return 1
  # Wait only for the two system processes that can block a cold
  # emulator. A Holo Box ANR or error must still fail the run.
  if grep -Eq '(text|content-desc)="(Pixel Launcher|System UI) isn' "$file" && grep -Fq 'android:id/aerr_wait' "$file"; then
    local xy
    xy=$(python3 - "$file" <<'PY'
import sys,re,xml.etree.ElementTree as ET
btn=next(n for n in ET.parse(sys.argv[1]).iter("node") if n.get("resource-id")=="android:id/aerr_wait")
left,top,right,bottom=map(int,re.findall(r'\d+',btn.get("bounds")))
print((left+right)//2,(top+bottom)//2)
PY
)
    echo "Waiting for an Android system process on the emulator"
    adb shell input tap $xy
    return 1
  fi
  grep -Fq 'package="com.holobox.mobile"' "$file"
}
for _ in $(seq 1 8);do
  sleep 4
  adb shell pidof "$id"
  if adb exec-out screencap | python3 "$work/content.py";then
    # A logo or the recovery view alone is not a loaded main window.
    if dump_view "$work/visible.xml" && grep -Eqi '(More|更多|その他|Video|Shorts|Live|视频|影片)' "$work/visible.xml"; then break; fi
  fi
done
sleep 3
# Do not print live headlines. Check the bottom nav and a secondary page
# using accessibility labels rather than assuming that every screenshot is good.
assert_view() {
  local expr="$1"
  for attempt in 1 2 3 4 5 6 7; do
    adb shell pidof "$id" >/dev/null || { echo "Application stopped while checking $expr";exit 1; }
    if dump_view "$work/view.xml" &&
       grep -Eqi "$expr" "$work/view.xml"; then return; fi
    sleep 1
  done
  echo "The expected interface was not present: $expr"
  exit 1
}
tap_label() {
  local xy
  xy=$(python3 - "$work/view.xml" "$1" <<'PY'
import re,sys,xml.etree.ElementTree as ET
tree=ET.parse(sys.argv[1])
root=tree.find("node")
_,_,width,height=map(int,re.findall(r"-?\d+",root.get("bounds")))
choices=[]
for node in tree.iter("node"):
    if not any(re.fullmatch(sys.argv[2],node.get(a,"").strip(),re.I) for a in ("text","content-desc")):
        continue
    coords=tuple(map(int,re.findall(r'-?\d+',node.get('bounds',''))))
    if len(coords)!=4:
        continue
    l,t,r,b=coords
    if 0 <= l < r <= width and 0 <= t < b <= height:
        choices.append((node.get("clickable")!="true",-(r-l)*(b-t),(l+r)//2,(t+b)//2))
if not choices:
    sys.exit("Required control was not visible: "+sys.argv[2])
_,_,x,y=min(choices)
print(x,y)
PY
)
  adb shell input tap $xy
  sleep 2
}
adb shell dumpsys gfxinfo "$id" | head -14 || true
assert_view '(text|content-desc)="(More|更多|その他|もっと見る)"'
adb exec-out screencap -p >"$out/Android-start.png"
adb exec-out screencap | python3 "$work/content.py" home
# Exercise sheet navigation and Back in a running Android WebView.
tap_label 'More|もっと見る|その他|更多'
assert_view '(text|content-desc)="(Settings|設定|设置)"'
adb exec-out screencap -p >"$out/Android-navigation.png"
adb shell input keyevent 4
sleep 2
assert_view '(text|content-desc)="(More|更多|その他|もっと見る)"'
adb exec-out screencap -p >"$out/Android-back.png"
adb exec-out screencap | python3 "$work/content.py" home
# Both sheets and the page behind them may appear in a WebView. Make
# sure the actual dialog, not just a sibling behind it, has gone away.
if grep -Eqi '(text|content-desc)="(Calendar|日历|日曆|行事曆|カレンダー)"' "$work/view.xml"; then
  echo "Calendar shortcut still visible after Back"
  exit 1
fi
if $pages16 || [[ "$api" = 37.* ]]; then
  # Exercise the native OS picker in a second runtime. Only match known UI
  # labels and coordinates, never log the timeline, user data or screen XML.
  tap_label 'More|もっと見る|その他|更多'
  assert_view '(Settings|设置|設定)'
  tap_label 'Settings|设置|設定'
  # In TalkBack the empty search field may expose no placeholder at all.
  # Check a real setting and use the first enabled select in that section.
  assert_view '(Open at launch|启动时打开|啟動時開啟|起動時の画面)'
  adb exec-out screencap -p >"$out/Android-preferences.png"
  adb exec-out screencap | python3 "$work/content.py" preferences
  xy=$(python3 - "$work/view.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
picks=[]
for n in ET.parse(sys.argv[1]).iter("node"):
    if n.get('enabled')!='true' or n.get('clickable')!='true':
        continue
    if not (n.get('class')=='android.widget.Spinner' or any(
        re.search(r'English|Language|言語|语言|語言',n.get(k,'')) for k in ('text','content-desc'))):
        continue
    l,t,r,b=map(int,re.findall(r'-?\d+',n.get('bounds')))
    if 0<l<r<=1080 and 0<t<b<2240:
        picks.append((t,(l+r)//2,(t+b)//2))
if not picks:
    sys.exit('No language picker in the settings form')
_,x,y=min(picks)
print(x,y)
PY
)
  adb shell input tap $xy
  sleep 1
  assert_view '日本語'
  tap_label '日本語'
  assert_view '(設定を検索|言語|一般)'
  adb exec-out screencap -p >"$out/Android-language.png"
  adb exec-out screencap | python3 "$work/content.py" language
  if [[ "$HB_TEST_EMULATOR" = upgrade ]]; then
    tap_label 'その他|もっと見る'
    assert_view '(text|content-desc)="メンバー"'
    tap_label メンバー
    assert_view '推しに追加 *ときのそら'
    tap_label '推しに追加 *ときのそら'
    assert_view '推しから外す *ときのそら'
    adb exec-out screencap -p >"$out/Android-before-upgrade.png"
    open_test_storage() {
      tap_label 'その他|もっと見る'
      assert_view '(text|content-desc)="設定"'
      tap_label 設定
      assert_view 'データとプライバシー'
      tap_label 'データとプライバシー'
      assert_view '今すぐ作成'
    }
    open_test_storage
    tap_label '今すぐ作成'
    assert_view '端末にバックアップを作成しました|選択して内容を確認|バックアップを選択'
    adb exec-out screencap -p >"$out/Android-before-backup.png"
    adb shell am force-stop "$id"
    adb install --no-streaming -r "$work/check.apk"
    adb shell dumpsys package "$id" | grep -F "versionCode=$newer " >/dev/null
  fi
  # Reopen without a network to verify persistence and a usable offline shell.
  adb shell svc wifi disable
  adb shell svc data disable
  adb shell am force-stop "$id"
  adb shell am start -W -n "$id/.MainActivity"
  sleep 5
  assert_view '(text|content-desc)="オフライン"'
  assert_view '(text|content-desc)="(その他|もっと見る)"'
  adb exec-out screencap -p >"$out/Android-offline.png"
  adb exec-out screencap | python3 "$work/content.py" offline
  tap_label 'その他|もっと見る'
  if [[ "$HB_TEST_EMULATOR" = upgrade ]]; then
    assert_view '(text|content-desc)="メンバー"'
    tap_label メンバー
    assert_view '推しから外す *ときのそら'
    adb exec-out screencap -p >"$out/Android-after-upgrade.png"
    tap_label '推しから外す *ときのそら'
    assert_view '推しに追加 *ときのそら'
    echo "Language and favorite survived the offline app upgrade and remain editable"
    # Restore from a backup made by the older build, entirely through the
    # app's normal controls. Only this isolated test profile is affected.
    open_test_storage
    assert_view '選択して内容を確認|バックアップを選択'
    tap_label '.*(選択して内容を確認|バックアップを選択).*'
    assert_view '手動バックアップ'
    tap_label '.*手動バックアップ.*'
    assert_view 'このバックアップを復元'
    tap_label 'このバックアップを復元.*'
    assert_view '(text|content-desc)="復元する"'
    tap_label 復元する
    sleep 3
    assert_view '(text|content-desc)="(その他|もっと見る)"'
    tap_label 'その他|もっと見る'
    assert_view '(text|content-desc)="メンバー"'
    tap_label メンバー
    assert_view '推しから外す *ときのそら'
    adb exec-out screencap -p >"$out/Android-after-restore.png"
    echo "Restored the previous version's saved member after removal and reload"
    tap_label 'その他|もっと見る'
  fi
  assert_view '(text|content-desc)="カレンダー"'
  tap_label カレンダー
  assert_view '(text|content-desc)="翌月"'
  tap_label 翌月
  assert_view '(text|content-desc)="前月"'
  adb exec-out screencap -p >"$out/Android-calendar.png"
  adb exec-out screencap | python3 "$work/content.py" calendar
  # Rotate after a cold offline start. Open the real navigation sheet in
  # landscape and use the system return action before rotating back.
  adb shell wm user-rotation lock 1
  sleep 3
  assert_view '(text|content-desc)="(その他|もっと見る)"'
  tap_label 'その他|もっと見る'
  assert_view '(text|content-desc)="設定"'
  adb exec-out screencap -p >"$out/Android-horizontalmenu.png"
  adb shell input keyevent 4
  assert_view '(text|content-desc)="翌月"'
  adb shell wm user-rotation lock 0
  sleep 3
  assert_view '(text|content-desc)="前月"'
  adb exec-out screencap -p >"$out/Android-return.png"
  adb exec-out screencap | python3 "$work/content.py" return
  python3 - "$out" <<'PY'
from pathlib import Path
import struct,sys
for name,landscape in [("horizontalmenu", True), ("return",False)]:
    with open(Path(sys.argv[1])/("Android-"+name+".png"),"rb") as f:
        header=f.read(24)
    w,h=struct.unpack(">II",header[16:24])
    if w==h or (w>h)!=landscape: sys.exit("Unexpected orientation "+name)
    print(name,w,h)
PY
  # The newest system image also exercises a small phone with a larger
  # device font. Keep the emulator offline. No real profile is used.
  if [[ "$api" = 37.* ]]; then
    adb shell wm size 840x1492
    adb shell settings put system font_scale 1.20
    adb shell settings put secure show_ime_with_hard_keyboard 1
    sleep 4
    assert_view '(text|content-desc)="(その他|もっと見る)"'
    tap_label 'その他|もっと見る'
    assert_view '(text|content-desc)="メンバー"'
    tap_label メンバー
    assert_view '推しに追加 *ときのそら'
    adb exec-out screencap -p >"$out/Android-compact.png"
    xy=$(python3 - "$work/view.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
fields=[n for n in ET.parse(sys.argv[1]).iter("node")
        if n.get("class")=="android.widget.EditText" and n.get("enabled")=="true"]
assert len(fields)==1,"Missing member search field"
x,y,r,b=map(int,re.findall(r"-?\d+",fields[0].get("bounds")))
assert 0<=x<r<=840 and 0<=y<b<=1492
print((x+r)//2,(y+b)//2)
PY
)
    adb shell input tap $xy
    sleep 2
    adb shell input text Tokino
    sleep 1
    assert_view '(text|content-desc)="Tokino"'
    adb exec-out screencap -p >"$out/Android-keyboard.png"
    if adb shell dumpsys input_method | grep -E 'mInputShown=true|mIsInputViewShown=true' >/dev/null; then
      adb shell input keyevent 4
      sleep 2
    fi
    assert_view '推しに追加 *ときのそら'
    tap_label '推しに追加 *ときのそら'
    assert_view '推しから外す *ときのそら'
    adb exec-out screencap -p >"$out/Android-added.png"
    adb shell am force-stop "$id"
    adb shell am start -W -n "$id/.MainActivity"
    sleep 4
    assert_view '(text|content-desc)="(その他|もっと見る)"'
    tap_label 'その他|もっと見る'
    assert_view '(text|content-desc)="メンバー"'
    tap_label メンバー
    assert_view '推しから外す *ときのそら'
    tap_label '推しから外す *ときのそら'
    assert_view '推しに追加 *ときのそら'
    adb exec-out screencap -p >"$out/Android-removed.png"
    echo "Compact screen member search, local favorite, offline cold start and removal passed"
  fi
  adb shell svc data enable
  adb shell svc wifi enable
  if [[ "$signature" = release && "$api" = 36 ]]; then
    # Capture one real stream at full width, if public programming happens
    # to be available now. The instrumentation job also tests the single
    # item layout deterministically, irrespective of the broadcast schedule.
    adb shell am force-stop "$id"
    adb shell am start -W -n "$id/.MainActivity"
    sleep 6
    assert_view '(text|content-desc)="(その他|もっと見る)"'
    tap_label '配信'
    sleep 3
    assert_view '配信'
    adb exec-out screencap -p >"$out/Android-live.png"
    selection=$(python3 - "$work/view.xml" <<'PY'
import re,sys,xml.etree.ElementTree as ET
field=None
words=[]
skip={'shorts','youtube','english','hololive','live','channel','holo','short','more','game'}
for n in ET.parse(sys.argv[1]).iter('node'):
    bounds=list(map(int,re.findall(r'-?\d+',n.get('bounds',''))))
    if len(bounds)!=4:
        continue
    x,y,r,b=bounds
    if n.get('class')=='android.widget.EditText' and 0<x<r<=1080 and 0<y<b<1850:
        field=(int((x+r)/2),int((y+b)/2))
    # Only plain letters may enter the search field. Do not echo the
    # titles or hand arbitrary post text to a device shell.
    if 0<=x<860 and 660<y<1720 and b<=1970:
        for part in ('text','content-desc'):
            title=n.get(part,'')
            if len(title)>12:
                words.extend(w for w in re.findall(r'\b[A-Za-z]{5,22}\b',title)
                             if w.lower() not in skip)
if field and words:
    print(*field,max(words,key=len))
PY
)
    if [[ -n $selection ]]; then
      read -r px py keyword <<< "$selection"
      [[ $px =~ ^[0-9]+$ && $py =~ ^[0-9]+$ && $keyword =~ ^[A-Za-z]{5,22}$ ]]
      adb shell input tap "$px" "$py"
      sleep 1
      adb shell input text "$keyword"
      sleep 2
      if adb shell dumpsys input_method | grep -E 'mInputShown=true|mIsInputViewShown=true' >/dev/null; then
        adb shell input keyevent 4
        sleep 2
      fi
      assert_view "(text|content-desc)=\"$keyword\""
      adb exec-out screencap -p >"$out/Android-live-filtered.png"
      echo "Recorded the live page after narrowing via its search field"
    fi
  fi
fi
adb shell pidof "$id"
adb shell dumpsys activity activities | grep -Ei '(mResumedActivity|topResumedActivity|ResumedActivity:)' | grep -F "$id"
adb shell dumpsys package "$id" | grep -E "version(Code|Name)=" | head -3
adb logcat -d -b crash >"$work/crash"
if grep -F "$id" "$work/crash"; then echo "Application crashed"; exit 1; fi
echo "Installed and opened the Android build. Signature $signature. Checked for crash reports."
if [[ "$signature" = ephemeral && ( "$HB_TEST_EMULATOR" = renderer || "$HB_TEST_EMULATOR" = large-pages ) ]]; then
  bash scripts/android-test/check.sh "$work" "$(dirname "$bt")"
fi
