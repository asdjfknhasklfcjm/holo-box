#!/usr/bin/env python3
"""Apply the small, repeatable platform settings on top of Tauri's native templates."""
import json
import plistlib
import re
import sys
from pathlib import Path

BASE = Path(__file__).resolve().parents[1] / "src-tauri"
GEN = BASE / "gen"
VERSION = json.loads((BASE / "tauri.conf.json").read_text())["version"]


def android():
    main = GEN / "android/app/src/main"
    manifest = main / "AndroidManifest.xml"
    xml = manifest.read_text(encoding="utf-8")
    for key, value in {
        "allowBackup": "false", "fullBackupContent": "false",
        "usesCleartextTraffic": "false",
    }.items():
        attr = f'android:{key}="{value}"'
        xml = re.sub(r'\s+android:' + key + r'="[^"]*"', "", xml)
        xml = xml.replace("<application", "<application\n        " + attr, 1)
    xml = re.sub(r'\s+android:windowSoftInputMode="[^"]*"', "", xml)
    xml = re.sub(r'<activity(?=\s)', '<activity android:windowSoftInputMode="adjustResize"', xml, count=1)
    if 'android.permission.INTERNET' not in xml:
        raise RuntimeError("Android Internet permission is missing")
    manifest.write_text(xml, encoding="utf-8")
    # Do not request broad storage or a blanket exception for cleartext network traffic.
    for name in ("READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "MANAGE_EXTERNAL_STORAGE"):
        if "android.permission." + name in xml:
            raise RuntimeError("Unexpected storage permission " + name)
    print("Prepared the Android application manifest", VERSION)


def ios():
    root = GEN / "apple"
    paths = [p for p in root.glob("**/Info.plist")
             if all(q not in p.parts for q in ("Pods", "build", "DerivedData", "Assets.xcassets"))]
    if not paths:
        raise RuntimeError("iOS Info.plist was not generated")
    for path in paths:
        props = plistlib.loads(path.read_bytes())
        props.update({
            "CFBundleDisplayName": "Holo Box",
            "CFBundleShortVersionString": VERSION,
            "CFBundleVersion": "10000",
            "CFBundleLocalizations": ["zh-Hans", "zh-Hant", "en", "ja"],
            "UIFileSharingEnabled": False,
            "LSSupportsOpeningDocumentsInPlace": False,
        })
        path.write_bytes(plistlib.dumps(props))
        print("Prepared", path.name, VERSION)


if __name__ == "__main__":
    {"ios": ios, "android": android}[sys.argv[1]]()
