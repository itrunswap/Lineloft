#!/usr/bin/env python3
"""Audit the desktop's resolved normal/build dependency graph for a capability profile."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[2]
OPTIONAL_PACKAGES = {
    "collaboration": {"call", "channel", "collab_ui", "livekit_client", "libwebrtc", "webrtc-sys"},
    "ai": {
        "acp_thread", "acp_tools", "agent", "agent-client-protocol", "agent_servers", "agent_skills",
        "agent_ui", "ai_onboarding", "codestral", "copilot", "copilot_chat", "copilot_ui",
        "edit_prediction", "edit_prediction_context", "edit_prediction_metrics",
        "edit_prediction_ui", "language_models", "prompt_store", "sidebar", "web_search",
        "web_search_providers",
    },
    "notebooks": {"repl", "zeromq"},
    "dev-containers": {"dev_container"},
    "auto-update": {"auto_update_ui"},
    "cloud-feedback": {"feedback"},
    "hang-telemetry": {"hang_telemetry"},
}
PRODUCT_FEATURES = {"collaboration", "ai", "mcp", "notebooks", "dev-containers"}


def capabilities(features):
    enabled = set(features)
    if "full" in enabled:
        enabled.update(PRODUCT_FEATURES | OPTIONAL_PACKAGES.keys())
    if enabled.intersection({"mcp", "visual-tests"}):
        enabled.add("ai")
    return enabled


def parse_tree(output):
    packages = set()
    product_features = set()
    for line in output.splitlines():
        package, separator, feature_text = line.partition("|")
        if not separator:
            continue
        name = package.partition(" v")[0].strip()
        packages.add(name)
        if name == "product_config":
            product_features.update(feature_text.replace("(*)", "").strip().split(","))
    product_features.discard("")
    return packages, product_features


def violations(packages, product_features, enabled):
    errors = []
    for capability, forbidden in OPTIONAL_PACKAGES.items():
        if capability not in enabled:
            errors.extend(f"{package} is present without {capability}" for package in sorted(packages & forbidden))
    if "audio" in packages and not enabled.intersection({"ai", "collaboration"}):
        errors.append("audio is present without ai or collaboration")
    for capability in sorted(PRODUCT_FEATURES):
        if (capability in enabled) != (capability in product_features):
            errors.append(f"product_config/{capability} does not match the requested profile")
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--features", default="", help="Comma-separated desktop capabilities; empty means the default product")
    parser.add_argument("--target", help="Rust target triple; defaults to the host")
    parser.add_argument("--output", type=Path, help="Write a JSON report, including the package list")
    args = parser.parse_args()
    cargo = shutil.which("cargo")
    if cargo is None:
        parser.error("cargo is not on PATH; run through script/lineloft/develop.py exec")
    requested = [feature for feature in args.features.split(",") if feature]
    command = [cargo, "tree", "--locked", "--offline", "-p", "lineloft", "--no-default-features", "--edges", "normal,build", "--prefix", "none", "--format", "{p}|{f}"]
    if requested:
        command += ["--features", ",".join(requested)]
    if args.target:
        command += ["--target", args.target]
    result = subprocess.run(command, cwd=ROOT, text=True, encoding="utf-8", capture_output=True, check=True)
    packages, product_features = parse_tree(result.stdout)
    errors = violations(packages, product_features, capabilities(requested))
    report = {
        "target": args.target or "host",
        "requested_features": requested,
        "product_features": sorted(product_features),
        "package_count": len(packages),
        "packages": sorted(packages),
        "errors": errors,
        "scope": "Resolved normal/build graph only; this is not a runtime memory or behavior test",
    }
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps({key: value for key, value in report.items() if key != "packages"}, indent=2))
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
