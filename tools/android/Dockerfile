# Android build environment for NoteChest. Everything Android-related (JDK, SDK, NDK,
# Gradle, adb, the Rust Android target) lives in this image, never on the host.
# Use it through scripts/android.sh.
#
# Building this image accepts the Android SDK License Agreement
# (https://developer.android.com/studio/terms) on behalf of whoever builds it.
#
# The SDK packages are Google's own archives, pinned by checksum. `sdkmanager` is avoided:
# it now downloads an unpinned "Android CLI" and reports usage metrics to Google.
# Versions and checksums: https://dl.google.com/android/repository/repository2-3.xml

# The stages below download independently, so BuildKit runs them in parallel.
FROM rust:1.100.1-trixie AS base
RUN apt-get update \
 && apt-get install -y --no-install-recommends openjdk-21-jdk-headless unzip \
 && rm -rf /var/lib/apt/lists/*

FROM base AS sdk
RUN set -eu; mkdir -p /sdk/platforms /sdk/build-tools; cd /tmp; \
    get() { curl -fsSLo "$1" "https://dl.google.com/android/repository/$1"; echo "$2  $1" | sha1sum -c -; }; \
    get platform-tools_r37.0.3-linux.zip e1579b288a7ae4e9bc28dedec6a154d78b3c04ed; \
    get platform-36_r02.zip 2c1a80dd4d9f7d0e6dd336ec603d9b5c55a6f576; \
    get build-tools_r36_linux.zip b0b6376977657e8ad9b969bacf4093601da2c6fb; \
    unzip -q platform-tools_r37.0.3-linux.zip -d /sdk; \
    unzip -q platform-36_r02.zip -d p; mv p/* /sdk/platforms/android-36; \
    unzip -q build-tools_r36_linux.zip -d b; mv b/* /sdk/build-tools/36.0.0

FROM base AS ndk
RUN set -eu; cd /tmp; \
    curl -fsSLO https://dl.google.com/android/repository/android-ndk-r28c-linux.zip; \
    echo "a7b54a5de87fecd125a17d54f73c446199e72a64  android-ndk-r28c-linux.zip" | sha1sum -c -; \
    unzip -q android-ndk-r28c-linux.zip; mv android-ndk-r28c /ndk

FROM base AS gradle
RUN set -eu; cd /tmp; \
    curl -fsSLO https://services.gradle.org/distributions/gradle-9.4.1-bin.zip; \
    echo "2ab2958f2a1e51120c326cad6f385153bb11ee93b3c216c5fccebfdfbb7ec6cb  gradle-9.4.1-bin.zip" | sha256sum -c -; \
    unzip -q gradle-9.4.1-bin.zip; mv gradle-9.4.1 /gradle

FROM base
RUN rustup target add aarch64-linux-android x86_64-linux-android \
 && cargo install --locked --version 4.1.2 cargo-ndk
COPY --from=sdk /sdk /opt/android-sdk
COPY --from=ndk /ndk /opt/android-sdk/ndk/28.2.13676358
COPY --from=gradle /gradle /opt/gradle

# Caches live in a named volume, writable by the host user the container runs as.
RUN mkdir -p /cache/cargo /cache/gradle /cache/target /cache/home \
 && chmod -R 0777 /cache

# RUSTUP_TOOLCHAIN: use the image's toolchain instead of the "stable" that
# rust-toolchain.toml asks for, which would be downloaded again.
ENV ANDROID_HOME=/opt/android-sdk \
    ANDROID_NDK_HOME=/opt/android-sdk/ndk/28.2.13676358 \
    PATH=/opt/android-sdk/platform-tools:/opt/gradle/bin:$PATH \
    RUSTUP_TOOLCHAIN=1.100.1 \
    CARGO_HOME=/cache/cargo \
    CARGO_TARGET_DIR=/cache/target \
    GRADLE_USER_HOME=/cache/gradle \
    HOME=/cache/home

WORKDIR /work
CMD ["sleep", "infinity"]
