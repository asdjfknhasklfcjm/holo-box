#!/usr/bin/env python3
from contextlib import closing, contextmanager
import fcntl
import json
import os
import plistlib
import secrets
import shutil
import sqlite3
import subprocess
import sys
import tempfile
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


@contextmanager
def exclusive(path):
    with path.open("a+b") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as exc:
            raise RuntimeError("另一个安装或资料恢复任务正在运行") from exc
        yield


def database_copy(source, destination):
    # An open sqlite3 context manager does not close the connection.
    # Close both handles *before* moving a checked snapshot, including WAL data.
    deadline = time.monotonic() + 45

    def progress(_status, _left, _total):
        if time.monotonic() > deadline:
            raise TimeoutError("数据库暂时繁忙，未完成备份")

    # A cleanly closed WAL store may have no sidecars. On some macOS
    # SQLite builds mode=ro then fails to open it. Permit SQLite to manage
    # the WAL/SHM files, forbid SQL writes and never create a missing source.
    with closing(sqlite3.connect(source.as_uri() + "?mode=rw", uri=True)) as existing:
        existing.execute("PRAGMA query_only=ON")
        with closing(sqlite3.connect(destination)) as target:
            existing.backup(target, pages=512, progress=progress)
            if target.execute("PRAGMA journal_mode=DELETE").fetchone() != ("delete",):
                raise RuntimeError("无法生成独立数据库副本")
            if target.execute("PRAGMA quick_check").fetchall() != [("ok",)]:
                raise RuntimeError("数据库副本未通过完整性检查")
            if target.execute("SELECT 1 FROM sqlite_master WHERE type='table' AND name='config'").fetchone():
                if target.execute("SELECT 1 FROM config WHERE key='restore_pending_pair_v1'").fetchone():
                    raise RuntimeError("上次资料恢复尚未完成。请先用原版完成恢复。")


def snapshot(previous):
    bank = DATA / "service-backups"
    bank.mkdir(mode=0o700, exist_ok=True)
    path = Path(tempfile.mkdtemp(prefix=time.strftime("%Y%m%d-%H%M%S-"), dir=bank))
    try:
        for old in previous:
            if old.exists():
                shutil.copy2(old, path / old.name)
        for kind, source in [("desktop", DESKTOP), ("collector", DATA)]:
            db = source / "holo-box.sqlite3"
            if db.is_file():
                database_copy(db, path / (kind + ".sqlite3"))
    except BaseException:
        shutil.rmtree(path)
        raise
    return path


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


def loaded():
    return subprocess.run(
        ["/bin/launchctl", "print", JOB], capture_output=True
    ).returncode == 0


def start(restarting):
    # launchd may still be unregistering the previous label.
    for attempt in range(5):
        if restarting:
            time.sleep(0.4 * (attempt + 1))
        result = subprocess.run(
            ["/bin/launchctl", "bootstrap", DOMAIN, str(PLIST)], capture_output=True, text=True
        )
        if result.returncode == 0:
            return
        if not restarting or result.returncode != 5 or attempt == 4:
            raise RuntimeError(result.stderr.strip() or "无法启动采集服务")


def verify_bundle(bundle):
    info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
    if (info.get("CFBundleIdentifier") != "com.holobox.desktop" or
            info.get("CFBundleExecutable") != "holo-box"):
        raise RuntimeError("请选择 Holo Box 的 macOS 应用")
    run("/usr/bin/codesign", "--verify", "--deep", "--strict", str(bundle))


def install(bundle):
    previous = os.umask(0o077)
    try:
        install_private(bundle)
    finally:
        os.umask(previous)


def install_private(bundle):
    verify_bundle(bundle)
    DESKTOP.mkdir(parents=True, exist_ok=True)
    DATA.mkdir(parents=True, exist_ok=True, mode=0o700)
    DATA.chmod(0o700)
    PLIST.parent.mkdir(parents=True, exist_ok=True)
    with exclusive(DATA / ".install.lock"):
        with tempfile.TemporaryDirectory(dir=DATA, prefix=".upgrade-") as stage:
            upgrade(bundle, Path(stage))


def upgrade(bundle, stage):
    config = DESKTOP / "collector.json"
    token_file = DATA / "token"
    binary = DATA / "holo-box"
    client = {"url": ADDRESS, "tokenFile": str(token_file)}
    args = [str(binary), "--collector", str(DATA)]
    if config.exists() and json.loads(config.read_text()) != client:
        raise RuntimeError("桌面端已连接其他采集服务")
    if PLIST.exists():
        old_job = plistlib.loads(PLIST.read_bytes())
        if old_job.get("Label") != LABEL or old_job.get("ProgramArguments") != args:
            raise RuntimeError("原服务的启动路径与本机配置不一致，请先检查")
    running = loaded()
    if running and not (PLIST.is_file() and binary.is_file() and token_file.is_file()):
        raise RuntimeError("运行中的服务缺少安装文件，无法安全升级")
    new_token = not token_file.exists()
    token = secrets.token_hex(32) if new_token else token_file.read_text().strip()
    if not token:
        raise RuntimeError("原服务连接令牌为空")

    # Validate each replacement before stopping the old process. The
    # service binary is re-signed for its separate launchd identity.
    staged = stage / binary.name
    shutil.copy2(bundle / "Contents/MacOS/holo-box", staged)
    run("/usr/bin/codesign", "--force", "--sign", "-", "--identifier", LABEL, str(staged))
    run("/usr/bin/codesign", "--verify", "--strict", str(staged))
    job = {
        "Label": LABEL, "ProgramArguments": args, "RunAtLoad": True,
        "KeepAlive": True, "ThrottleInterval": 10,
        "StandardOutPath": str(DATA / "collector.log"),
        "StandardErrorPath": str(DATA / "collector.log"),
    }
    candidate = stage / PLIST.name
    candidate.write_bytes(plistlib.dumps(job))
    run("/usr/bin/plutil", "-lint", str(candidate))
    temp_config = stage / config.name
    temp_config.write_text(json.dumps(client) + "\n")
    if new_token:
        (stage / token_file.name).write_text(token + "\n")
    previous = [binary, PLIST, token_file, config]
    changed = []
    stopped = started = False
    with exclusive(DESKTOP / ".restore.lock"):
        bank = snapshot(previous)
        print(f"更新前副本 · {bank}", flush=True)
        db = DATA / "holo-box.sqlite3"
        initial = not db.exists() and (bank / "desktop.sqlite3").exists()
        if initial:
            shutil.copy2(bank / "desktop.sqlite3", stage / db.name)
    try:
        if running:
            run("/bin/launchctl", "bootout", JOB)
            stopped = True
        if new_token:
            os.link(stage / token_file.name, token_file)
            changed.append(token_file)
        token_file.chmod(0o600)
        if initial:
            # Never replace a collector database created during staging.
            os.link(stage / db.name, db)
            (stage / db.name).unlink()
        for src, dst in [(staged, binary), (candidate, PLIST)]:
            src.replace(dst)
            changed.append(dst)
        start(running)
        started = True
        wait_ready(token)
        temp_config.replace(config)
    except BaseException as cause:
        # Revert executables/configuration only. An already launched service
        # may have received data. Never roll user databases back silently.
        try:
            if started and loaded():
                run("/bin/launchctl", "bootout", JOB)
            for dst in reversed(changed):
                old = bank / dst.name
                if old.exists():
                    revert = stage / dst.name
                    shutil.copy2(old, revert)
                    revert.replace(dst)
                else:
                    dst.unlink(missing_ok=True)
            if stopped:
                start(True)
                wait_ready(token)
        except BaseException as error:
            raise RuntimeError(f"更新失败，旧服务仍需检查。请保留副本 {bank}。{error}") from cause
        raise RuntimeError(f"未应用更新，已还原启动文件。数据库未回写。副本 {bank}。{cause}") from cause
    print(f"采集服务已启动 · {ADDRESS}/v1/status")


if __name__ == "__main__":
    bundle = Path(sys.argv[1]).expanduser().resolve() if len(sys.argv) == 2 else PROJECT / "Holo Box.app"
    try:
        install(bundle)
    except (OSError, RuntimeError, subprocess.CalledProcessError, ValueError, sqlite3.Error) as error:
        sys.exit(f"安装采集服务失败 · {error}")
