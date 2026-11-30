#!/usr/bin/env bash
# Build a developer-only ARM64 APK on Linux or macOS.
#
# Needs Rust 1.95+, the aarch64-linux-android target, JDK (javac/keytool),
# Python 3.11+, Android SDK platform 36, build-tools 36.0.0 and NDK 29.0.14206865.
# Set ANDROID_HOME (or ANDROID_SDK_ROOT), ANDROID_NDK_HOME,
# ANDROID_BUILD_TOOLS or ANDROID_PLATFORM to override the defaults.
# Output: target/android-apk/zigzag-android-debug.apk (or CARGO_TARGET_DIR).
# Uses the standard local debug key, or ANDROID_DEBUG_KEYSTORE.
# No release signing; never commit a keystore or distribute as a release.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
cd "$(dirname "$script")/../.."
fail() { echo "$*" >&2; exit 1; }
[[ $# -le 1 ]] || fail "Unexpected arguments (try --help)"
case "${1:-}" in
    -h|--help) sed -n '2,10p' "$script" | sed 's/^# \{0,1\}//'; exit 0 ;;
    "") ;;
    *) fail "Unknown option: $1 (try --help)" ;;
esac
case "$(uname -s)" in
    Linux) host=linux-x86_64; default_sdk="$HOME/Android/Sdk" ;;
    Darwin) host=darwin-x86_64; default_sdk="$HOME/Library/Android/sdk" ;;
    *) fail "Android packaging currently supports Linux and macOS build hosts." ;;
esac
sdk="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$default_sdk}}"
ndk="${ANDROID_NDK_HOME:-$sdk/ndk/29.0.14206865}"
tools="$sdk/build-tools/${ANDROID_BUILD_TOOLS:-36.0.0}"
platform="$sdk/platforms/${ANDROID_PLATFORM:-android-36}/android.jar"
toolchain="$ndk/toolchains/llvm/prebuilt/$host/bin"
for cmd in cargo javac keytool python3; do
    command -v "$cmd" >/dev/null || fail "Missing required tool: $cmd"
done
for tool in "$toolchain/aarch64-linux-android26-clang" "$toolchain/llvm-strip" \
    "$tools/aapt2" "$tools/d8" "$tools/zipalign" "$tools/apksigner"; do
    [[ -x "$tool" ]] || fail "Missing Android SDK/NDK tool: $tool"
done
[[ -f "$platform" ]] || fail "Missing Android SDK platform: $platform"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$toolchain/aarch64-linux-android26-clang"
export PATH="$toolchain:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
mkdir -p "$CARGO_TARGET_DIR"
CARGO_TARGET_DIR="$(cd "$CARGO_TARGET_DIR" && pwd)"
export CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"
python3 packaging/android/check-manifest.py
key="${ANDROID_DEBUG_KEYSTORE:-$HOME/.android/debug.keystore}"
if [[ ! -f "$key" ]]; then
    mkdir -p "$(dirname "$key")"
    keytool -genkeypair -keystore "$key" -storepass android -keypass android \
        -alias androiddebugkey -dname "CN=Android Debug,O=Android,C=US" -keyalg RSA -keysize 2048 -validity 10000
fi
# Reject an incompatible or unreadable key before the long compilation.
keytool -list -keystore "$key" -storepass android -alias androiddebugkey >/dev/null \
    || fail "Expected a standard Android debug keystore: $key"
cargo build --locked --manifest-path packaging/android/Cargo.toml --target aarch64-linux-android --lib
lib="$CARGO_TARGET_DIR/aarch64-linux-android/debug/libzigzag_android.so"
out="$CARGO_TARGET_DIR/android-apk"
mkdir -p "$out"
tmp="$(mktemp -d "$out/.build.XXXXXX")"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/lib/arm64-v8a"
cp "$lib" "$tmp/lib/arm64-v8a/libzigzag_android.so"
"$(dirname "$CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER")/llvm-strip" --strip-unneeded "$tmp/lib/arm64-v8a/libzigzag_android.so"
# Reuse the same artwork as the desktop packaging. No image conversion
# dependency or duplicate generated PNGs in the repository.
cp -R packaging/android/res "$tmp/res"
mkdir -p "$tmp/res/drawable-nodpi"
cp packaging/macos/AppIcon.png "$tmp/res/drawable-nodpi/zigzag_icon.png"
"$tools/aapt2" compile --dir "$tmp/res" -o "$tmp/resources.zip"
"$tools/aapt2" link -I "$platform" --manifest packaging/android/AndroidManifest.xml \
    -R "$tmp/resources.zip" -o "$tmp/unsigned.apk"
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
"$tools/apksigner" sign --ks "$key" --ks-key-alias androiddebugkey \
    --ks-pass pass:android --key-pass pass:android \
    --out "$tmp/signed.apk" "$tmp/aligned.apk"
"$tools/apksigner" verify --verbose "$tmp/signed.apk"
"$tools/zipalign" -c -P 16 4 "$tmp/signed.apk"
# A successful link alone does not prove that the launcher references our icon.
"$tools/aapt2" dump badging "$tmp/signed.apk" > "$tmp/badging"
grep -Fq "icon='res/mipmap-anydpi-v26/ic_launcher.xml'" "$tmp/badging" \
    || fail "APK is missing its adaptive launcher icon."
mv "$tmp/signed.apk" "$out/zigzag-android-debug.apk"
echo "APK: $out/zigzag-android-debug.apk"
