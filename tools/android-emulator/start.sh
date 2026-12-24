#!/usr/bin/env bash
# Start the emulator, with a window if NOTECHEST_WINDOW=1. The virtual phone lives in the /avd volume.
set -euo pipefail
avd=/avd/notechest.avd
if [ ! -f "$avd/config.ini" ]; then
  mkdir -p "$avd"
  printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=android-36\n' "$avd" > /avd/notechest.ini
  # Same screen as a common 6.6" phone: 1080x2340 at 450 dpi.
  cat > "$avd/config.ini" <<'INI'
AvdId=notechest
abi.type=x86_64
hw.cpu.arch=x86_64
hw.cpu.ncore=4
hw.ramSize=3072
hw.lcd.width=1080
hw.lcd.height=2340
hw.lcd.density=450
hw.keyboard=no
hw.mainKeys=no
hw.camera.back=none
hw.camera.front=none
hw.audioInput=no
disk.dataPartition.size=4G
image.sysdir.1=system-images/android-36/default/x86_64/
tag.id=default
INI
fi
rm -f "$avd"/*.lock
# In a window the computer's keyboard types into the phone.
mode=(-no-window) keyboard=no
if [ "${NOTECHEST_WINDOW:-0}" = 1 ]; then
  mode=() keyboard=yes
fi
sed -i "s/^hw.keyboard=.*/hw.keyboard=$keyboard/" "$avd/config.ini"
# Software rendering: works on any host, no GPU access needed.
exec /sdk/emulator/emulator -avd notechest "${mode[@]}" -no-audio -no-boot-anim -no-snapshot \
  -no-metrics -gpu swiftshader_indirect -port 5554
