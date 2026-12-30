#!/usr/bin/env bash
# Optional developer demo. Does not install software or change the normal application profile.
set -euo pipefail
cd -- "$(dirname -- "$(readlink -f "$0")")"
exec python3 -u tests/native/agent_demo.py "$@"
