#!/bin/bash
# Init process for a disposable, offline VM. Never run on a normal machine.
if [[ $$ != 1 || $0 != /tang-test-init ]]; then exit 71; fi
set -euo pipefail
export PATH=/usr/sbin:/usr/bin:/sbin:/bin LANG=C.UTF-8 HOME=/root DEBIAN_FRONTEND=noninteractive
mount -t proc proc /proc
stop_vm() {
  status=$?; sync
  echo "TANG-VM-EXIT $status"
  echo b > /proc/sysrq-trigger
}
trap stop_vm EXIT
mount -t sysfs sysfs /sys
mount -t securityfs securityfs /sys/kernel/security
mount -t tmpfs tmpfs /run
mkdir -p /dev/pts /dev/shm /run/lock /run/user /mnt /test
mount -t devpts devpts /dev/pts -o gid=5,mode=620,ptmxmode=666
mount -t tmpfs tmpfs /dev/shm -o mode=1777
mount -o ro,noload -t ext4 /dev/vdb /mnt
mount -o ro,noload -t ext4 /dev/vdc /test
mount -o remount,rw /
echo 1 > /proc/sys/kernel/apparmor_restrict_unprivileged_userns
hostname tang-vm
printf '127.0.0.1 localhost tang-vm\n' > /etc/hosts
. /etc/os-release
echo "TANG-VM-START $PRETTY_NAME $(uname -r) · AppArmor userns $(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns)"
if ! bash /test/guest.sh; then
  echo TANG-VM-FAILED
  exit 1
fi
echo TANG-VM-PASSED
