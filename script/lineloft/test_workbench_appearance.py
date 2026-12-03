"""Readability of the bundled syntax palettes on actual editor backgrounds."""
import json
import unittest
from pathlib import Path


THEME_FILE = Path(__file__).resolve().parents[2] / "assets/themes/lineloft/lineloft.json"
LANGUAGE_CAPTURES = {
    "Java": ("type", "constructor", "function.method", "annotation", "field", "namespace"),
    "Go": ("type", "function", "function.method", "variable.parameter", "constant.builtin"),
    "Python": ("keyword", "function.decorator", "string", "number", "parameter", "comment"),
    "TypeScript": ("type.interface", "function", "enum.member", "property", "variable"),
    "Vue": ("tag", "attribute", "attribute.html", "embedded", "selector", "string"),
}


def rgb(color):
    return tuple(int(color[index:index + 2], 16) / 255 for index in (1, 3, 5))


def composite(color, background):
    alpha = int(color[7:9], 16) / 255 if len(color) == 9 else 1
    return tuple(a * alpha + b * (1 - alpha) for a, b in zip(rgb(color), background))


def contrast(first, second):
    def luminance(color):
        linear = [v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4 for v in color]
        return sum(v * weight for v, weight in zip(linear, (0.2126, 0.7152, 0.0722)))

    low, high = sorted((luminance(first), luminance(second)))
    return (high + 0.05) / (low + 0.05)


class WorkbenchAppearanceTests(unittest.TestCase):
    def test_bundled_semantic_and_syntax_foregrounds_remain_legible(self):
        themes = json.loads(THEME_FILE.read_text(encoding="utf-8"))["themes"]
        self.assertEqual(len(themes), 5)
        for theme in themes:
            style = theme["style"]
            base = rgb(style["editor.background"])
            for language, captures in LANGUAGE_CAPTURES.items():
                for capture in captures:
                    foreground = rgb(style["syntax"][capture]["color"])
                    for state in ("editor.background", "editor.active_line.background", "editor.focused_line.background",
                                  "editor.inactive_selection.background", "editor.debugger_active_line.background",
                                  "search.match_background", "search.active_match_background", "selection"):
                        color = style["players"][0]["selection"] if state == "selection" else style[state]
                        target = 4.5 if state in ("editor.background", "editor.active_line.background",
                                                  "editor.focused_line.background") else 3
                        with self.subTest(theme=theme["name"], language=language, capture=capture, state=state):
                            self.assertGreaterEqual(contrast(foreground, composite(color, base)), target)
            for first, second in (("tab.active_background", "tab.focused_background"),
                                  ("editor.active_line.background", "editor.focused_line.background"),
                                  ("search.match_background", "search.active_match_background")):
                with self.subTest(theme=theme["name"], states=(first, second)):
                    self.assertNotEqual(composite(style[first], base), composite(style[second], base))


if __name__ == "__main__":
    unittest.main()
