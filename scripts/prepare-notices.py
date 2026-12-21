#!/usr/bin/env python3
"""Collect distribution notices from installed, locked dependencies without downloading code."""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
RES = ROOT / "src-tauri/resources"
TOOLS = RES / "media-tools"
OUTPUT = RES / "notices/Third-Party-Notices.txt"
entries = []
texts = {}


def licenses(folder):
    return sorted(f for f in folder.iterdir() if f.is_file() and not f.is_symlink()
                  and re.match(r"^(licen[cs]e|copying|copyright|notice|third.party.license)", f.name, re.I))


def include(label, files):
    if not files:
        raise ValueError("No notice file found for " + label)
    ids = []
    for f in files:
        contents = f.read_text(encoding="utf-8", errors="replace").strip()
        if contents:
            ids.append(str(texts.setdefault(contents, len(texts) + 1)))
    entries.append(f"{label}   [{', '.join(ids)}]")


def collect_js():
    # Resolve relative to each dependency to respect pnpm's exact version graph.
    queue = [(ROOT, name) for name in json.loads((ROOT / "package.json").read_text(encoding="utf-8"))["dependencies"]]
    seen = set()
    while queue:
        parent, name = queue.pop(0)
        module = next(p / "node_modules" / name for p in (parent, *parent.parents)
                      if (p / "node_modules" / name / "package.json").is_file())
        folder = module.resolve()
        pkg = json.loads((folder / "package.json").read_text(encoding="utf-8"))
        label = f"{name} {pkg['version']}"
        if label in seen:
            continue
        seen.add(label)
        include(f"npm   {label}   {pkg['license']}", licenses(folder))
        queue.extend((folder, n) for n in pkg.get("dependencies", {}))


def collect_rust():
    packages = {}
    for target in ("aarch64-apple-darwin", "aarch64-apple-ios", "aarch64-linux-android", "x86_64-pc-windows-msvc"):
        output = subprocess.check_output([
            "cargo", "metadata", "--locked", "--format-version=1", "--filter-platform", target,
        ], cwd=ROOT / "src-tauri")
        for p in json.loads(output)["packages"]:
            packages[p["id"]] = p
    packages = list(packages.values())
    folders = {p["name"]: Path(p["manifest_path"]).parent for p in packages}
    # A few crates ship their licenses only at the workspace root.
    shared = {"alloc-stdlib": "alloc-no-stdlib", "tauri-plugin": "tauri", "selectors": "cssparser"}
    for p in sorted(packages, key=lambda x: (x["name"], x["version"])):
        if p["source"] is None:
            continue
        name, version = p["name"], p["version"]
        folder = Path(p["manifest_path"]).parent
        files = licenses(folder)
        if not files and name in shared:
            files = licenses(folders[shared[name]])
        if not files and name in {"ndk", "ndk-sys", "ndk-context", "webview2-com", "webview2-com-sys", "webview2-com-macros", "jni-sys-macros"}:
            repo = "ndk" if name.startswith("ndk") else "webview2-com" if name.startswith("webview2-") else name
            files = [RES / "notices" / f"{repo}-LICENSE.txt"]
        if not files and "github.com/madsmtm/objc2" in (p["repository"] or ""):
            files = [RES / "notices/objc2-LICENSE.md"]
        url = f"https://crates.io/api/v1/crates/{name}/{version}/download"
        include(f"Rust   {name} {version}   {p['license']}   {url}", files)


def main():
    include("Deno", [RES / "notices/deno-LICENSE.md"])
    include("yt-dlp desktop executables, FFmpeg and FFprobe", [RES / "notices/GPL-3.0.txt"])
    collect_js()
    collect_rust()
    with OUTPUT.open("w", encoding="utf-8") as out:
        print("Holo Box · Third-party software notices\n", file=out)
        print((TOOLS / "NOTICE.txt").read_text(encoding="utf-8"), file=out)
        print("The build inventory below also includes build-time tools. Numbers point to the texts that follow.", file=out)
        print("Sources for unmodified Rust packages are available at the links next to each package.\n", file=out)
        print("\n".join(entries), file=out)
        for body, number in texts.items():
            print(f"\n\n----- [{number}] -----\n\n{body}", file=out)
    print(f"Wrote {len(entries)} references and {len(texts)} distinct texts to {OUTPUT.name}")


if __name__ == "__main__":
    main()
