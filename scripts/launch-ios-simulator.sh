#!/usr/bin/env bash
# On a freshly booted runner SpringBoard can temporarily reject an app launch
# even after bootstatus succeeds. Retry that specific admission failure once.
# Don't mask a crash, a bad bundle or a missing app.
set -euo pipefail
log=$(mktemp)
trap 'rm "$log"' EXIT
if xcrun simctl launch "$@" 2>"$log"; then
  cat "$log" >&2
  exit 0
else
  status=$?
fi
cat "$log" >&2
if ! grep -q 'FBSOpenApplicationServiceErrorDomain, code=1)' "$log" ||
   ! grep -q 'denied by service delegate (SBMainWorkspace)' "$log"; then
  exit "$status"
fi
echo "Simulator workspace denied the initial launch. Waiting for SpringBoard." >&2
xcrun simctl bootstatus "$1"
sleep 8
xcrun simctl launch "$@"
