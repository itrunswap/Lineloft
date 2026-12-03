import contextlib
import io
import json
from pathlib import Path
import platform
import shutil
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import package
from develop import ROOT, file_hash, read_json


class PackageTests(unittest.TestCase):
    def test_release_rejects_stale_or_dirty_checkout(self):
        binaries = Path("unused")
        record = {"source_commit": "abc123", "source_dirty": False}
        for checkout in [{"source_commit": "def456", "source_dirty": False},
                         {"source_commit": "abc123", "source_dirty": True}]:
            with self.subTest(checkout=checkout), patch.object(package, "read_json", return_value=record), \
                    patch.object(package, "source_revision", return_value=checkout):
                with self.assertRaisesRegex(ValueError, "differs from the recorded"):
                    package.package(ROOT, binaries, binaries, require_clean=True)

    def test_platform_metadata_has_independent_identity(self):
        product = read_json(ROOT / "crates/product_config/product.json")
        for channel, identity in product["channels"].items():
            plist = package.macos_plist(product, channel, "1.27.0")
            self.assertEqual(plist["CFBundleIdentifier"], identity["app_id"])
            self.assertEqual(
                plist["CFBundleURLTypes"][0]["CFBundleURLSchemes"],
                ["lineloft", "lineloft-cli", "lineloft-dock-action"],
            )
            desktop = package.desktop_entry(product, channel)
            self.assertIn("x-scheme-handler/lineloft", desktop)
            installer = package.windows_installer(product, channel, "1.27.0", "Lineloft")
            self.assertIn(identity["instance_id"] + "-Instance-Mutex", installer)
            self.assertIn(f'AppId={identity["app_id"]}', installer)
            self.assertIn("Classes\\lineloft", installer)

    @unittest.skipUnless(sys.platform == "win32", "Windows portable package layout")
    def test_verified_portable_layout_and_tamper_detection(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            binaries = root / "bin"
            binaries.mkdir()
            for name in ["lineloft.exe", "cli.exe", "conpty.dll", "OpenConsole.exe"]:
                (binaries / name).write_bytes(b"fixture-binary")
            licenses = root / "assets/licenses.md"
            licenses.parent.mkdir()
            licenses.write_text("Fixture third-party notices\n", encoding="utf-8")
            for relative in ["crates/product_config/product.json", "crates/lineloft/Cargo.toml",
                             "crates/lineloft/resources/branding/app-icon.ico", "Cargo.lock"]:
                target = root / relative
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(ROOT / relative, target)
            record = {"schema_version": 1, "platform": sys.platform, "architecture": platform.machine(),
                      "channel": "dev", "profile": "release",
                      "product_sha256": file_hash(root / "crates/product_config/product.json"),
                      "cargo_lock_sha256": file_hash(root / "Cargo.lock"),
                      "licenses_sha256": file_hash(licenses),
                      "binaries": {name: file_hash(binaries / name) for name in ["lineloft.exe", "cli.exe", "conpty.dll", "OpenConsole.exe"]}}
            capability_report = binaries / "lineloft-capabilities.json"
            capability_report.write_text(json.dumps({"requested_features": [], "errors": []}), encoding="utf-8")
            record.update(features=[], capabilities_sha256=file_hash(capability_report))
            (binaries / "lineloft-build.json").write_text(json.dumps(record), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "clean source commit"):
                package.package(root, binaries, root / "unversioned-release", require_clean=True)
            self.assertFalse((root / "unversioned-release").exists())
            output = root / "output"
            with contextlib.redirect_stdout(io.StringIO()):
                archive_path = package.package(root, binaries, output)
            with zipfile.ZipFile(archive_path) as archive:
                self.assertIn("Lineloft Dev/Lineloft.exe", archive.namelist())
                self.assertIn("Lineloft Dev/bin/lineloft.exe", archive.namelist())
                self.assertEqual(archive.read("Lineloft Dev/third-party-licenses.md"), licenses.read_bytes())
                self.assertEqual(archive.read("Lineloft Dev/lineloft-capabilities.json"), capability_report.read_bytes())
                self.assertNotIn("Lineloft.exe", archive.namelist())
                self.assertFalse(any("webrtc" in name.lower() or "livekit" in name.lower() for name in archive.namelist()))
            checksum = archive_path.with_name(archive_path.name + ".sha256").read_text(encoding="ascii")
            self.assertEqual(checksum, f"{file_hash(archive_path)}  {archive_path.name}\n")
            with self.assertRaises(FileExistsError):
                package.package(root, binaries, output)
            original_report = capability_report.read_bytes()
            capability_report.write_text('{"requested_features":["full"],"errors":[]}', encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "Capability audit is missing or changed"):
                package.package(root, binaries, root / "changed-capabilities")
            self.assertFalse((root / "changed-capabilities").exists())
            capability_report.write_bytes(original_report)
            for name in ["lineloft.exe", "conpty.dll"]:
                original = (binaries / name).read_bytes()
                (binaries / name).write_bytes(b"tampered")
                with self.assertRaisesRegex(ValueError, "binary changed"):
                    package.package(root, binaries, root / "new-output")
                self.assertFalse((root / "new-output").exists())
                (binaries / name).write_bytes(original)
            licenses.write_text("Changed notices", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "licenses changed"):
                package.package(root, binaries, root / "changed-licenses")
            self.assertFalse((root / "changed-licenses").exists())
            licenses.unlink()
            with self.assertRaisesRegex(ValueError, "licenses are missing"):
                package.package(root, binaries, root / "missing-licenses")
            self.assertFalse((root / "missing-licenses").exists())


if __name__ == "__main__":
    unittest.main()
