#!/usr/bin/env bash
# Headless tests use one private UNIX-only sound server per session.
set -euo pipefail
pulse="$PWD/.build/native/pulse/usr"
run="$(mktemp -d -p /tmp tang-sound-XXXXXXXX)"
export PULSE_SERVER="unix:$run/native" TANG_TEST_PULSE=1
cleanup() {
  if [[ -n "${silence:-}" ]]; then kill "$silence" 2>/dev/null || true; wait "$silence" || true; fi
  if [[ -n "${server:-}" ]]; then kill "$server" 2>/dev/null || true; wait "$server" || true; fi
  python3 -c 'import pathlib,sys,shutil
p=pathlib.Path(sys.argv[1])
assert p.parent==pathlib.Path("/tmp") and p.name.startswith("tang-sound-")
shutil.rmtree(p)' "$run"
}
trap cleanup EXIT
if [[ -x "$pulse/bin/pulseaudio" ]]; then
  bins=("$pulse/bin/pulseaudio" -p "$(echo "$pulse"/lib/pulse-*/modules)")
else
  bins=(pulseaudio)
fi
HOME="$run" XDG_RUNTIME_DIR="$run" LD_LIBRARY_PATH="$pulse/lib/x86_64-linux-gnu/pulseaudio:$(echo "$pulse"/lib/pulse-*/modules)" \
 DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/tang-test "${bins[@]}" -n --use-pid-file=no --exit-idle-time=-1 \
 --disable-shm=yes --disallow-exit --daemonize=no --log-level=error --log-target="file:$run/pulse.log" \
 -L "module-native-protocol-unix socket=$run/native auth-anonymous=1" \
 -L "module-null-sink sink_name=tang rate=48000 channels=2" &
server=$!
for i in {1..70}; do if [[ -S "$run/native" ]] && pactl list short sinks |grep -q tang; then break; fi; sleep .1; done
pactl list short sinks |grep -q tang || { cat "$run/pulse.log"; exit 1; }
# Optional active-device control. The idle null sink otherwise queues up
# to two seconds of simulated audio between independent clients.
if [[ "${TANG_AUDIO_ACTIVE:-0}" == 1 ]]; then
 HOME="$run" XDG_RUNTIME_DIR="$run" pacat --playback --raw --rate=48000 --channels=2 --format=s16le --latency-msec=25 </dev/zero &
 silence=$!
 for i in {1..50}; do if pactl list short sink-inputs |grep -q .; then break; fi; sleep .1; done
 kill -0 "$silence"
fi
"$@"
