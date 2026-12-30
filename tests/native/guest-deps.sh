#!/bin/bash
# Populate only the offline VM cache. Host package state stays read-only.
set -euo pipefail
cd "$(dirname "$0")/../.."
test "$EUID" -ne 0
build="$PWD/.build/native/guest"
vm="$PWD/.build/vm"
mkdir -p "$build/debs/partial"
base="$vm/ubuntu-base-26.04.1-base-amd64.tar.gz"
(cd "$vm" && gpgv --keyring /usr/share/keyrings/ubuntu-archive-keyring.gpg SHA256SUMS.gpg SHA256SUMS && grep -F " *$(basename "$base")" SHA256SUMS | sha256sum -c -)
tar -xOzf "$base" var/lib/dpkg/status > "$build/base.status"
options=(--no-install-recommends --yes -o Debug::NoLocking=1 -o "Dir::State::status=$build/base.status"
    -o "Dir::Cache::archives=$build/debs" -o "Dir::State::extended_states=$build/extended_states" -o Dir::Cache::pkgcache="" -o Dir::Cache::srcpkgcache="" -o Acquire::Retries=1)
mapfile -t packages < <(python3 -c 'from pathlib import Path
for s in Path("packaging/native/depends.txt").read_text().strip().split(","):print(s.split()[0])')
support=(apparmor xvfb xauth dbus-x11 libglib2.0-bin desktop-file-utils xdotool busybox-static procps util-linux
  libgtk-3-bin gnome-keyring libsecret-tools weston webkitgtk-webdriver pulseaudio pulseaudio-utils jq)
case "${1:-}" in
  plan) apt-get --print-uris --download-only "${options[@]}" install "${packages[@]}" > "$build/runtime.list"
        apt-get --print-uris --download-only "${options[@]}" install "${packages[@]}" "${support[@]}" > "$build/guest.list"
        grep -E 'Need to get|disk space|newly installed|需要下载' "$build"/*.list || true;;
  fetch)
    python3 - <<'PY'
from pathlib import Path
import os
build=Path('.build/native/guest')
for line in (build/'guest.list').read_text().splitlines():
    if not line.startswith("'"):continue
    name=line.split()[1]
    assert Path(name).name==name and name.endswith('.deb')
    for base in (Path('.build/vm/guest-debs'),Path('.build/native/debs')):
        if (base/name).is_file() and not (build/'debs'/name).exists():
            os.link(base/name,build/'debs'/name)
PY
    apt-get --download-only "${options[@]}" install "${packages[@]}" "${support[@]}";;
  *) echo 'Use plan or fetch'; exit 2;;
esac
