#!/usr/bin/env bash
# Android toolchain for NoteChest, in Docker. Nothing is installed on the host.
#
#   scripts/android.sh build-image     build (or update) the image
#   scripts/android.sh up              start the container
#   scripts/android.sh run CMD...      run a command in the repo, inside the container
#   scripts/android.sh shell           interactive shell
#   scripts/android.sh pair            pair a phone that shows a wireless debugging code
#   scripts/android.sh adb ARGS...     adb (e.g. devices, connect IP:PORT)
#   scripts/android.sh emulator        start a virtual phone (adb name: emulator-5554)
#   scripts/android.sh emulator --window   the same, in a window you can click and type in
#   scripts/android.sh emulator-stop   stop it (its data stays)
#   scripts/android.sh down            stop and remove the containers (caches stay)
#   scripts/android.sh clean           also delete the caches and the images
set -euo pipefail

name=notechest-android
image=notechest-android:latest
root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
emulator=notechest-emulator

running() { [ "$(docker inspect -f '{{.State.Running}}' "$name" 2>/dev/null)" = true ]; }

up() {
  running && return
  docker image inspect "$image" >/dev/null 2>&1 || build_image
  docker rm -f "$name" >/dev/null 2>&1 || true
  local usb=()
  # USB phones work when the bus exists; wireless debugging needs only the network.
  [ -d /dev/bus/usb ] && usb=(-v /dev/bus/usb:/dev/bus/usb --device-cgroup-rule 'c 189:* rmw')
  # Host network: wireless debugging has to reach the phone on the LAN.
  docker run -d --init --name "$name" --network host \
    --user "$(id -u):$(id -g)" \
    -v "$root:/work" -v "$name-cache:/cache" -v "$name-adb:/root/.android" \
    "${usb[@]}" "$image" >/dev/null
  # The adb server runs as root in the container: USB device nodes belong to root.
  docker exec -u 0 -e HOME=/root "$name" adb start-server >/dev/null 2>&1
}

build_image() { docker build -t "$image" "$root/tools/android"; }

enter() {
  up
  local tty=()
  [ -t 0 ] && [ -t 1 ] && tty=(-it)
  # By name only, so the values never show up in a list of processes. See build.sh --release.
  docker exec "${tty[@]}" -e NOTECHEST_KEYSTORE_BASE64 -e NOTECHEST_KEYSTORE_PASSWORD "$name" "$@"
}

# Address of the first phone that advertises the given wireless debugging service.
find_phone() {
  docker exec "$name" adb mdns services | awk -v s="_adb-tls-$1._tcp" '$2 ~ s { print $3; exit }'
}

pair() {
  up
  local addr= code
  echo "On the phone: Wireless debugging > Pair device with pairing code. Keep that window open."
  while :; do
    read -rp "6-digit code shown on the phone: " code || exit 1
    code=${code//[[:space:]]/}
    [[ $code =~ ^[0-9]{6}$ ]] && break
    echo "That is not a 6-digit code."
  done
  # Look the port up only now: it changes every time the phone opens that window.
  for _ in $(seq 15); do
    addr=$(find_phone pairing)
    [ -n "$addr" ] && break
    sleep 1
  done
  [ -n "$addr" ] || { echo "No phone is showing a pairing code on this network." >&2; exit 1; }
  echo "Pairing with $addr"
  # adb reports a wrong code and a closed window with the same "protocol fault".
  docker exec "$name" adb pair "$addr" "$code" \
    || { echo "Not paired: wrong code, or the window was closed. Open it again and retry." >&2; exit 1; }
  addr=$(find_phone connect)
  [ -z "$addr" ] || enter adb connect "$addr"
  enter adb devices -l
}

start_emulator() {
  local window=0 display=()
  if [ "${1:-}" = --window ]; then
    window=1
    # X11 (or XWayland): only the socket and the session's cookie, read-only. The container can
    # see and control the desktop's X11 windows while it runs, so this is never the default.
    [ -n "${DISPLAY:-}" ] && [ -d /tmp/.X11-unix ] || { echo "No X11 display found." >&2; exit 1; }
    display=(-e "DISPLAY=$DISPLAY" -v /tmp/.X11-unix:/tmp/.X11-unix:ro)
    [ -f "${XAUTHORITY:-$HOME/.Xauthority}" ] \
      && display+=(-e XAUTHORITY=/xauthority -v "${XAUTHORITY:-$HOME/.Xauthority}:/xauthority:ro")
  fi
  [ -w /dev/kvm ] || { echo "The emulator needs write access to /dev/kvm." >&2; exit 1; }
  up
  docker image inspect "$emulator:latest" >/dev/null 2>&1 \
    || docker build -t "$emulator:latest" "$root/tools/android-emulator"
  # Asking for the other mode restarts it; the phone's data stays.
  if [ "$(docker inspect -f '{{.State.Running}} {{index .Config.Labels "window"}}' "$emulator" 2>/dev/null)" != "true $window" ]; then
    docker rm -f "$emulator" >/dev/null 2>&1 || true
    # Host network so the adb server of the build container sees it. The emulator only
    # listens on 127.0.0.1.
    docker run -d --init --name "$emulator" --network host --device /dev/kvm --shm-size 1g \
      --label "window=$window" -e "NOTECHEST_WINDOW=$window" "${display[@]}" \
      --user "$(id -u):$(id -g)" --cap-drop ALL --security-opt no-new-privileges \
      -v "$emulator-avd:/avd" "$emulator:latest" >/dev/null
  fi
  echo "Waiting for Android to start..."
  for _ in $(seq 90); do
    if [ "$(docker exec "$name" timeout 5 adb -s emulator-5554 shell getprop sys.boot_completed 2>/dev/null)" = 1 ]; then
      echo "Ready: scripts/android.sh adb -s emulator-5554 ..."
      return
    fi
    sleep 2
  done
  echo "Android did not start. See: docker logs $emulator" >&2
  exit 1
}

cmd=${1:-help}
[ $# -gt 0 ] && shift
case "$cmd" in
  build-image) build_image ;;
  up) up ;;
  run) enter "$@" ;;
  shell) enter bash ;;
  pair) pair ;;
  adb) enter adb "$@" ;;
  emulator) start_emulator "$@" ;;
  emulator-stop) docker rm -f "$emulator" ;;
  down) docker rm -f "$name" "$emulator" ;;
  clean)
    docker rm -f "$name" "$emulator" >/dev/null 2>&1 || true
    docker volume rm -f "$name-cache" "$name-adb" "$emulator-avd"
    docker image rm -f "$image" "$emulator:latest"
    ;;
  *) sed -n '2,14p' "${BASH_SOURCE[0]}" ;;
esac
