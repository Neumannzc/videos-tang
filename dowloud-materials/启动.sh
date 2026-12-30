#!/usr/bin/env bash
set -eu
cd -- "$(dirname -- "$(readlink -f "$0")")"
if curl --noproxy '*' -fsS --max-time 2 -H 'X-Tang-Client: web' http://127.0.0.1:18766/api/config >/dev/null 2>&1; then
  exec xdg-open http://127.0.0.1:18766/
fi
exec .venv/bin/python server.py --open
