#!/usr/bin/env bash
# Fetch gpui-mobile at a pinned commit and move it from gpui-pre 0.3.10 to the version
# NoteChest uses. The checkout is ignored by git: third-party code stays out of the repo.
set -euo pipefail
cd "$(dirname "$0")"
rev=7548ebc4b24f00494af9976af8852c7163ded9ce
dir=third_party/gpui-mobile
[ -d "$dir/.git" ] || git clone -q --filter=blob:none https://github.com/longbridge/gpui-mobile.git "$dir"
git -C "$dir" checkout -qf "$rev"
# Our changes to gpui-mobile (Apache-2.0): gpui-pre 0.3.11, no `offscreen` feature or iOS libc pin,
# system bar and keyboard insets, both system bars legible on any background, showing the keyboard
# on request, typing on hardware keyboards, and telling the keyboard the text around the caret and
# what each input wants from it, so that passwords are neither suggested nor learned.
# Also the system fonts for Arabic, Bengali, Devanagari, Hebrew and Thai, whatever they are called,
# and a touch that stops a moving list is not a tap on what happens to be under it.
git -C "$dir" apply ../../patches/gpui-mobile.patch
host="$dir/example/android/gradle/app/src/main"
mkdir -p project/app/src/main/assets/fonts project/app/src/main/java/dev/gpui/mobile
cp "$host/assets/fonts/NotoColorEmoji.ttf" project/app/src/main/assets/fonts/
# Only the host classes gpui-mobile's core needs; the rest pull in camera, maps, etc.
for class in GpuiInputActivity GpuiHelper GpuiClipboard GpuiPathPicker GpuiPlatformView GpuiVideoPlayer GpuiCamera; do
  cp "$host/java/dev/gpui/mobile/$class.java" project/app/src/main/java/dev/gpui/mobile/
done
