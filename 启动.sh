#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f "$0")")"
if [[ -x ./native-dist/tang-video ]]; then
  exec ./native-dist/tang-video "$@"
elif [[ -x /opt/tang-video/tang-video ]]; then
  exec /opt/tang-video/tang-video "$@"
fi
bash packaging/native/build.sh
exec ./native-dist/tang-video "$@"
