#!/usr/bin/env bash
# Build the Android app. Run from the repo root on the host:
#   scripts/android.sh run mobile/android/build.sh              debug, for phones (arm64)
#   scripts/android.sh run mobile/android/build.sh --emulator   debug, for the emulator (x86_64)
#   scripts/android.sh run mobile/android/build.sh --release    signed APK and AAB (arm64)
# --release needs NOTECHEST_KEYSTORE_BASE64 and NOTECHEST_KEYSTORE_PASSWORD (see
# docs/RELEASING.md) and leaves the files in packaging/out.
set -euo pipefail
cd "$(dirname "$0")"
abi=arm64-v8a mode=debug
# One output folder per architecture, so an APK never carries a stale library of the other.
export NOTECHEST_ANDROID_OUT=/cache/notechest-android
case "${1:-}" in
  --emulator) shift; abi=x86_64; NOTECHEST_ANDROID_OUT+=-emulator ;;
  --release) shift; mode=release; NOTECHEST_ANDROID_OUT+=-release ;;
esac
# Only Gradle gets the key: not the build scripts of the crates.
keystore=${NOTECHEST_KEYSTORE_BASE64:-} password=${NOTECHEST_KEYSTORE_PASSWORD:-}
unset NOTECHEST_KEYSTORE_BASE64 NOTECHEST_KEYSTORE_PASSWORD
if [ "$mode" = release ] && { [ -z "$keystore" ] || [ -z "$password" ]; }; then
  echo "A release needs NOTECHEST_KEYSTORE_BASE64 and NOTECHEST_KEYSTORE_PASSWORD." >&2
  exit 1
fi
./fetch.sh
gradle=(gradle --console=plain -p project --project-cache-dir "$NOTECHEST_ANDROID_OUT/.gradle")
if [ "$mode" = debug ]; then
  cargo ndk -t "$abi" -P 26 -o "$NOTECHEST_ANDROID_OUT/jniLibs" build "$@"
  "${gradle[@]}" :app:assembleDebug
  ls -lh "$NOTECHEST_ANDROID_OUT"/app/outputs/apk/debug/*.apk
  exit
fi
cargo ndk -t "$abi" -P 26 -o "$NOTECHEST_ANDROID_OUT/jniLibs" build --locked --release "$@"
file=$(umask 077 && mktemp)
trap 'rm -f -- "$file"' EXIT
base64 -d <<<"$keystore" > "$file"
# --no-daemon: no process that knows the password stays behind.
NOTECHEST_KEYSTORE=$file NOTECHEST_KEYSTORE_PASSWORD=$password \
  "${gradle[@]}" --no-daemon :app:assembleRelease :app:bundleRelease
version=$(sed -n 's/^version = "\(.*\)"/\1/p' ../../Cargo.toml | head -1)
out=../../packaging/out
mkdir -p "$out"
cp "$NOTECHEST_ANDROID_OUT/app/outputs/apk/release/app-release.apk" "$out/NoteChest-$version-android-arm64.apk"
cp "$NOTECHEST_ANDROID_OUT/app/outputs/bundle/release/app-release.aab" "$out/NoteChest-$version-android.aab"
"$ANDROID_HOME/build-tools/36.0.0/apksigner" verify --print-certs "$out/NoteChest-$version-android-arm64.apk"
ls -lh "$out"/NoteChest-"$version"-android*
