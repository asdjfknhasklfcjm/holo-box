#!/usr/bin/env python3
import json
import os
import plistlib
import secrets
import shutil
import sqlite3
import subprocess
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path


LABEL = "com.holobox.collector"
PROJECT = Path(__file__).resolve().parents[1]
SUPPORT = Path.home() / "Library/Application Support"
DESKTOP = SUPPORT / "com.holobox.desktop"
DATA = SUPPORT / LABEL
PLIST = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
ADDRESS = "http://127.0.0.1:17683"
DOMAIN = f"gui/{os.getuid()}"
JOB = f"{DOMAIN}/{LABEL}"


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def prepare_database():
    path = DATA / "holo-box.sqlite3"
    desktop = DESKTOP / path.name
    if path.exists() or not desktop.exists():
        return
    temp = DATA / "initial-backup.sqlite3"
    with sqlite3.connect(desktop.as_uri() + "?mode=ro", uri=True) as existing:
        with sqlite3.connect(temp) as target:
            existing.backup(target)
            if target.execute("PRAGMA quick_check").fetchone() != ("ok",):
                raise RuntimeError("桌面数据库副本未通过完整性检查")
    temp.replace(path)


def wait_ready(token):
    request = urllib.request.Request(
        f"{ADDRESS}/v1/status", headers={"Authorization": f"Bearer {token}"}
    )
    http = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    deadline = time.monotonic() + 12
    while time.monotonic() < deadline:
        try:
            with http.open(request, timeout=2) as response:
                status = json.load(response)
            if status.get("apiVersion") == 1:
                return
        except (OSError, urllib.error.URLError, ValueError):
            time.sleep(0.4)
    raise RuntimeError(f"采集服务健康检查失败，请查看 {DATA / 'collector.log'}")


def install(bundle):
    os.umask(0o077)
    DESKTOP.mkdir(parents=True, exist_ok=True)
    DATA.mkdir(parents=True, exist_ok=True, mode=0o700)
    DATA.chmod(0o700)
    PLIST.parent.mkdir(parents=True, exist_ok=True)
    config = DESKTOP / "collector.json"
    token_file = DATA / "token"
    client = {"url": ADDRESS, "tokenFile": str(token_file)}
    if config.exists() and json.loads(config.read_text()) != client:
        raise RuntimeError("桌面端已连接其他采集服务")

    binary = DATA / "holo-box"
    staged = binary.with_suffix(".new")
    shutil.copy2(bundle / "Contents/MacOS/holo-box", staged)
    run("/usr/bin/codesign", "--force", "--sign", "-", "--identifier", LABEL, str(staged))
    run("/usr/bin/codesign", "--verify", "--strict", str(staged))
    if not token_file.exists():
        with token_file.open("x") as token:
            token.write(secrets.token_hex(32) + "\n")
    token_file.chmod(0o600)
    prepare_database()
    job = {
        "Label": LABEL,
        "ProgramArguments": [str(binary), "--collector", str(DATA)],
        "RunAtLoad": True,
        "KeepAlive": True,
        "ThrottleInterval": 10,
        "StandardOutPath": str(DATA / "collector.log"),
        "StandardErrorPath": str(DATA / "collector.log"),
    }
    running = subprocess.run(
        ["/bin/launchctl", "print", JOB], capture_output=True
    ).returncode == 0
    if running:
        run("/bin/launchctl", "bootout", JOB)
    staged.replace(binary)
    staged_plist = PLIST.with_suffix(".new.plist")
    with staged_plist.open("wb") as out:
        plistlib.dump(job, out)
    run("/usr/bin/plutil", "-lint", str(staged_plist))
    staged_plist.replace(PLIST)
    # macOS may still be unregistering the old LaunchAgent after bootout returns.
    for attempt in range(5):
        if running:
            time.sleep(0.4 * (attempt + 1))
        result = subprocess.run(
            ["/bin/launchctl", "bootstrap", DOMAIN, str(PLIST)], capture_output=True, text=True
        )
        if result.returncode == 0:
            break
        if not running or result.returncode != 5 or attempt == 4:
            raise RuntimeError(result.stderr.strip() or "无法启动采集服务")
    wait_ready(token_file.read_text().strip())
    temp_config = config.with_suffix(".new")
    temp_config.write_text(json.dumps(client) + "\n")
    temp_config.replace(config)
    print(f"采集服务已启动 · {ADDRESS}/v1/status")


if __name__ == "__main__":
    bundle = Path(sys.argv[1]).expanduser().resolve() if len(sys.argv) == 2 else PROJECT / "Holo Box.app"
    try:
        install(bundle)
    except (OSError, RuntimeError, subprocess.CalledProcessError, ValueError) as error:
        sys.exit(f"安装采集服务失败 · {error}")
