#!/usr/bin/env python3
"""Prepare the byte-verified macOS and Windows media tools for the application bundle."""
import concurrent.futures
import hashlib
import io
import os
import platform
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "src-tauri/resources/media-tools"
RELEASES = (
    (
        "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06/yt-dlp_macos",
        "4cc85940e10e5d7f8705d1461dba87fda6d9f703fc3ea3de978349c4492c1417",
        "raw", ("yt-dlp",),
    ),
    (
        "https://github.com/denoland/deno/releases/download/v2.9.8/deno-aarch64-apple-darwin.zip",
        "9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e",
        "zip", ("deno",),
    ),
    (
        "https://github.com/aagedal/ffmpeg-apple-silicon/releases/download/v9.0.2-1/ffmpeg-9.0.2-full-macos-arm64.zip",
        "004ed3719259c9ce973b82ae399ada187bba62b2eba0c09e7751524b15cbaec3",
        "zip", ("ffmpeg", "ffprobe"),
    ),
)


WINDOWS = (
    (
        "https://github.com/yt-dlp/yt-dlp/releases/download/2026.12.06/yt-dlp.exe",
        "ac8abef21e2c2a6a341cff7969b05497aad40390b22beb5ab1bd1cdcf8792df5",
        "raw", ('yt-dlp.exe',),
    ),
    (
        "https://github.com/denoland/deno/releases/download/v2.9.8/deno-x86_64-pc-windows-msvc.zip",
        "cba84b26e0df5ae7f74fc66b86a95b866872a86292ebd84fa1e959927edd93bf",
        "zip", ('deno.exe',),
    ),
    (
        "https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip",
        "b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd",
        "zip", ('ffmpeg.exe', 'ffprobe.exe'),
    ),
)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def install(release):
    url, checksum, kind, names = release
    manifest = OUTPUT / f".{names[0]}.sha256"
    if manifest.exists():
        saved = manifest.read_text().splitlines()
        if saved and saved[0] == checksum and len(saved) == 1 + len(names) and all(
            (OUTPUT / name).is_file() and digest((OUTPUT / name).read_bytes()) == expected
            for name, expected in zip(names, saved[1:])
        ):
            return
    request = urllib.request.Request(url, headers={"User-Agent": "HoloBox desktop bundle"})
    for attempt in range(3):
        try:
            with urllib.request.urlopen(request, timeout=90) as response:
                archive = response.read(512 * 1024 * 1024)
            break
        except OSError:
            if attempt == 2:
                raise
            time.sleep((attempt + 1) * 3)
    if digest(archive) != checksum:
        raise RuntimeError(f"Checksum mismatch for {url}")
    if kind == "zip":
        with zipfile.ZipFile(io.BytesIO(archive)) as file:
            binaries = {
                name: file.read(next(member for member in file.namelist() if Path(member).name == name))
                for name in names
            }
    else:
        binaries = {names[0]: archive}
    for name, data in binaries.items():
        temp = OUTPUT / f".{name}.part"
        temp.write_bytes(data)
        temp.chmod(0o755)
        os.replace(temp, OUTPUT / name)
    manifest.write_text("\n".join([checksum, *(digest(binaries[name]) for name in names)]) + "\n")
    print("Prepared " + ", ".join(names), flush=True)


if __name__ == "__main__":
    if "--windows" in sys.argv or platform.system() == "Windows":
        OUTPUT = ROOT / "src-tauri/resources/windows-tools"
        selected = WINDOWS
    elif platform.system() == "Darwin" and platform.machine() == "arm64":
        selected = RELEASES
    else:
        raise SystemExit("Media tools require Apple Silicon or x64 Windows.")
    OUTPUT.mkdir(parents=True, exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as queue:
        list(queue.map(install, selected))
