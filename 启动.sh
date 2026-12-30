#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f "$0")")"
# Keep library playback in the embedded canvas and use the native audio
# monitor. These settings apply to this launch only.
export TANG_NATIVE_PREVIEW=1
export LIBGL_ALWAYS_SOFTWARE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 WEBKIT_GST_DISABLE_GL_SINK=1
if [[ -x ./native-dist/tang-video ]]; then
  exec ./native-dist/tang-video "$@"
elif [[ -x /opt/tang-video/tang-video ]]; then
  exec /opt/tang-video/tang-video "$@"
fi
bash packaging/native/build.sh
exec ./native-dist/tang-video "$@"
