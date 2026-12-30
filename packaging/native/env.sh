#!/usr/bin/env bash
# Optional unpacked Ubuntu toolchain for isolated CI runners.
TANG_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
export TANG_ROOT
export TANG_RESOURCES="$TANG_ROOT/native-dist/resources"
local_build="$TANG_ROOT/.build/native"
sys="$local_build/sysroot"
if [[ -d "$sys/usr/lib/rust-1.93" && ":$PATH:" != *":$sys/usr/bin:"* ]]; then
  export PATH="$sys/usr/bin:$PATH"
  export LD_LIBRARY_PATH="$sys/usr/lib/x86_64-linux-gnu:$sys/usr/lib/rust-1.93/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
  export LIBRARY_PATH="$sys/usr/lib/x86_64-linux-gnu${LIBRARY_PATH:+:$LIBRARY_PATH}"
  export PKG_CONFIG_PATH="$sys/usr/lib/x86_64-linux-gnu/pkgconfig:$sys/usr/share/pkgconfig${PKG_CONFIG_PATH:+:$PKG_CONFIG_PATH}"
  export PKG_CONFIG="${PKG_CONFIG:-$TANG_ROOT/packaging/native/pkg-config-sysroot.sh}"
  export CPATH="$sys/usr/include:$sys/usr/include/x86_64-linux-gnu${CPATH:+:$CPATH}"
  export CARGO_HOME="$local_build/cargo"
  export CARGO_TARGET_DIR="$local_build/target"
fi
if [[ -z "${RUSTFLAGS:-}" && -z "${CARGO_ENCODED_RUSTFLAGS:-}" ]]; then
  # Inline panic sites in local path dependencies can carry absolute paths.
  # Separate the fields with Cargo's unit separator, including for roots with
  # spaces. The more specific registry mapping must take precedence.
  export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$TANG_ROOT=/tang/src"$'\x1f'"--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry=/cargo/registry"
fi
export CARGO_HTTP_TIMEOUT=150
export CARGO_NET_RETRY=4
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-10}"
if [[ -d "$TANG_ROOT/.build/headless/usr/bin" && ":$PATH:" != *":$TANG_ROOT/.build/headless/usr/bin:"* ]]; then
  export PATH="$TANG_ROOT/.build/headless/usr/bin:$PATH"
fi
unset local_build sys
