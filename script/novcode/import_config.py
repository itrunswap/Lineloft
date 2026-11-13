#!/usr/bin/env python3

import argparse
import hashlib
import json
from pathlib import Path
import sys
import time
import uuid


FILES = {"settings.json": dict, "keymap.json": list, "tasks.json": list, "debug.json": list}


def parse_jsonc(contents):
    text = contents.decode("utf-8-sig")
    stripped = []
    index = 0
    in_string = False
    while index < len(text):
        character = text[index]
        if in_string:
            stripped.append(character)
            if character == "\\" and index + 1 < len(text):
                index += 1
                stripped.append(text[index])
            elif character == '"':
                in_string = False
        elif character == '"':
            in_string = True
            stripped.append(character)
        elif text.startswith("//", index):
            end = text.find("\n", index)
            index = len(text) if end < 0 else end
            stripped.append("\n")
            continue
        elif text.startswith("/*", index):
            end = text.find("*/", index + 2)
            if end < 0:
                raise ValueError("Unterminated JSON comment")
            stripped.append(" ")
            index = end + 2
            continue
        else:
            stripped.append(character)
        index += 1
    text = "".join(stripped)
    stripped = []
    index = 0
    in_string = False
    while index < len(text):
        character = text[index]
        if in_string:
            stripped.append(character)
            if character == "\\" and index + 1 < len(text):
                index += 1
                stripped.append(text[index])
            elif character == '"':
                in_string = False
        elif character == '"':
            in_string = True
            stripped.append(character)
        elif character == ",":
            following = index + 1
            while following < len(text) and text[following].isspace():
                following += 1
            if following >= len(text) or text[following] not in "]}":
                stripped.append(character)
        else:
            stripped.append(character)
        index += 1
    return json.loads("".join(stripped))


def plan_import(source, destination):
    if source.is_symlink() or destination.is_symlink():
        raise ValueError("Configuration roots must not be symbolic links")
    source, destination = source.resolve(), destination.resolve()
    if not source.is_dir():
        raise ValueError(f"Source directory does not exist: {source}")
    if source.is_relative_to(destination) or destination.is_relative_to(source):
        raise ValueError("Source and destination must be separate directories")
    candidates = [(source / name, kind) for name, kind in FILES.items()]
    snippets = source / "snippets"
    if snippets.is_symlink():
        raise ValueError("Snippets directory must not be a symbolic link")
    if snippets.is_dir():
        candidates.extend((path, dict) for path in sorted(snippets.glob("*.json")))
    plan = []
    for path, expected_type in candidates:
        if path.is_symlink():
            raise ValueError(f"Configuration must not be a symbolic link: {path}")
        if not path.exists():
            continue
        if not path.is_file() or path.stat().st_size > 16 * 1024 * 1024:
            raise ValueError(f"Not a supported configuration file: {path}")
        relative = path.relative_to(source)
        target = destination / relative
        if target.exists() or target.is_symlink():
            raise FileExistsError(f"Refusing to overwrite existing configuration: {target}")
        if not target.resolve().is_relative_to(destination):
            raise ValueError(f"Destination contains a link outside its root: {target}")
        contents = path.read_bytes()
        if not isinstance(parse_jsonc(contents), expected_type):
            raise ValueError(f"Unexpected configuration structure: {path}")
        plan.append((relative, contents))
    return source, destination, plan


def import_config(source, destination, apply=False):
    source, destination, plan = plan_import(source, destination)
    receipt = {
        "schema_version": 1,
        "source": str(source), "destination": str(destination), "applied": False,
        "files": [{"path": path.as_posix(), "sha256": hashlib.sha256(data).hexdigest()}
                  for path, data in plan],
        "excluded": ["credential_stores", "databases", "sessions", "extensions", "workspace_trust_database"],
        "settings_policy": "Settings are copied verbatim, including any inline secrets and security preferences; no field-level filtering is performed.",
    }
    if not apply or not plan:
        return receipt
    destination.mkdir(parents=True, exist_ok=True)
    created = []
    lock_path = destination / ".novcode-import.lock"
    with lock_path.open("x", encoding="utf-8") as lock:
        lock.write(str(time.time()))
    try:
        for relative, contents in plan:
            if (source / relative).read_bytes() != contents:
                raise RuntimeError(f"Source changed during import: {relative}")
            target = destination / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            if not target.resolve().is_relative_to(destination):
                raise ValueError(f"Destination moved outside its root: {target}")
            with target.open("xb") as output:
                created.append((target, contents))
                output.write(contents)
        receipt["applied"] = True
        receipt_name = f"novcode-import-{uuid.uuid4().hex}.json"
        with (destination / receipt_name).open("x", encoding="utf-8") as output:
            json.dump(receipt, output, indent=2, ensure_ascii=False)
            output.write("\n")
    except Exception:
        for path, expected in reversed(created):
            actual = path.read_bytes()
            if actual == expected or expected.startswith(actual):
                path.unlink()
            else:
                print(f"Preserved a concurrently modified file: {path}", file=sys.stderr)
        raise
    finally:
        lock_path.unlink()
    return receipt


def main():
    parser = argparse.ArgumentParser(description="Preview or explicitly import Zed JSONC configuration; never overwrite files.")
    parser.add_argument("--source", required=True, type=Path, help="Zed config directory, or a project's .zed directory")
    parser.add_argument("--destination", required=True, type=Path, help="NovCode config directory, or the project's .novcode directory")
    parser.add_argument("--apply", action="store_true")
    arguments = parser.parse_args()
    print(json.dumps(import_config(arguments.source, arguments.destination, arguments.apply), indent=2, ensure_ascii=False))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        main()
    except (OSError, ValueError, RuntimeError) as error:
        print(f"NovCode import: {error}", file=sys.stderr)
        sys.exit(1)
