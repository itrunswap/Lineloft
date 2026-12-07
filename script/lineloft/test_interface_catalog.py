"""Keep fixed interface lookups covered by the bundled Chinese catalog."""

import json
import re
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
QUOTED = r'"(?:[^"\\]|\\.)*"'
AUDITED_SURFACES = (
    "lineloft/src/lineloft/quick_action_bar.rs",
    "picker/src/footer.rs",
    "command_palette/src/command_palette.rs",
    "git_ui/src/git_picker.rs",
    "extensions_ui/src/extensions_ui.rs",
)
SOURCE_TOKEN = re.compile(
    r"(?:\btranslate\s*\(\s*(?:&\*|&)?cx\s*,\s*"
    r"|\blocalize\s*\(\s*"
    r"|Tooltip::localized\s*\(\s*"
    r"|\b(?:locale|interface_locale)\.text\s*\(\s*)"
    rf"(?P<key>{QUOTED})"
    rf"|(?:\bButton::new\s*\(\s*{QUOTED}\s*,"
    r"|\b(?:Headline|ToggleButtonSimple|ContextMenuEntry|Label)::new\s*\("
    r"|\bTooltip::(?:text|for_action(?:_title)?(?:_in)?)\s*\("
    r"|\.(?:action|entry|toggleable_entry|set_placeholder_text)\s*\()\s*"
    rf"(?P<untranslated>{QUOTED})"
    r'|r(?P<raw_prefix>#{0,32})".*?"(?P=raw_prefix)'
    rf"|{QUOTED}|//[^\n]*|/\*.*?\*/",
    re.DOTALL,
)


class InterfaceCatalogTests(unittest.TestCase):
    def test_fixed_interface_lookups_have_chinese_translations(self):
        catalog = {}
        for path in (ROOT / "crates/gpui/resources/i18n").glob("*.zh-CN.json"):
            catalog.update(json.loads(path.read_text(encoding="utf-8")))
        self.assertTrue(catalog)
        missing = []
        checked = 0
        for path in (ROOT / "crates").glob("*/src/**/*.rs"):
            if "tests" in path.parts or path.stem in {"test", "tests"} or path.stem.endswith("_tests"):
                continue
            source = path.read_text(encoding="utf-8")
            for token in SOURCE_TOKEN.finditer(source):
                literal = token["key"]
                if literal is None:
                    continue
                try:
                    key = json.loads(re.sub(r"\\\r?\n[ \t]*", "", literal), strict=False)
                except json.JSONDecodeError:
                    continue
                checked += 1
                if key not in catalog:
                    line = source.count("\n", 0, token.start("key")) + 1
                    missing.append(f"{path.relative_to(ROOT)}:{line} {key!r}")
        self.assertGreater(checked, 0)
        self.assertEqual(missing, [], "Missing translations:\n" + "\n".join(missing))

    def test_audited_controls_pass_fixed_text_through_localization(self):
        untranslated = []
        for relative in AUDITED_SURFACES:
            source = (ROOT / "crates" / relative).read_text(encoding="utf-8")
            for token in SOURCE_TOKEN.finditer(source):
                literal = token["untranslated"]
                if literal is None or not re.search(r"[A-Za-z]", literal):
                    continue
                line = source.count("\n", 0, token.start("untranslated")) + 1
                untranslated.append(f"{relative}:{line} {literal}")
        self.assertEqual(untranslated, [], "Controls skip localization:\n" + "\n".join(untranslated))
