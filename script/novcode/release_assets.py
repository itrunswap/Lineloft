"""Verify distributable checksums and publish a complete native release."""

import argparse
import fnmatch
import hashlib
import json
from pathlib import Path
import subprocess


def verify(directory):
    artifacts = [path for path in directory.iterdir() if path.is_file() and
                 (path.suffix in {".exe", ".zip", ".dmg"} or path.name.endswith(".tar.gz"))]
    if not artifacts:
        raise ValueError("No release artifacts found")
    for artifact in artifacts:
        expected, name = artifact.with_name(artifact.name + ".sha256").read_text(encoding="ascii").strip().split("  ", 1)
        with artifact.open("rb") as source:
            actual = hashlib.file_digest(source, "sha256").hexdigest()
        if name != artifact.name or actual != expected:
            raise ValueError(f"Checksum mismatch: {artifact.name}")
        print(f"Verified {artifact.name}")


def publish(tag):
    response = subprocess.run(["gh", "release", "view", tag, "--json", "assets,isDraft"],
                              check=True, capture_output=True, text=True)
    release = json.loads(response.stdout)
    names = {asset["name"] for asset in release["assets"] if asset["size"] > 0}
    required = ["*-windows-x64-setup.exe", "*-win32-amd64.zip", "*-macos-arm64.dmg", "*-macos-x64.dmg"]
    missing = [pattern for pattern in required if not any(fnmatch.fnmatch(name, pattern) and name + ".sha256" in names for name in names)]
    if missing:
        print("Draft retained; waiting for: " + ", ".join(missing))
        return
    if release["isDraft"]:
        subprocess.run(["gh", "release", "edit", tag, "--draft=false"], check=True)
    print(f"Release ready: {tag}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["verify", "publish"])
    parser.add_argument("value")
    args = parser.parse_args()
    if args.command == "verify":
        verify(Path(args.value))
    else:
        publish(args.value)
