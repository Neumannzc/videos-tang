#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
source packaging/native/env.sh
export TANG_BUILD_DIR="$PWD/native-dist"
bash packaging/native/build.sh
python3 packaging/native/package.py "$@"
