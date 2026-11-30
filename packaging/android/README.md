# Experimental Android Studio port

Base: upstream ZigZag 0.1.15 (d5dbea5). This branch reuses the existing
Studio and Rust embroidery engine. It is not a separate Android editor.

## Build on Linux

Install the Android SDK (platform 36 and build-tools 36.0.0), NDK
29.0.14206865, Java/keytool, Python 3 and the Rust ARM64 target:

```sh
rustup target add aarch64-linux-android
export ANDROID_SDK_ROOT="$HOME/Android/Sdk"
export CARGO_TARGET_DIR="$HOME/.cache/zigzag-android-target"
packaging/android/build-apk.sh
"$ANDROID_SDK_ROOT/platform-tools/adb" install -r "$CARGO_TARGET_DIR/android-apk/zigzag-android-debug.apk"
```

The APK uses an isolated experimental package ID, NativeActivity, OpenGL
ES, the upstream compact layout and app-private storage. No internet,
Bluetooth or broad storage permission is requested.

## Current scope

- Core and Studio cross-compilation for ARM64.
- NativeActivity entry point and debug APK packaging.
- Existing touch pinch/pan logic and default compact UI.
- Desktop-only agent programs, updater and quit capability disabled.
- Native file picking is explicitly unavailable until a Storage Access
  Framework adapter is implemented; import/export is not yet usable through
  the Android UI.
- Accessibility bridge, clipboard, stylus-specific input, hardware keyboard,
  pause/resume and activity recreation need device validation.
- The standalone Cargo package builds the shared Studio source as a cdylib.
  The desktop manifest and lockfile are untouched. Unused desktop entry
  points produce warnings in the Android build.
- APK is a debug build, not tuned for size or performance.

## Next checkpoints

1. Install and launch on Redmi Pad 2, record logcat and validate drawing,
   pinch/pan, compact layout, background/foreground and orientation.
2. Add native Android file picker and export using content URIs, not raw paths.
3. Test PES and DST parity with desktop on representative designs.
4. Adapt pen/palm rejection, keyboard/IME, touch targets and side panels.
5. Evaluate WGPU/Vulkan, performance and Android accessibility integration.
6. Add repeatable regression tests before proposing upstream changes.
