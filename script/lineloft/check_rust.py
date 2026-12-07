"""Run the targeted Rust checks used by Source checks, from the repository root."""
import argparse
import re
import subprocess
import sys


def test(crate, filters=(), target=None, features=None):
    target_args = ["--test", target] if target else ["--lib"]
    if features:
        target_args += ["--features", features]
    command = ["cargo", "test", "--locked", "-p", crate, *target_args, "--", "--test-threads=1", *filters]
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


def check_desktop():
    subprocess.run(["cargo", "check", "--locked", "-p", "lineloft", "-p", "cli"], check=True)
    subprocess.run([sys.executable, "script/lineloft/audit_capabilities.py"], check=True)
    test("product_config")
    test("paths", target="product_paths")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("suite", choices=("workbench", "services", "platform"))
    suite = parser.parse_args().suite
    if suite == "platform":
        check_desktop()
        test("web_preview")
    elif suite == "workbench":
        check_desktop()
        test("theme_settings")
        test("settings", ["workbench_ui::tests", "interface_language_follows_user_settings_only"])
        test("settings_ui", ["workbench_font_picker_navigation_and_scaled_rows",
                             "display_language_is_global_and_searchable_in_both_languages",
                             "display_language_picker_commits_only_on_confirmation",
                             "language_changes_refresh_open_settings_without_clearing_search",
                             "toolchain_error_tracks_the_interface_language",
                             "test_fleet_settings_open_in_workspace_and_reuse_tab",
                             "test_skill_creator_actions_follow_product_capability"])
        test("command_palette", ["bilingual_search_preserves_action_and_command_history",
                                 "core_actions_have_chinese_search_terms_without_menu_entries"])
        test("time_format")
        test("editor", ["test_ime_composition", "diff_tool::tests"])
        test("workspace", ["workbench_layout::tests", "test_fleet_session_titles_only_qualify_conflicting_modules"])
        test("web_preview")
        test("debugger_ui", ["test_active_debug_line_setting", "unified_console_layout_preserves",
                             "test_fleet_debug_tools_share_session_but_not_views",
                             "run_menu::tests", "run_configuration::tests"])
    else:
        test("project", ["service_resources::tests", "task_discovery::tests", "java_launch::tests",
                         "development_toolchains::tests",
                         "maven_sync::tests", "project_services::tests", "launch_preparation::tests"])
        test("project", ["test_service_lifecycle_"], target="integration", features="test-support")
        test("extension_host", ["managed_lsp::tests"])
        test("task", ["test_report::tests"])
        test("terminal", ["test_fleet_task_output", "test_kill_active_task"])
