#!/usr/bin/env bash
# pkg-config's include and link flags must point at the unpacked SDK. x11-dl
# also embeds libdir as a runtime lookup path, which must be the target's.
set -eu
if [[ "${CARGO_PKG_NAME:-}" == x11-dl && " $* " == *" --variable=libdir "* ]]; then
  exec /usr/bin/pkg-config --define-variable=prefix=/usr "$@"
fi
exec /usr/bin/pkg-config "$@"
