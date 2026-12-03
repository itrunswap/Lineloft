import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import import_config


class ImportTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        root = Path(self.temporary.name)
        self.source, self.destination = root / "existing-settings", root / ".lineloft"
        self.source.mkdir()
        self.contents = b'{// comment\n"url":"https://example.com/a,}","value":[1,2,],}'
        (self.source / "settings.json").write_bytes(self.contents)
        (self.source / "credentials.json").write_text('{"token":"fixture-only"}', encoding="utf-8")

    def test_preview_does_not_write(self):
        receipt = import_config.import_config(self.source, self.destination)
        self.assertFalse(receipt["applied"])
        self.assertFalse(self.destination.exists())
        self.assertEqual([file["path"] for file in receipt["files"]], ["settings.json"])

    def test_import_is_lossless_and_excludes_credentials(self):
        receipt = import_config.import_config(self.source, self.destination, True)
        self.assertTrue(receipt["applied"])
        self.assertEqual((self.source / "settings.json").read_bytes(), self.contents)
        self.assertEqual((self.destination / "settings.json").read_bytes(), self.contents)
        self.assertFalse((self.destination / "credentials.json").exists())
        self.assertEqual(len(list(self.destination.glob("lineloft-import-*.json"))), 1)

    def test_existing_configuration_preserved(self):
        self.destination.mkdir()
        target = self.destination / "settings.json"
        target.write_text("existing", encoding="utf-8")
        with self.assertRaises(FileExistsError):
            import_config.import_config(self.source, self.destination, True)
        self.assertEqual(target.read_text(encoding="utf-8"), "existing")

    def test_corrupt_file_rejected_before_any_write(self):
        (self.source / "tasks.json").write_text("[broken", encoding="utf-8")
        with self.assertRaises(json.JSONDecodeError):
            import_config.import_config(self.source, self.destination, True)
        self.assertFalse(self.destination.exists())

    def test_same_or_nested_root_rejected(self):
        for destination in [self.source, self.source / "nested", self.source.parent]:
            with self.assertRaisesRegex(ValueError, "separate"):
                import_config.import_config(self.source, destination, True)

    def test_write_failure_rolls_back_only_imported_files(self):
        (self.source / "tasks.json").write_text("[]", encoding="utf-8")
        original = Path.open
        def fail_tasks(path, mode="r", *args, **kwargs):
            if path == self.destination.resolve() / "tasks.json" and mode == "xb":
                raise OSError("simulated disk failure")
            return original(path, mode, *args, **kwargs)
        with patch.object(Path, "open", fail_tasks):
            with self.assertRaisesRegex(OSError, "simulated"):
                import_config.import_config(self.source, self.destination, True)
        self.assertEqual(list(self.destination.iterdir()), [])
        self.assertEqual((self.source / "settings.json").read_bytes(), self.contents)


if __name__ == "__main__":
    unittest.main()
