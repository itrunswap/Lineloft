import tempfile
import io
import json
from pathlib import Path
from types import SimpleNamespace
import subprocess
import unittest
from unittest.mock import patch
import zipfile
import tarfile

import develop


class ToolCacheTests(unittest.TestCase):
    def test_webrtc_is_only_prepared_for_optional_audio_or_collaboration(self):
        self.assertEqual(develop.requested_features(""), set())
        self.assertEqual(develop.requested_features("", ["cargo", "check", "--features", "lineloft/full"]), {"full"})
        with patch.object(develop.sys, "platform", "win32"), \
             patch.object(develop.platform, "machine", return_value="AMD64"), \
             patch.object(develop, "visual_studio_environment", return_value={}), \
             patch.object(develop, "read_json", side_effect=lambda _: {"windows_x64": {"cmake": {}, "conpty": {}, "webrtc": {}}}), \
             patch.object(develop, "prepare_tool", return_value=Path("fixture")) as prepare:
            environment = develop.build_environment(Path("fixture"), True)
            self.assertEqual({call.args[0] for call in prepare.call_args_list}, {"cmake", "conpty"})
            self.assertNotIn("LK_CUSTOM_WEBRTC", environment)
            prepare.reset_mock()
            environment = develop.build_environment(Path("fixture"), True, {"collaboration"})
            self.assertIn("webrtc", {call.args[0] for call in prepare.call_args_list})
            self.assertIn("LK_CUSTOM_WEBRTC", environment)

    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.cache = Path(self.temporary.name)
        self.archive = self.cache / "tool.zip"
        with zipfile.ZipFile(self.archive, "w") as archive:
            archive.writestr("bin/tool.exe", b"fixture")
        self.tool = {"filename": "tool.zip", "sha256": develop.file_hash(self.archive),
                     "required": ["bin/tool.exe"], "url": "https://invalid.example/tool.zip"}

    def test_offline_miss_does_not_download(self):
        self.archive.unlink()
        with patch("urllib.request.urlopen") as download:
            with self.assertRaisesRegex(RuntimeError, "Offline cache miss"):
                develop.prepare_tool("test", self.tool, self.cache, True)
            download.assert_not_called()

    def test_corrupt_archive_is_rejected(self):
        self.archive.write_bytes(b"corrupt")
        with self.assertRaisesRegex(RuntimeError, "SHA-256"):
            develop.prepare_tool("test", self.tool, self.cache, True)
        self.assertFalse((self.cache / "installed").exists())

    def test_reuse_and_installed_file_tampering(self):
        installed = develop.prepare_tool("test", self.tool, self.cache, True)
        self.assertEqual(installed, develop.prepare_tool("test", self.tool, self.cache, True))
        (installed / "bin/tool.exe").write_bytes(b"changed")
        with self.assertRaisesRegex(RuntimeError, "has changed"):
            develop.prepare_tool("test", self.tool, self.cache, True)

    def test_missing_member_does_not_mark_installation_complete(self):
        self.tool["required"] = ["missing.exe"]
        with self.assertRaisesRegex(RuntimeError, "Required artifact member missing"):
            develop.prepare_tool("test", self.tool, self.cache, True)
        self.assertEqual(list(self.cache.rglob(".lineloft-artifact.json")), [])
        self.assertFalse((self.cache / "installed/.prepare.lock").exists())

    def test_traversal_checked_before_extracting_any_file(self):
        with zipfile.ZipFile(self.archive, "w") as archive:
            archive.writestr("safe", b"fixture")
            archive.writestr("../escaped", b"bad")
        with self.assertRaisesRegex(ValueError, "Unsafe archive"):
            develop.extract_archive(self.archive, self.cache / "output")
        self.assertFalse((self.cache / "output/safe").exists())
        self.assertFalse((self.cache / "escaped").exists())

    def test_symlink_rejected(self):
        link = zipfile.ZipInfo("link")
        link.create_system = 3
        link.external_attr = 0o120777 << 16
        with zipfile.ZipFile(self.archive, "w") as archive:
            archive.writestr(link, "../escaped")
        with self.assertRaisesRegex(ValueError, "symbolic link"):
            develop.extract_archive(self.archive, self.cache / "output")

    def test_other_preparation_lock_preserved(self):
        directory = self.cache / "installed"
        directory.mkdir()
        lock = directory / ".prepare.lock"
        lock.write_text("other process", encoding="utf-8")
        with self.assertRaisesRegex(RuntimeError, "Another preparation"):
            develop.prepare_tool("test", self.tool, self.cache, True)
        self.assertEqual(lock.read_text(encoding="utf-8"), "other process")

    def test_tar_traversal_rejected_before_extraction(self):
        archive_path = self.cache / "tool.tar.gz"
        with tarfile.open(archive_path, "w:gz") as archive:
            for name in ["safe", "../escaped"]:
                entry = tarfile.TarInfo(name)
                entry.size = 7
                archive.addfile(entry, io.BytesIO(b"fixture"))
        with self.assertRaisesRegex(ValueError, "Unsafe archive"):
            develop.extract_archive(archive_path, self.cache / "output")
        self.assertFalse((self.cache / "output/safe").exists())

    def test_stamp_cannot_omit_required_files(self):
        installed = develop.prepare_tool("test", self.tool, self.cache, True)
        stamp = installed / ".lineloft-artifact.json"
        stamp.write_text('{"archive_sha256":"' + self.tool["sha256"] + '","files":{}}', encoding="utf-8")
        with self.assertRaisesRegex(RuntimeError, "invalid file list"):
            develop.prepare_tool("test", self.tool, self.cache, True)


class BuildTests(unittest.TestCase):
    def test_explicit_build_identifier_overrides_ci_number(self):
        values = {
            "LINELOFT_BUILD_ID": "42",
            "GITHUB_RUN_NUMBER": "17",
            "LINELOFT_COMMIT_SHA": "test-source",
            "LINELOFT_BUNDLE": "true",
        }
        with patch.dict(develop.os.environ, values, clear=True), patch.object(develop.sys, "platform", "linux"):
            environment = develop.build_environment(Path("unused"), True)
        self.assertEqual(environment["LINELOFT_BUILD_ID"], "42")
        self.assertEqual(environment["LINELOFT_COMMIT_SHA"], "test-source")
        self.assertEqual(environment["LINELOFT_BUNDLE"], "true")

    def test_windows_build_reuses_identical_locked_runtime_but_rejects_changed_runtime(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            output = root / "target/debug"
            output.mkdir(parents=True)
            runtime = root / "conpty"
            for relative, content in {
                "crates/lineloft/RELEASE_CHANNEL": "stable",
                "crates/lineloft/Cargo.toml": '[package]\ndefault-run = "lineloft"\n',
                "crates/product_config/product.json": "{}",
                "Cargo.lock": "fixture",
                "tools.lock.json": "{}",
                "target/debug/lineloft.exe": "editor fixture",
                "target/debug/cli.exe": "cli fixture",
                "conpty/runtimes/win-x64/native/conpty.dll": "conpty fixture",
                "conpty/build/native/runtimes/x64/OpenConsole.exe": "console fixture",
            }.items():
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(content, encoding="utf-8")

            def run(command, **options):
                if "--output" in command:
                    Path(command[command.index("--output") + 1]).write_text(
                        '{"requested_features": []}', encoding="utf-8")
                return subprocess.CompletedProcess(command, 0)

            arguments = SimpleNamespace(source=root, profile="dev", jobs=2, offline=True, features="")
            environment = {"LINELOFT_CONPTY_DIR": str(runtime)}
            with patch.object(develop.sys, "platform", "win32"), \
                 patch.object(develop, "TOOLS_LOCK", root / "tools.lock.json"), \
                 patch.object(develop, "checked_run", side_effect=run):
                develop.build(arguments, environment)
                record = develop.read_json(output / "lineloft-build.json")
                for name in ("conpty.dll", "OpenConsole.exe"):
                    self.assertEqual(record["binaries"][name], develop.file_hash(output / name))
                with patch.object(develop.shutil, "copy2", side_effect=PermissionError("runtime in use")) as copy:
                    develop.build(arguments, environment)
                    copy.assert_not_called()
                    (runtime / "runtimes/win-x64/native/conpty.dll").write_text("new runtime", encoding="utf-8")
                    with self.assertRaisesRegex(PermissionError, "runtime in use"):
                        develop.build(arguments, environment)
                    copy.assert_called_once()
                    self.assertEqual(record, develop.read_json(output / "lineloft-build.json"))


class LicenseTests(unittest.TestCase):
    def test_report_is_complete_and_failure_preserves_previous_asset(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for relative in ["assets/themes/LICENSES", "assets/icons/LICENSES",
                             "assets/fonts/ibm-plex-sans/license.txt", "assets/fonts/lilex/OFL.txt",
                             "assets/fonts/jetbrains-mono/OFL.txt", "assets/fonts/inter/OFL.txt",
                             "Cargo.lock", "crates/assets/src/assets.rs"]:
                path = root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(relative, encoding="utf-8")
            archive_path = root / "native.zip"
            with zipfile.ZipFile(archive_path, "w") as archive:
                archive.writestr("LICENSE.md", "Native dependency notices")
            lock_path = root / "tools.json"
            lock_path.write_text(json.dumps({
                "cargo_about": {"x86_64-pc-windows-msvc": {"required": ["cargo-about.exe"]}},
                "native_licenses": {"x86_64-pc-windows-msvc": {"license_member": "LICENSE.md"}},
            }), encoding="utf-8")
            arguments = SimpleNamespace(source=root, cache=root, offline=True, features="full")
            failed = False

            def run(command, **options):
                if command[0] == "rustc":
                    return subprocess.CompletedProcess(command, 0, "host: x86_64-pc-windows-msvc\n")
                self.assertIn("--locked", command)
                self.assertIn("--fail", command)
                self.assertIn("--offline", command)
                if failed and "crates/cli/Cargo.toml" in command:
                    raise subprocess.CalledProcessError(1, command)
                Path(command[command.index("-o") + 1]).write_text("MIT &quot;notice&quot;", encoding="utf-8")
                return subprocess.CompletedProcess(command, 0)

            with patch.object(develop, "TOOLS_LOCK", lock_path), \
                 patch.object(develop, "prepare_tool", return_value=root), \
                 patch.object(develop, "prepare_archive", return_value=archive_path), \
                 patch.object(develop, "checked_run", side_effect=run):
                digest = develop.generate_licenses(arguments, {})
                output = root / "assets/licenses.md"
                self.assertEqual(digest, develop.file_hash(output))
                content = output.read_text(encoding="utf-8")
                for text in ["Native dependency notices", "Editor Rust dependencies", "CLI Rust dependencies",
                             'MIT "notice"', "assets/fonts/lilex/OFL.txt", "assets/themes/LICENSES"]:
                    self.assertIn(text, content)
                arguments.features = ""
                with patch.object(develop, "prepare_archive") as download_native:
                    digest = develop.generate_licenses(arguments, {})
                    download_native.assert_not_called()
                    self.assertNotIn("Native dependency notices", output.read_text(encoding="utf-8"))
                failed = True
                with self.assertRaises(subprocess.CalledProcessError):
                    develop.generate_licenses(arguments, {})
                self.assertEqual(digest, develop.file_hash(output))
                self.assertEqual(list(output.parent.glob("licenses-*.tmp")), [])


if __name__ == "__main__":
    unittest.main()
