"""Run the targeted Rust checks used by Source checks, from the repository root."""
import argparse
import re
import subprocess
import sys


def test(crate, filters=(), integration=False):
    target = ["--features", "test-support", "--test", "integration"] if integration else ["--lib"]
    command = ["cargo", "test", "--locked", "-p", crate, *target, "--", "--test-threads=1", *filters]
    print(" ".join(command), flush=True)
    # Keep compiler diagnostics live; require a nonempty test run even after a test is renamed.
    found = 0
    with subprocess.Popen(command, stdout=subprocess.PIPE, text=True, encoding="utf-8",
                          errors="replace") as process:
        for line in process.stdout:
            sys.stdout.write(line)
            match = re.match(r"test result: ok\. (\d+) passed", line)
            if match:
                found += int(match[1])
        if process.wait() or found == 0:
            raise SystemExit(f"Rust regression suite failed or matched no tests: {crate} {filters}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=("workbench", "services"))
    if parser.parse_args().suite == "workbench":
        subprocess.run(["cargo", "check", "--locked", "-p", "zed"], check=True)
        test("theme_settings")
        test("settings", ["workbench_ui::tests", "interface_language_follows_user_settings_only"])
        test("settings_ui", ["workbench_font_picker_navigation_and_scaled_rows",
                             "display_language_is_global_and_searchable_in_both_languages",
                             "language_changes_refresh_open_settings_without_clearing_search"])
        test("editor", ["test_ime_composition"])
        test("debugger_ui", ["test_active_debug_line_setting", "unified_console_layout_preserves",
                             "test_fleet_debug_tools_share_session_but_not_views",
                             "run_menu_mouse_and_keyboard_preserve_user_label_after_language_change"])
    else:
        test("project", ["service_resources::tests", "task_discovery::tests"])
        test("project", ["test_service_lifecycle_"], integration=True)
        test("task", ["test_report::tests"])
        test("terminal", ["test_fleet_task_output", "test_kill_active_task"])
