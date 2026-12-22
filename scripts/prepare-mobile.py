#!/usr/bin/env python3
"""Apply the small, repeatable platform settings on top of Tauri's native templates."""
import json
import plistlib
import re
import shutil
import struct
import sys
from pathlib import Path

BASE = Path(__file__).resolve().parents[1] / "src-tauri"
GEN = BASE / "gen"
VERSION = json.loads((BASE / "tauri.conf.json").read_text())["version"]
IOS_BUILD = json.loads((BASE / "tauri.ios.conf.json").read_text())["bundle"]["iOS"]["bundleVersion"]


def install_icons(catalog):
    # Tauri init creates its own template icons even with bundle.icon set.
    # List the files explicitly so the catalog can never select a template
    # variant (including dark or tinted variants) left by an earlier init.
    images = []
    for idiom, points, scales in [
        ("iphone", ["20", "29", "40", "60"], [2, 3]),
        ("ipad", ["20", "29", "40", "76"], [1, 2]),
        ("ipad", ["83.5"], [2]),
        ("ios-marketing", ["1024"], [1]),
    ]:
        for point in points:
            for scale in scales:
                size = f"{point}x{point}"
                filename = "AppIcon-512@2x.png" if point == "1024" else f"AppIcon-{size}@{scale}x.png"
                if idiom == "ipad" and point in ("20", "29", "40") and scale == 2:
                    filename = filename.replace(".png", "-1.png")
                icon = BASE / "icons/ios" / filename
                pixels = int(float(point) * scale)
                if struct.unpack(">II", icon.read_bytes()[16:24]) != (pixels, pixels):
                    raise ValueError(f"Wrong size for {filename}")
                shutil.copyfile(icon, catalog / filename)
                images.append(dict(size=size, idiom=idiom, filename=filename, scale=f"{scale}x"))
    (catalog / "Contents.json").write_text(json.dumps({
        "images": images, "info": {"author": "xcode", "version": 1}
    }, indent=2) + "\n")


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
    resources = main / "res"
    shutil.copytree(BASE / "icons/android", resources, dirs_exist_ok=True)
    adaptive = resources / "mipmap-anydpi-v26/ic_launcher.xml"
    shutil.copyfile(adaptive, adaptive.with_name("ic_launcher_round.xml"))
    for field, name in [("icon", "ic_launcher"), ("roundIcon", "ic_launcher_round")]:
        if f'android:{field}=' in xml and f'android:{field}="@mipmap/{name}"' not in xml:
            raise RuntimeError("Unexpected Android icon reference")
    # Do not request broad storage or a blanket exception for cleartext network traffic.
    for name in ("READ_EXTERNAL_STORAGE", "WRITE_EXTERNAL_STORAGE", "MANAGE_EXTERNAL_STORAGE"):
        if "android.permission." + name in xml:
            raise RuntimeError("Unexpected storage permission " + name)
    print("Prepared the Android application manifest", VERSION)


def ios():
    root = GEN / "apple"
    catalogs = [p for p in root.glob("**/*.xcassets/AppIcon.appiconset")
                if not {"Pods", "build", "DerivedData"}.intersection(p.parts)]
    if len(catalogs) != 1:
        raise RuntimeError("Expected one iOS application icon set")
    install_icons(catalogs[0])
    paths = [p for p in root.glob("**/Info.plist")
             if all(q not in p.parts for q in ("Pods", "build", "DerivedData", "Assets.xcassets"))]
    if not paths:
        raise RuntimeError("iOS Info.plist was not generated")
    for path in paths:
        props = plistlib.loads(path.read_bytes())
        props.update({
            "CFBundleDisplayName": "Holo Box",
            "CFBundleShortVersionString": VERSION,
            "CFBundleVersion": IOS_BUILD,
            "CFBundleLocalizations": ["zh-Hans", "zh-Hant", "en", "ja"],
            "NSLocalNetworkUsageDescription": plistlib.loads((BASE / "Info.plist").read_bytes())["NSLocalNetworkUsageDescription"],
            "NSCameraUsageDescription": "仅在你选择扫码配对时，用相机读取电脑上 Holo Box 的二维码。画面仅在设备上处理，不保存也不上传。",
            "UIFileSharingEnabled": False,
            "LSSupportsOpeningDocumentsInPlace": False,
        })
        path.write_bytes(plistlib.dumps(props))
        print("Prepared", path.name, VERSION)


if __name__ == "__main__":
    {"ios": ios, "android": android}[sys.argv[1]]()
