#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/../.."
source packaging/native/env.sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export TANG_BIN="$CARGO_TARGET_DIR/release"
export PYTHONUNBUFFERED=1
unset TANG_TEST_HOLD TANG_TEST_FAILURE TANG_TEST_PLATFORM
case "${1:-core}" in
  quick|ubuntu|installed) ;;
  core|faults|ui|all) bash packaging/native/build.sh ;;
  *) echo '请选择 quick、core、faults、ui、installed、ubuntu 或 all' >&2; exit 2 ;;
esac
exec python3 tests/native/suite.py "${1:-core}"
