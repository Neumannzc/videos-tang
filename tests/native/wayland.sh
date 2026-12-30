#!/bin/bash
# Private, headless compositor. Never send events to the login session.
set -euo pipefail
backend=headless
parent=()
if [[ "${TANG_PRIVATE_XVFB:-}" == 1 && "${DISPLAY:-}" = :* && -f "${XAUTHORITY:-}" ]];then
  # Use the private parent framebuffer to read what Wayland actually presents.
  # WebDriver PNG captures can block the WebKit video decoder for ~200 ms.
  backend=x11
  parent=("DISPLAY=$DISPLAY" "XAUTHORITY=$XAUTHORITY")
else
  unset DISPLAY XAUTHORITY
fi
unset WAYLAND_DISPLAY
session=$(mktemp -d -p /tmp tang-wayland-XXXXXXXX)
function close_wayland() {
  if [[ -n "${pid:-}" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi
  python3 -c 'import pathlib,sys,shutil
p=pathlib.Path(sys.argv[1])
assert p.parent==pathlib.Path("/tmp") and p.name.startswith("tang-wayland-")
shutil.rmtree(p)' "$session"
}
trap close_wayland EXIT
export XDG_SESSION_TYPE=wayland GDK_BACKEND=wayland WAYLAND_DISPLAY="$session/wl-test"
export TANG_PRIVATE_WAYLAND=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1
weston=weston
shared=()
if [[ -n "${TANG_WESTON_ROOT:-}" ]]; then
  weston="$TANG_WESTON_ROOT/usr/bin/weston"
  lib="$TANG_WESTON_ROOT/usr/lib/x86_64-linux-gnu"
  shared=("LD_LIBRARY_PATH=$lib:$lib/weston" "WESTON_DATA_DIR=$TANG_WESTON_ROOT/usr/share/weston"
    "WESTON_MODULE_MAP=${backend}-backend.so=$lib/libweston-14/${backend}-backend.so;kiosk-shell.so=$lib/weston/kiosk-shell.so")
fi
env -i PATH=/usr/bin:/bin HOME="$session" LANG=C.UTF-8 XDG_RUNTIME_DIR="$session" "${parent[@]}" "${shared[@]}" "$weston" \
  --backend="$backend" --shell=kiosk-shell.so --renderer=pixman --no-config --socket=wl-test \
  --idle-time=0 --width=1420 --height=920 --log="$session/weston.log" &
pid=$!
for _ in {1..80};do
  if [[ -S "$WAYLAND_DISPLAY" ]]; then break;fi
  if ! kill -0 "$pid" 2>/dev/null; then break;fi
  sleep .1
done
test -S "$WAYLAND_DISPLAY" || { tail -18 "$session/weston.log";exit 1; }
"$@"
