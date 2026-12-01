"""Regression checks for Android's independent Cargo package."""
from pathlib import Path
import runpy
import shutil
import tempfile
import unittest

check = runpy.run_path(str(Path(__file__).with_name("check-manifest.py")))["check"]
ROOT = Path(__file__).resolve().parents[2]


class ManifestTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for name in ("Cargo.toml", "packaging/android/Cargo.toml", "packaging/android/AndroidManifest.xml"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(ROOT / name, path)

    def change(self, name, old, new):
        path = self.root / name
        text = path.read_text()
        self.assertIn(old, text)
        path.write_text(text.replace(old, new, 1))

    def test_current_manifests(self):
        check(self.root)

    def test_version_drift(self):
        self.change("packaging/android/AndroidManifest.xml", 'android:versionName="', 'android:versionName="invalid-')
        with self.assertRaisesRegex(ValueError, "APK version"):
            check(self.root)

    def test_dependency_version_drift(self):
        self.change("packaging/android/Cargo.toml", 'anyhow = "1"', 'anyhow = "2"')
        with self.assertRaisesRegex(ValueError, "dependency version differs: anyhow"):
            check(self.root)

    def test_dependency_features_drift(self):
        self.change("packaging/android/Cargo.toml", 'roxmltree = { version = "0.21", default-features = false }',
                    'roxmltree = "0.21"')
        with self.assertRaisesRegex(ValueError, "dependency features differ: roxmltree"):
            check(self.root)

    def test_vendored_dependency_path_drift(self):
        self.change("packaging/android/Cargo.toml", '../../vendor/vectorcraft-trace', '../../vendor/wrong')
        with self.assertRaisesRegex(ValueError, "dependency path differs: vectorcraft-trace"):
            check(self.root)

    def test_desktop_window_backend_leak(self):
        self.change("packaging/android/Cargo.toml", '"android-native-activity"', '"android-native-activity", "x11"')
        with self.assertRaisesRegex(ValueError, "eframe features"):
            check(self.root)


if __name__ == "__main__":
    unittest.main()
