# Android emulator for NoteChest: tests the app without a phone. Use it through
# `scripts/android.sh emulator`. It needs /dev/kvm, but no privileged container.
#
# Building this image accepts the Android SDK License Agreement
# (https://developer.android.com/studio/terms) on behalf of whoever builds it.
#
# Google's own archives, pinned by checksum. The system image is plain AOSP: no Google apps.
# Versions and checksums: https://dl.google.com/android/repository/repository2-3.xml and
# https://dl.google.com/android/repository/sys-img/android/sys-img2-3.xml

FROM debian:trixie-slim AS base
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl unzip \
 && rm -rf /var/lib/apt/lists/*

FROM base AS emulator
RUN set -eu; mkdir /sdk; cd /tmp; \
    curl -fsSLo e.zip https://dl.google.com/android/repository/emulator-linux_x64-16970787.zip; \
    echo "5f7314368fc6c05c937f6991bb4106214dc389e7  e.zip" | sha1sum -c -; \
    unzip -q e.zip -d /sdk; rm e.zip

FROM base AS system
RUN set -eu; mkdir -p /sdk/system-images/android-36/default; cd /tmp; \
    curl -fsSLo s.zip https://dl.google.com/android/repository/sys-img/android/x86_64-36_r02.zip; \
    echo "829c076e8ff448a336097ae25a355b495ba36e2c  s.zip" | sha1sum -c -; \
    unzip -q s.zip -d /sdk/system-images/android-36/default; rm s.zip

FROM base
RUN apt-get update \
 && apt-get install -y --no-install-recommends libx11-6 libx11-xcb1 libxcb1 libxcb-cursor0 \
      libxext6 libxi6 libxkbfile1 libxcomposite1 libxcursor1 libxdamage1 libxtst6 libxrandr2 \
      libsm6 libice6 libgl1 libegl1 libpulse0 libnss3 libnspr4 libdbus-1-3 libfontconfig1 \
      libdrm2 libgbm1 libasound2t64 libbsd0 libglib2.0-0t64 zlib1g \
 && rm -rf /var/lib/apt/lists/*
COPY --from=emulator /sdk /sdk
COPY --from=system /sdk /sdk
COPY start.sh /start.sh
RUN mkdir -p /sdk/platforms /sdk/platform-tools && install -d -m 0777 /avd
ENV ANDROID_SDK_ROOT=/sdk ANDROID_HOME=/sdk ANDROID_USER_HOME=/avd ANDROID_AVD_HOME=/avd HOME=/avd
CMD ["bash", "/start.sh"]
