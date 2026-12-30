#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
source packaging/native/env.sh
export TANG_BUILD_DIR="$PWD/native-dist"
cargo run -q --release --locked -p tang-protocol --example bindings -- --check
npm run typecheck
node packaging/native/web.mjs
python3 packaging/native/resources.py "$@"
cargo build --workspace --locked --release
target="${CARGO_TARGET_DIR:-$PWD/target}/release"
for name in tang-video tangd tang-video-cli; do
  install -m 755 "$target/$name" "$TANG_BUILD_DIR/.$name.new"
  mv -f "$TANG_BUILD_DIR/.$name.new" "$TANG_BUILD_DIR/$name"
done
