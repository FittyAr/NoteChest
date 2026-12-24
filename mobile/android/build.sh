#!/usr/bin/env bash
# Build the Android app (debug). Run from the repo root on the host:
#   scripts/android.sh run mobile/android/build.sh              for phones (arm64)
#   scripts/android.sh run mobile/android/build.sh --emulator   for the emulator (x86_64)
set -euo pipefail
cd "$(dirname "$0")"
abi=arm64-v8a
# One output folder per architecture, so an APK never carries a stale library of the other.
export NOTECHEST_ANDROID_OUT=/cache/notechest-android
if [ "${1:-}" = --emulator ]; then
  shift
  abi=x86_64
  NOTECHEST_ANDROID_OUT+=-emulator
fi
./fetch.sh
cargo ndk -t "$abi" -P 26 -o "$NOTECHEST_ANDROID_OUT/jniLibs" build "$@"
gradle --console=plain -p project --project-cache-dir "$NOTECHEST_ANDROID_OUT/.gradle" :app:assembleDebug
ls -lh "$NOTECHEST_ANDROID_OUT"/app/outputs/apk/debug/*.apk
