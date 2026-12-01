"""Check that the standalone Android package tracks shared Studio dependencies."""
from pathlib import Path
import tomllib
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[2]


def check(root=ROOT):
    android_dir = root / "packaging/android"
    with (root / "Cargo.toml").open("rb") as f:
        studio = tomllib.load(f)
    with (android_dir / "Cargo.toml").open("rb") as f:
        android = tomllib.load(f)
    manifest = ET.parse(android_dir / "AndroidManifest.xml").getroot()
    apk = manifest.get("{http://schemas.android.com/apk/res/android}versionName")
    if not studio["package"]["version"] == android["package"]["version"] == apk:
        raise ValueError("Update the Android package and APK version to match ZigZag.")
    if studio["package"]["rust-version"] != android["package"]["rust-version"]:
        raise ValueError("Android's minimum Rust version differs from ZigZag.")
    for name, mobile in android["dependencies"].items():
        if name not in studio["dependencies"]:
            continue
        desktop = studio["dependencies"][name]
        mobile = {"version": mobile} if isinstance(mobile, str) else mobile
        desktop = {"version": desktop} if isinstance(desktop, str) else desktop
        if mobile.get("version") != desktop.get("version"):
            raise ValueError(f"Android dependency version differs: {name}")
        if "path" in mobile or "path" in desktop:
            if (android_dir / mobile.get("path", "")).resolve() != (root / desktop.get("path", "")).resolve():
                raise ValueError(f"Android dependency path differs: {name}")
        if name != "eframe" and (
            set(mobile.get("features", [])) != set(desktop.get("features", []))
            or mobile.get("default-features", True) != desktop.get("default-features", True)
        ):
            raise ValueError(f"Android dependency features differ: {name}")
    # eframe's mobile activity must not inherit the desktop window backends.
    features = set(android["dependencies"]["eframe"]["features"])
    if not {"glow", "android-native-activity"} <= features or features & {"x11", "wayland", "accesskit", "clipboard"}:
        raise ValueError("Unexpected Android eframe features.")


if __name__ == "__main__":
    try:
        check()
    except ValueError as error:
        raise SystemExit(str(error))
