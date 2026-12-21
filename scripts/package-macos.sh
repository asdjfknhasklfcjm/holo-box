#!/usr/bin/env bash
# Apple silicon, local ad-hoc signature. No certificate or Apple account needed.
set -euo pipefail
test "$(uname -s)" = Darwin && test "$(uname -m)" = arm64 || exit 2
cd "$(dirname "$0")/.."
if test -n "${RUSTFLAGS:-}" || test -n "${CARGO_ENCODED_RUSTFLAGS:-}"; then
  echo "Use a clean Rust environment so the local path map is applied." >&2
  exit 2
fi
# Rust includes file!() call sites in panic messages even without debug info.
# Pass encoded arguments so an account, workspace or target with spaces works.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/src-tauri/target}"
export CARGO_ENCODED_RUSTFLAGS
CARGO_ENCODED_RUSTFLAGS="$(python3 - <<'PY'
import os
from pathlib import Path
args = []
for path, label in [(Path.home(), 'builder'), (Path.cwd(), 'holo-box'), (Path(os.environ['CARGO_TARGET_DIR']), 'target')]:
    args.append(f'--remap-path-prefix={path.resolve()}=/{label}')
print(chr(31).join(args))
PY
)"
pnpm exec tauri build --bundles app --ci
app="$CARGO_TARGET_DIR/release/bundle/macos/Holo Box.app"
codesign --verify --deep --strict --verbose=1 "$app"
test "$(lipo -archs "$app/Contents/MacOS/holo-box")" = arm64
python3 - "$app" <<'PY'
from pathlib import Path
import sys, os, plistlib, json
bundle = Path(sys.argv[1])/'Contents'
assert plistlib.loads((bundle/'Info.plist').read_bytes())['CFBundleShortVersionString'] == json.loads(Path('package.json').read_text())['version']
for file in bundle.rglob('*'):
    if not file.is_file() or file.is_symlink(): continue
    blob=file.read_bytes()
    for prefix in [Path.home(), Path.cwd(), Path(os.environ['CARGO_TARGET_DIR'])]:
        if bytes(prefix.resolve()) in blob: raise SystemExit(f'Found a local path in {file.name}')
print('Mac bundle verified, paths clean.')
PY
mkdir -p output/native
ditto -c -k --norsrc --keepParent "$app" "output/native/Holo-Box-macOS-arm64.zip"
unzip -tq "output/native/Holo-Box-macOS-arm64.zip"
