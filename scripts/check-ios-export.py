#!/usr/bin/env python3
"""Local development IPA only. Never print identities, device IDs or provisioning data."""
import datetime as dt
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import subprocess
import sys
import tempfile


BASE = Path(__file__).resolve().parents[1]
APPLE = BASE / "src-tauri" / "gen" / "apple"
PRIVACY = BASE / "src-tauri" / "portable" / "ios" / "PrivacyInfo.xcprivacy"


def capture(*cmd):
    return subprocess.check_output(list(map(str, cmd)), stderr=subprocess.STDOUT)


def require(condition, message):
    if not condition:
        raise SystemExit(message)


def preflight():
    require(sys.platform == "darwin" and not os.environ.get("GITHUB_ACTIONS"),
            "仅在本地 Mac 上导出开发版，签名材料不交给构建服务。")
    team = os.environ.get("APPLE_DEVELOPMENT_TEAM", "")
    problems = []
    if not re.fullmatch(r"[A-Z0-9]{10}", team):
        problems.append("在本机指定 APPLE_DEVELOPMENT_TEAM 团队编号。")
    try:
        capture("xcrun", "--sdk", "iphoneos", "--show-sdk-version")
        capture("xcodebuild", "-version")
    except (OSError, subprocess.CalledProcessError):
        problems.append("需要带 iPhoneOS SDK 的完整 Xcode。安装后请先在本机打开 Xcode 并完成设置。")
    try:
        certs = capture("security", "find-identity", "-v", "-p", "codesigning")
        if b'"Apple Development:' not in certs and b'"iPhone Developer:' not in certs:
            problems.append("当前钥匙串没有可用开发签名。请在 Xcode 的账户设置中选择团队和开发证书。")
    except (OSError, subprocess.CalledProcessError):
        problems.append("不能检查本机签名身份。")
    missing = [tool for tool in ("xcodegen", "rustup", "pnpm", "ios-deploy", "idevice_id") if not shutil.which(tool)]
    if missing:
        problems.append("构建工具尚未就绪，包括 " + ", ".join(missing) + "。")
    require(not problems, "\n".join(problems))
    return team


def check_profile(info, profile, team, now):
    config = json.loads((BASE / "src-tauri/tauri.ios.conf.json").read_text())
    identifier = config["identifier"]
    version = json.loads((BASE / "src-tauri/tauri.conf.json").read_text())["version"]
    expected_build = config["bundle"]["iOS"]["bundleVersion"]
    require(info.get("CFBundleIdentifier") == identifier and info.get("DTPlatformName") == "iphoneos",
            "导出文件不是对应的 iPhone 设备应用。")
    require(info.get("CFBundleShortVersionString") == version and info.get("CFBundleVersion") == expected_build,
            "导出文件与当前版本或构建号不符。")
    require(team in profile.get("TeamIdentifier", []), "描述文件团队不匹配。")
    require(profile.get("ExpirationDate", dt.datetime.min) > now, "描述文件已过期。")
    require(bool(profile.get("ProvisionedDevices")), "未找到已注册设备。")
    entitlements = profile.get("Entitlements", {})
    require(entitlements.get("get-task-allow") is True, "需要用于真机调试的开发描述文件。")
    pattern = entitlements.get("application-identifier", "")
    prefixes = profile.get("ApplicationIdentifierPrefix", [])
    require(any(pattern == prefix + "." + identifier or
                (pattern.endswith(".*") and (prefix + "." + identifier).startswith(pattern[:-1]))
                for prefix in prefixes), "描述文件与应用标识不匹配。")


def check_export(marker, team):
    products = [p for p in (APPLE / "build").rglob("*.ipa")
                if p.is_file() and not p.is_symlink() and
                p.stat().st_mtime_ns > marker.stat().st_mtime_ns]
    require(len(products) == 1, "本次导出的 IPA 文件数量不正确，保留原有安装包。")
    out = BASE / "output" / "native"
    with tempfile.TemporaryDirectory(dir=out) as tmp:
        archive = Path(tmp) / "Holo-Box-iPhone-Development.ipa"
        shutil.copyfile(products[0], archive)
        archive.chmod(0o600)
        subprocess.run(["ditto", "-x", "-k", archive, tmp], check=True)
        apps = list((Path(tmp) / "Payload").glob("*.app"))
        require(len(apps) == 1, "无法核对应用目录。")
        app = apps[0]
        capture("codesign", "--verify", "--deep", "--strict", app)
        signer = capture("codesign", "-d", "--verbose=4", app)
        require(("TeamIdentifier=" + team).encode() in signer.splitlines(), "签名团队不匹配。")
        info = plistlib.loads((app / "Info.plist").read_bytes())
        actual = plistlib.loads((app / PRIVACY.name).read_bytes())
        require(actual == plistlib.loads(PRIVACY.read_bytes()), "隐私清单与源码不一致。")
        raw = subprocess.check_output(["security", "cms", "-D", "-i", app / "embedded.mobileprovision"],
                                      stderr=subprocess.DEVNULL)
        profile = plistlib.loads(raw)
        check_profile(info, profile, team, dt.datetime.now(dt.timezone.utc).replace(tzinfo=None))
        destination = out / archive.name
        if destination.exists():
            destination = out / (archive.stem + "-" + marker.name + ".ipa")
        require(not destination.exists(), "已有同名开发包，已保留原文件。")
        archive.replace(destination)
        print("已验证本机开发包", destination.name)
        print("仅限描述文件中的已注册设备。开发包包含设备信息，请勿公开分发。")


if __name__ == "__main__":
    require(len(sys.argv) == 2, "Use --preflight or run bash scripts/package-mobile.sh ios-device")
    identity = preflight()
    if sys.argv[1] == "--preflight":
        print("已检查本机构建工具和开发身份。团队与设备资格由 Xcode 在导出时核对。")
    else:
        check_export(Path(sys.argv[1]), identity)
