#!/usr/bin/env bash
# Verify existing vm inputs, or explicitly populate a local cache with --fetch.
# Never installs packages on the host or mounts the images.
set -euo pipefail
cd "$(dirname "$0")/../.."
[[ $EUID != 0 && "$(dpkg --print-architecture)" = amd64 ]]
. /etc/os-release
[[ "$ID" = ubuntu && "$VERSION_ID" = 26.04 ]]
case "${1:-}" in
  --fetch) fetch=1 ;;
  '') fetch=0 ;;
  *) echo 'Usage: bash tests/native/guest-prepare.sh [--fetch]' >&2; exit 2 ;;
esac
python3 tests/native/prepare_fixtures.py "$@"
mkdir -p .build/vm/{qemu-debs,qemu}
(
  cd .build/vm
  base=ubuntu-base-26.04.1-base-amd64.tar.gz
  url='https://cdimage.ubuntu.com/ubuntu-base/releases/26.04/release'
  if (( fetch )); then
    for file in SHA256SUMS SHA256SUMS.gpg; do
      curl --proto '=https' --fail --silent --show-error --location "$url/$file" -o "$file"
    done
  fi
  gpgv --keyring /usr/share/keyrings/ubuntu-archive-keyring.gpg SHA256SUMS.gpg SHA256SUMS
  if (( fetch )) && [[ ! -e "$base" ]]; then
    curl --proto '=https' --fail --location --retry 2 "$url/$base" -o "$base.part"
    grep -F " *$base" SHA256SUMS | sed 's/$/.part/' | sha256sum -c -
    mv "$base.part" "$base"
  fi
  grep -F " *$base" SHA256SUMS | sha256sum -c -
  if (( fetch )); then
    kernel="${TANG_TEST_KERNEL:-$(uname -r)}"
    [[ "$kernel" =~ ^[0-9.-]+-generic$ ]]
    (
      cd qemu-debs
      apt-get download qemu-system-x86 qemu-system-common qemu-system-data seabios \
        libpmem1 libndctl6 libdaxctl1 libfdt1 librdmacm1t64 libslirp0 libaio1t64 "linux-image-$kernel"
      for f in ./*.deb; do dpkg-deb --extract "$f" ../qemu; done
    )
    printf '%s\n' "$kernel" > test-kernel
  fi
  kernel=$(cat test-kernel)
  [[ "$kernel" =~ ^[0-9.-]+-generic$ && -f "qemu/boot/vmlinuz-$kernel" ]]
  LD_LIBRARY_PATH="$PWD/qemu/usr/lib/x86_64-linux-gnu" qemu/usr/bin/qemu-system-x86_64 --version
)
if (( fetch )); then
  bash tests/native/guest-deps.sh plan
  bash tests/native/guest-deps.sh fetch
fi
TANG_VM_PREPARE=1 python3 tests/native/guest_disks.py
