#!/bin/bash
# This script requires only a normal user with access to KVM. No host files
# shared into the guest. vdb and vdc contain only test inputs and are read-only.
set -euo pipefail
cd "$(dirname "$0")/../../.build/vm"
[[ $EUID != 0 ]]
export LD_LIBRARY_PATH="$PWD/qemu/usr/lib/x86_64-linux-gnu"
export QEMU_MODULE_DIR="$LD_LIBRARY_PATH/qemu"
export TMPDIR="$PWD"
kernel=$(cat test-kernel)
[[ "$kernel" =~ ^[0-9.-]+-generic$ ]]
opts=(-nodefaults -no-user-config -no-reboot -net none -display none -monitor none -serial stdio
  -machine "q35,accel=kvm" -cpu host -m 6144 -smp 4 -L "$PWD/qemu/usr/share/qemu"
  -bios "$PWD/qemu/usr/share/seabios/bios-256k.bin" -kernel "$PWD/qemu/boot/vmlinuz-$kernel"
  -append "quiet loglevel=4 console=ttyS0 root=/dev/vda rw rootfstype=ext4 init=/tang-test-init panic=-1 apparmor=1 security=apparmor"
  -drive "file=../native/guest/base.img,format=raw,if=virtio,snapshot=on"
  -drive "file=../native/guest/dependencies.img,format=raw,if=virtio,readonly=on"
  -drive "file=../native/guest/tests.img,format=raw,if=virtio,readonly=on"
  -sandbox "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny")
timeout 620s qemu/usr/bin/qemu-system-x86_64 "${opts[@]}"</dev/null >../native/guest/guest.log 2>&1 || { tail -32 ../native/guest/guest.log; exit 1; }
tail -35 ../native/guest/guest.log
grep -q '^TANG-VM-PASSED' ../native/guest/guest.log
