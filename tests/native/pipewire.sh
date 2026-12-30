#!/usr/bin/env bash
# Private PipeWire instance with one virtual sink. Policy only, no hardware discovery.
set -euo pipefail
scope=$(mktemp -d -p /tmp tang-pw-XXXXXXXX)
children=()
function cleanup_sound() {
  local child
  for child in "${children[@]}"; do kill "$child" 2>/dev/null || true; done
  for child in "${children[@]}"; do wait "$child" 2>/dev/null || true; done
  python3 -c 'from pathlib import Path
import sys,shutil
folder=Path(sys.argv[1])
assert folder.parent==Path("/tmp") and folder.name.startswith("tang-pw-")
shutil.rmtree(folder)' "$scope"
}
trap cleanup_sound EXIT
private=(env -i "HOME=$scope" "XDG_RUNTIME_DIR=$scope" "PIPEWIRE_RUNTIME_DIR=$scope" "PATH=/usr/bin:/bin" "LANG=C.UTF-8"
         "DBUS_SYSTEM_BUS_ADDRESS=unix:path=$scope/no-system" "DBUS_SESSION_BUS_ADDRESS=unix:path=$scope/no-session")
function start_service() {
  "${private[@]}" "$@" >>"$scope/pipewire.log" 2>&1 &
  children=("$!" "${children[@]}")
}
start_service pipewire
for _ in {1..60}; do
  if [[ -S "$scope/pipewire-0" ]]; then break; fi
  sleep 0.1
done
[[ -S "$scope/pipewire-0" ]] || { cat "$scope/pipewire.log" >&2; exit 1; }
start_service wireplumber --profile policy
start_service pipewire-pulse
export PULSE_SERVER="unix:$scope/pulse/native" TANG_TEST_PULSE=1
export PULSE_COOKIE="$scope/.cookie"
for _ in {1..60}; do
  if [[ -S "$scope/pulse/native" ]] && pactl list short sinks | grep -q auto_null; then break; fi
  sleep 0.1
done
pactl list short sinks | grep -q auto_null || { cat "$scope/pipewire.log" >&2; exit 1; }
for child in "${children[@]}"; do kill -0 "$child" || { cat "$scope/pipewire.log" >&2; exit 1; }; done
"$@"
