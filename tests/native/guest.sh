#!/bin/bash
# Runs only inside the disposable Ubuntu Base guest, with no network devices.
set -euo pipefail
[[ -x /tang-test-init && -b /dev/vdc && -r /test/standard.deb && $EUID = 0 ]]
trap 'echo "TANG-FAIL guest $LINENO"; tail -10 /tmp/tang-apt.log' ERR
printf '#!/bin/sh\nexit 101\n' > /usr/sbin/policy-rc.d
chmod +x /usr/sbin/policy-rc.d
printf 'path-include=/usr/share/doc/tang-video/*\n' > /etc/dpkg/dpkg.cfg.d/zz-tang-docs
entry=/test/standard.deb
echo "TANG-VM-INSTALL $entry"
apt-get --no-install-recommends -y install /mnt/*.deb "$entry" >/tmp/tang-apt.log 2>&1
for name in node nodejs python python3 pi ffmpeg ffprobe; do
  if command -v "$name";then echo "TANG-FAIL system $name"; exit 1;fi
done
echo "TANG-VM-NO-RUNTIME $(dpkg-query --show tang-video)"
aa-enabled
busybox ip link set lo up
interfaces=(/sys/class/net/*)
[[ ${#interfaces[@]} -eq 1 && "${interfaces[0]}" == /sys/class/net/lo ]]
useradd --create-home --shell /bin/bash studio
install -d -m 700 -o studio -g studio "/run/user/$(id -u studio)"
dbus-uuidgen --ensure
mkdir -p /tmp/.X11-unix
chmod 1777 /tmp/.X11-unix
headless() {
  runuser -u studio -- env HOME=/home/studio LANG=C.UTF-8 XDG_RUNTIME_DIR="/run/user/$(id -u studio)" \
    bash /test/guest_desktop.sh "$@"
}
desktop() {
  runuser -u studio -- env HOME=/home/studio LANG=C.UTF-8 XDG_RUNTIME_DIR="/run/user/$(id -u studio)" XDG_SESSION_TYPE=x11 \
    xvfb-run -a -s '-screen 0 1600x1050x24 -nolisten tcp' dbus-run-session -- bash /test/guest_desktop.sh "$@"
}
verify_package() {
  desktop-file-validate /usr/share/applications/tang-video.desktop
  test -z "$(dpkg --verify tang-video)"
  for file in /opt/tang-video/tang* /opt/tang-video/resources/*.so /opt/tang-video/resources/gstreamer/*.so; do
    if ldd "$file" | grep 'not found'; then exit 1;fi
  done
  echo "TANG-VM-VERIFY $(dpkg-query --show tang-video) $(du -sk /opt/tang-video)"
}
verify_package
headless standard
headless models
desktop desktop
cd /home/studio
find headless -type f -name '*.mp4' -exec sha256sum {} + > /tmp/outputs
test -s /tmp/outputs
dpkg --purge tang-video
test ! -e /opt/tang-video
test ! -e /usr/bin/tang-video-cli
test ! -e /usr/share/applications/tang-video.desktop
sha256sum --quiet -c /tmp/outputs
test -s headless/.tang-workspace/index.sqlite
dpkg -i /test/standard.deb >>/tmp/tang-apt.log 2>&1
headless reinstall
dpkg --purge tang-video
sha256sum --quiet -c /tmp/outputs
echo 'TANG-VM-REMOVE-REINSTALL: inputs, edits, exports and catalog preserved'
