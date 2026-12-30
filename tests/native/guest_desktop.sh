#!/bin/bash
set -euo pipefail
[[ -x /tang-test-init && $EUID != 0 && "$HOME" == /home/studio ]]
trap 'echo TANG-FAIL desktop "$1" line "$LINENO"; tail -c 800 "$HOME"/last.json 2>/dev/null || true' ERR
cd "$HOME"
export NO_AT_BRIDGE=1 XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share" XDG_CACHE_HOME="$HOME/.cache"
export XDG_CURRENT_DESKTOP=GNOME TANG_IDLE_SECONDS=10
work="$HOME/headless"
components="$XDG_DATA_HOME/tang-video/native/components"
cli() { tang-video-cli --workspace "$work" "$@"; }
stop_engine() {
  cli shutdown > /dev/null
  for _ in {1..100};do [[ -e "$work/.tang-workspace/owner.json" ]] || return 0; sleep .05;done
  return 1
}
case "$1" in
 standard)
  [[ -z "${DISPLAY:-}" && -z "${WAYLAND_DISPLAY:-}" ]]
  cli --init import_assets '{"files":["/test/source.mp4"]}' > last.json
  cli create_video '{"name":"First","seconds":1,"count":1,"vision":false,"resolution":540,"device":"cpu","delivery":"export"}' >last.json
  jq -e '.result.state=="done" and .result.output.encoder=="libx264"' last.json
  sheet=$(jq -er '.result.manifestPath' last.json)
  result=$(jq -er '.result.outputPath' last.json)
  echo "$(jq -er '.sha256' "$sheet")  $result"|sha256sum --quiet -c -
  echo "TANG-VM-HEADLESS-OFFLINE standard $(du -sk "$components")"
  cli runtime.configure '{"action":"enable"}' >last.json
  cli runtime.detect > last.json
  jq -e '[.result.health[]|select(.state=="error")]|length==0' last.json
  target=$(jq -er '.result.health[]|select(.part=="media")|.path' last.json)
  [[ "$target" == "$components"/media-* ]]
  printf 'damaged\n' >"$target/ffprobe"
  cli runtime.detect >last.json
  jq -e '.result.health[]|select(.part=="media")|.state=="error"' last.json
  printf 'not a signed component\n' > damaged.kit
  if cli runtime.install '{"parts":["media"],"kit":"/home/studio/damaged.kit"}' >last.json 2>&1; then exit 1;fi
  cli runtime.install '{"parts":["media"],"kit":"/test/runtime.tangkit"}' >last.json
  cli runtime.detect >last.json
  jq -e '.result.health[]|select(.part=="media")|.state=="ok"' last.json
  cli inspect '{"links":["BV0000000001:3"]}' >last.json
  jq -e '.result[0].page==3' last.json
  stop_engine
  echo TANG-VM-REPAIRED-PRIVATE-RUNTIME;;
 models)
  for key in cpu clip-int8 sensevoice-int8; do
    cli runtime.model.import "$(jq -cn --arg id "$key" '{id:$id,path:("/test/"+$id+".tangmodel")}')"
    if [[ "$key" != cpu ]]; then
      cli runtime.model.activate "$(jq -cn --arg id "$key" '{id:$id}')"
    fi
  done
  cli runtime.detect >last.json
  media=$(jq -er '.result.health[]|select(.part=="media")|.path' last.json)
  LD_LIBRARY_PATH="$media/lib" "$media/ffmpeg" -v error -nostdin -y -f lavfi -i color=red:s=480x270:r=25:d=3 \
    -f lavfi -i color=blue:s=480x270:r=25:d=3 -i /test/voice.wav -filter_complex '[0:v][1:v]concat=n=2:v=1:a=0[out]' \
    -map '[out]' -map 2:a -t 6 -c:v libx264 -c:a aac -pix_fmt yuv420p sample.mp4
  cli import_assets '{"files":["/home/studio/sample.mp4"]}' >last.json
  id=$(jq -er '.result[0].asset' last.json)
  echo "$id" > sample.id
  cli create_video "{\"name\":\"Guest\",\"ids\":[\"$id\"],\"seconds\":3,\"count\":2,\"queries\":[\"蓝色\",\"红色\"],\"captions\":true,\"vision\":true,\"title\":\"中文标题\",\"resolution\":540,\"device\":\"cpu\",\"delivery\":\"review\"}" >last.json
  jq -e '.result.state=="review" and .result.decisions[0].chosen.label=="纯蓝色" and .result.decisions[1].chosen.label=="纯红色"' last.json
  cli open_film "$(jq -c '{id:.result.film}' last.json)" > project.json
  jq -e '[.result.items[]|select(.kind=="text")]|length>1' project.json
  cli control_video "$(jq -c '{id:.result.id,revision:.result.revision,action:"approve"}' last.json)" >result.json
  jq -e '.result.state=="done" and .result.output.media.duration==3000' result.json
  stop_engine
  store="$XDG_DATA_HOME/tang-video/native/local-models/store"
  jq -e '.vision=="clip-int8" and .voice=="sensevoice-int8"' "$store/active.json"
  [[ ! -e /opt/tang-video/resources/models ]]
  echo "TANG-VM-MODELS-CPU-SPEECH-VISION $(du -sk "$store")";;
 desktop)
  head -c 32 /dev/urandom|base64 > demo-key
  gnome-keyring-daemon --unlock --components=secrets < demo-key >/dev/null
  gnome-keyring-daemon --start --components=secrets >/dev/null
  cli models '{"action":"save","api":"openai-completions","label":"local-test","models":"fixture","baseUrl":"http://127.0.0.1:1/v1","key":"guest-inert-test-only"}' >last.json
  jq -e '.result.secure and .result.profiles[-1].hasKey and (.result.profiles[-1].temporary|not)' last.json
  stop_engine
  cli snapshot >last.json
  jq -e '.result.models.profiles[-1].hasKey' last.json
  cli models "$(jq -c '{action:"delete",id:.result.models.active}' last.json)" >/dev/null
  stop_engine
  echo TANG-VM-SECRET-SERVICE
  export PULSE_SERVER="unix:$XDG_RUNTIME_DIR/tang-test-pulse"
  pulseaudio -n --daemonize=yes --exit-idle-time=-1 --disable-shm=yes --log-target="file:$HOME/audio.log" \
    -L "module-native-protocol-unix socket=$XDG_RUNTIME_DIR/tang-test-pulse" -L "module-null-sink sink_name=tang rate=48000 channels=2"
  pactl list short sinks
  private="$components/$(jq -r '.dirs.python' "$components/active.json")/bin/python3.12"
  export WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1 TANG_BIN=/opt/tang-video TANG_RESOURCES=/opt/tang-video/resources
  GDK_BACKEND=x11 "$private" -B /test/guest_ui.py
  (
    unset DISPLAY XAUTHORITY
    name=wayland-tang-test
    export XDG_SESSION_TYPE=wayland GDK_BACKEND=wayland WAYLAND_DISPLAY="$XDG_RUNTIME_DIR/$name"
    weston --backend=headless --shell=kiosk-shell.so --renderer=pixman --no-config --socket="$name" \
      --idle-time=0 --width=1600 --height=1050 --log=/tmp/tang-weston.log &
    pid=$!
    trap 'kill "$pid" 2>/dev/null || true' EXIT
    for _ in {1..90}; do if [[ -S "$WAYLAND_DISPLAY" ]]; then break;fi; sleep .1;done
    test -S "$WAYLAND_DISPLAY" || { tail -20 /tmp/tang-weston.log;exit 1; }
    "$private" -B /test/guest_ui.py
  );;
 reinstall)
  cli list_productions >last.json
  jq -e '[.result[]|select(.state=="done")]|length==2' last.json
  cli library_search >last.json
  jq -e '.result|length==2' last.json
  stop_engine;;
 *) exit 22;;
esac
