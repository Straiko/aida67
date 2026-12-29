#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export ANDROID_HOME="${ANDROID_HOME:-/home/root2506/Android/Sdk}"
export JAVA_HOME="${JAVA_HOME:-/usr/lib/jvm/java-17-openjdk-amd64}"
NDK_BIN="$ANDROID_HOME/ndk/27.1.12297006/toolchains/llvm/prebuilt/linux-x86_64/bin"

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$NDK_BIN/aarch64-linux-android26-clang"
export CC_aarch64_linux_android="$NDK_BIN/aarch64-linux-android26-clang"
export AR_aarch64_linux_android="$NDK_BIN/llvm-ar"

echo "==> Cross-compiling libaida67_android.so (aarch64-linux-android)..."
(cd "$ROOT" && cargo build --release -p aida67-android-ffi --target aarch64-linux-android)

JNI_DIR="$ROOT/android/app/src/main/jniLibs/arm64-v8a"
mkdir -p "$JNI_DIR"
cp "$ROOT/target/aarch64-linux-android/release/libaida67_android.so" "$JNI_DIR/libaida67_android.so"
file "$JNI_DIR/libaida67_android.so"

echo "==> Building signed Android APK (Gradle 8.9 + JDK 17)..."
(cd "$ROOT/android" && ./gradlew --no-daemon assembleRelease)

mkdir -p "$ROOT/dist"
cp "$ROOT/android/app/build/outputs/apk/release/app-release.apk" "$ROOT/dist/aida67-android-arm64.apk"
ls -lh "$ROOT/dist/aida67-android-arm64.apk"
