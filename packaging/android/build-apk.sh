#!/usr/bin/env bash
# Developer-only ARM64 APK; no release signing or network/storage permissions.
set -euo pipefail
cd "$(dirname "$0")/../.."
sdk="${ANDROID_SDK_ROOT:-${ANDROID_HOME:-$HOME/Android/Sdk}}"
ndk="${ANDROID_NDK_HOME:-$sdk/ndk/29.0.14206865}"
tools="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-36.0.0}"
platform="$sdk/platforms/${ANDROID_PLATFORM:-android-36}/android.jar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ndk/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang"
export PATH="$(dirname "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"):$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
cargo build --locked --manifest-path packaging/android/Cargo.toml --target aarch64-linux-android --lib
lib="$CARGO_TARGET_DIR/aarch64-linux-android/debug/libzigzag_android.so"
out="$CARGO_TARGET_DIR/android-apk"
mkdir -p "$out"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/lib/arm64-v8a"
cp "$lib" "$tmp/lib/arm64-v8a/libzigzag_android.so"
"$(dirname "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER")/llvm-strip" --strip-unneeded "$tmp/lib/arm64-v8a/libzigzag_android.so"
"$tools/aapt2" link -I "$platform" --manifest packaging/android/AndroidManifest.xml -o "$tmp/unsigned.apk"
mkdir -p "$tmp/classes" "$tmp/dex"
javac --release 8 -classpath "$platform" -d "$tmp/classes" packaging/android/java/org/zigzag/experimental/StudioActivity.java
"$tools/d8" --min-api 26 --lib "$platform" --output "$tmp/dex" "$tmp/classes/org/zigzag/experimental/StudioActivity.class"
python3 - "$tmp" <<'ZIP'
import sys, zipfile
from pathlib import Path
root = Path(sys.argv[1])
name = "lib/arm64-v8a/libzigzag_android.so"
with zipfile.ZipFile(root / "unsigned.apk", "a", compression=zipfile.ZIP_STORED) as apk:
    apk.write(root / name, name)
    apk.write(root / "dex/classes.dex", "classes.dex")
ZIP
"$tools/zipalign" -P 16 -f 4 "$tmp/unsigned.apk" "$tmp/aligned.apk"
key="${ANDROID_DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}"
if [[ ! -f "$key" ]]; then
    mkdir -p "$(dirname "$key")"
    keytool -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias androiddebugkey -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000
fi
"$tools/apksigner" sign --ks "$key" --ks-pass pass:android --key-pass pass:android \
    --out "$out/zigzag-android-debug.apk" "$tmp/aligned.apk"
"$tools/apksigner" verify --verbose "$out/zigzag-android-debug.apk"
echo "APK: $out/zigzag-android-debug.apk"
