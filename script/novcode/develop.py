#!/usr/bin/env python3

import argparse
import hashlib
import html
import json
import os
from pathlib import Path, PurePosixPath
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import urllib.request
import zipfile


ROOT = Path(__file__).resolve().parents[2]
TOOLS_LOCK = Path(__file__).with_name("tools.lock.json")


def file_hash(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def checked_run(arguments, **options):
    print("+ " + subprocess.list2cmdline([str(value) for value in arguments]), flush=True)
    environment = options.get("env", os.environ)
    search_path = next((value for key, value in environment.items() if key.lower() == "path"), "")
    executable = shutil.which(str(arguments[0]), path=search_path)
    if executable:
        arguments = [executable, *arguments[1:]]
    return subprocess.run(arguments, check=True, **options)


def extract_archive(archive_path, destination):
    destination = destination.resolve()
    if tarfile.is_tarfile(archive_path):
        with tarfile.open(archive_path) as archive:
            for member in archive.getmembers():
                parts = PurePosixPath(member.name.replace("\\", "/"))
                if parts.is_absolute() or ".." in parts.parts or ":" in member.name:
                    raise ValueError(f"Unsafe archive member: {member.name}")
                if not member.isfile() and not member.isdir():
                    raise ValueError(f"Archive contains a link or special file: {member.name}")
                if not (destination / member.name).resolve().is_relative_to(destination):
                    raise ValueError(f"Archive member escapes destination: {member.name}")
            archive.extractall(destination, filter="data")
        return
    with zipfile.ZipFile(archive_path) as archive:
        for member in archive.infolist():
            name = member.filename.replace("\\", "/")
            parts = PurePosixPath(name)
            if parts.is_absolute() or ".." in parts.parts or ":" in name:
                raise ValueError(f"Unsafe archive member: {member.filename}")
            target = (destination / name).resolve()
            if not target.is_relative_to(destination):
                raise ValueError(f"Archive member escapes destination: {member.filename}")
            if (member.external_attr >> 16) & 0o170000 == 0o120000:
                raise ValueError(f"Archive contains a symbolic link: {member.filename}")
        extraction_path = str(destination)
        if sys.platform == "win32" and not extraction_path.startswith("\\\\?\\"):
            extraction_path = "\\\\?\\" + extraction_path
        archive.extractall(extraction_path)


def download_url(tool):
    if "url" in tool:
        return tool["url"]
    request = urllib.request.Request(tool["pypi"], headers={"User-Agent": "NovCode-build"})
    with urllib.request.urlopen(request, timeout=30) as response:
        metadata = json.load(response)
    for package in metadata["urls"]:
        if package["filename"] == tool["filename"] and package["digests"]["sha256"] == tool["sha256"]:
            return package["url"]
    raise RuntimeError(f"Pinned artifact is missing from registry: {tool['filename']}")


def prepare_archive(name, tool, cache, offline):
    downloads = cache / "downloads"
    downloads.mkdir(parents=True, exist_ok=True)
    archive = downloads / tool["filename"]
    legacy_archive = cache / tool["filename"]
    if not archive.exists() and legacy_archive.is_file():
        archive = legacy_archive
    if not archive.exists():
        if offline:
            raise RuntimeError(f"Offline cache miss: {archive}; run prepare once with network access")
        request = urllib.request.Request(
            download_url(tool),
            headers={"Accept": tool.get("accept", "application/octet-stream"), "User-Agent": "NovCode-build"},
        )
        descriptor, temporary_name = tempfile.mkstemp(prefix=name + "-", suffix=".part", dir=downloads)
        temporary_path = Path(temporary_name)
        try:
            with os.fdopen(descriptor, "wb") as output:
                with urllib.request.urlopen(request, timeout=60) as response:
                    shutil.copyfileobj(response, output)
            if file_hash(temporary_path) != tool["sha256"]:
                raise RuntimeError(f"Downloaded artifact failed SHA-256 verification: {name}")
            temporary_path.replace(archive)
        finally:
            temporary_path.unlink(missing_ok=True)
    if file_hash(archive) != tool["sha256"]:
        raise RuntimeError(f"Cached artifact failed SHA-256 verification: {archive}")
    return archive


def prepare_tool(name, tool, cache, offline):
    archive = prepare_archive(name, tool, cache, offline)

    # Compiler tools may still enforce MAX_PATH even when Python can extract longer paths.
    destination = cache / "installed" / (name + "-" + tool["sha256"][:12])
    stamp = destination / ".novcode-artifact.json"
    if stamp.is_file():
        installed = read_json(stamp)
        if installed.get("archive_sha256") != tool["sha256"]:
            raise RuntimeError(f"Installed artifact stamp does not match: {destination}")
        if set(installed.get("files", {})) != set(tool["required"]):
            raise RuntimeError(f"Installed artifact stamp has an invalid file list: {destination}")
        for relative, expected in installed["files"].items():
            file_path = destination / relative
            if not file_path.is_file() or file_hash(file_path) != expected:
                raise RuntimeError(f"Installed artifact has changed: {file_path}")
        return destination

    destination.parent.mkdir(parents=True, exist_ok=True)
    lock_path = destination.parent / ".prepare.lock"
    try:
        descriptor = os.open(lock_path, os.O_CREAT | os.O_EXCL | os.O_WRONLY)
    except FileExistsError as error:
        raise RuntimeError(f"Another preparation may be active; inspect {lock_path} before retrying") from error
    try:
        with os.fdopen(descriptor, "w", encoding="utf-8") as lock:
            json.dump({"pid": os.getpid(), "created": time.time()}, lock)
        if destination.exists():
            raise RuntimeError(f"Incomplete installation at {destination}; choose a fresh cache or inspect it")
        destination.mkdir()
        extract_archive(archive, destination)
        files = {}
        for relative in tool["required"]:
            file_path = destination / relative
            if not file_path.is_file():
                raise RuntimeError(f"Required artifact member missing: {relative}")
            files[relative] = file_hash(file_path)
        stamp.write_text(json.dumps({"archive_sha256": tool["sha256"], "files": files}, indent=2) + "\n", encoding="utf-8")
    finally:
        lock_path.unlink(missing_ok=True)
    return destination


def visual_studio_environment(environment, cache):
    locator = Path(environment.get("ProgramFiles(x86)", r"C:\Program Files (x86)")) / "Microsoft Visual Studio/Installer/vswhere.exe"
    if not locator.is_file():
        raise RuntimeError("vswhere.exe is missing. Install Visual Studio C++ build tools and the Windows SDK.")
    result = subprocess.run(
        [str(locator), "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
        check=True, capture_output=True, text=True, encoding="utf-8",
    )
    installation = result.stdout.strip()
    if not installation:
        raise RuntimeError("No Visual Studio installation provides the x64 C++ toolchain")
    initializer = Path(installation) / "Common7/Tools/VsDevCmd.bat"
    if not initializer.is_file() or any(character in str(initializer) for character in '\r\n"%'):
        raise RuntimeError(f"Unsupported Visual Studio initializer path: {initializer}")
    cache.mkdir(parents=True, exist_ok=True)
    descriptor, script_name = tempfile.mkstemp(prefix="vs-environment-", suffix=".cmd", dir=cache)
    try:
        environment["NOVCODE_VS_INITIALIZER"] = str(initializer)
        with os.fdopen(descriptor, "w", encoding="ascii") as script:
            script.write('@echo off\ncall "%NOVCODE_VS_INITIALIZER%" -no_logo -arch=x64 -host_arch=x64 >nul\nif errorlevel 1 exit /b 1\nset\n')
        result = subprocess.run(
            [environment.get("COMSPEC", "cmd.exe"), "/u", "/d", "/c", script_name],
            check=True, capture_output=True, env=environment,
        )
        for line in result.stdout.decode("utf-16-le", errors="strict").splitlines():
            key, separator, value = line.partition("=")
            if separator and key and not key.startswith("="):
                # Windows environment keys are case insensitive; avoid two PATH entries.
                for existing in tuple(environment):
                    if existing.lower() == key.lower():
                        del environment[existing]
                environment[key] = value
    finally:
        Path(script_name).unlink(missing_ok=True)
    return environment


def requested_features(features, command=()):
    values = [features]
    for index, argument in enumerate(command):
        if argument in ("--features", "-F") and index + 1 < len(command):
            values.append(command[index + 1])
        elif argument.startswith("--features="):
            values.append(argument.partition("=")[2])
        elif argument == "--all-features":
            values.append("full")
    return {feature.rsplit("/", 1)[-1] for value in values for feature in value.replace(",", " ").split()}


def build_environment(cache, offline, features=frozenset()):
    environment = dict(os.environ)
    for name, aliases in {
        "NOVCODE_COMMIT_SHA": ("ZED_COMMIT_SHA",),
        "NOVCODE_BUILD_ID": ("ZED_BUILD_ID", "GITHUB_RUN_NUMBER"),
        "NOVCODE_BUNDLE": ("ZED_BUNDLE",),
    }.items():
        for alias in aliases:
            if alias in environment:
                environment.setdefault(name, environment[alias])
                break
    if sys.platform != "win32":
        return environment
    if platform.machine().lower() not in ("amd64", "x86_64"):
        raise RuntimeError("The pinned Windows bootstrap currently supports x64 hosts")
    environment = visual_studio_environment(environment, cache)
    tools = read_json(TOOLS_LOCK)["windows_x64"]
    if not features.intersection({"collaboration", "full", "echo-cancellation"}):
        tools.pop("webrtc", None)
    installed = {name: prepare_tool(name, tool, cache, offline) for name, tool in tools.items()}
    path_key = next((key for key in environment if key.lower() == "path"), "PATH")
    environment[path_key] = str(installed["cmake"] / "cmake/data/bin") + os.pathsep + environment.get(path_key, "")
    if "webrtc" in installed:
        environment["LK_CUSTOM_WEBRTC"] = str(installed["webrtc"] / "win-x64-release")
    environment["NOVCODE_CONPTY_DIR"] = str(installed["conpty"])
    return environment


def binary_name(root):
    with (root / "crates/zed/Cargo.toml").open("rb") as source:
        return tomllib.load(source)["package"]["default-run"]


def output_directory(root, profile, environment):
    target = Path(environment.get("CARGO_TARGET_DIR", str(root / "target")))
    if not target.is_absolute():
        target = root / target
    return target / ("debug" if profile == "dev" else profile)


def generate_licenses(arguments, environment):
    root = arguments.source
    rustc = checked_run(["rustc", "-vV"], cwd=root, env=environment, capture_output=True, text=True)
    host = next(line.removeprefix("host: ") for line in rustc.stdout.splitlines() if line.startswith("host: "))
    tool_target = host.replace("-unknown-linux-gnu", "-unknown-linux-musl")
    lock = read_json(TOOLS_LOCK)
    if tool_target not in lock["cargo_about"]:
        raise RuntimeError(f"No pinned license generator for {host}")
    tool = lock["cargo_about"][tool_target]
    installed = prepare_tool("cargo-about-" + tool_target, tool, arguments.cache, arguments.offline)
    executable = installed / tool["required"][0]
    sections = ["# NovCode third-party notices\n", f"Build target: {host}\n"]
    for title, relative in [
        ("Themes", "assets/themes/LICENSES"), ("Icons", "assets/icons/LICENSES"),
        ("IBM Plex Sans", "assets/fonts/ibm-plex-sans/license.txt"),
        ("Lilex", "assets/fonts/lilex/OFL.txt"),
        ("JetBrains Mono", "assets/fonts/jetbrains-mono/OFL.txt"),
        ("Inter", "assets/fonts/inter/OFL.txt"),
    ]:
        sections.extend([f"## {title}\n", (root / relative).read_text(encoding="utf-8")])
    features = getattr(arguments, "features", "")
    if requested_features(features).intersection({"collaboration", "full"}):
        native = lock["native_licenses"][host]
        archive_tool = lock["windows_x64"]["webrtc"] if native.get("windows_webrtc") else native
        archive_path = prepare_archive("webrtc-licenses", archive_tool, arguments.cache, arguments.offline)
        with zipfile.ZipFile(archive_path) as archive:
            native_text = archive.read(native["license_member"]).decode("utf-8")
        sections.extend(["## Native WebRTC and bundled dependencies\n", native_text])
    lock_hash = file_hash(root / "Cargo.lock")
    with tempfile.TemporaryDirectory(prefix="novcode-licenses-", dir=arguments.cache) as temporary:
        for name in ["zed", "cli"]:
            report = Path(temporary) / (name + ".md")
            command = [str(executable), "generate", "--locked", "--fail", "--target", host,
                       "--manifest-path", f"crates/{name}/Cargo.toml", "-c", "script/licenses/zed-licenses.toml",
                       "script/licenses/template.md.hbs", "-o", str(report)]
            if arguments.offline:
                command.append("--offline")
            if name == "zed" and features:
                command.extend(["--features", features.replace(",", " ")])
            checked_run(command, cwd=root, env=environment)
            content = report.read_text(encoding="utf-8")
            if not content.strip():
                raise RuntimeError(f"Empty license report for {name}")
            sections.extend([f"## {'Editor' if name == 'zed' else 'CLI'} Rust dependencies\n", html.unescape(content)])
    if file_hash(root / "Cargo.lock") != lock_hash:
        raise RuntimeError("Cargo.lock changed while generating licenses; refusing to publish the report")
    output = root / "assets/licenses.md"
    content = "\n\n".join(sections).rstrip() + "\n"
    if not output.is_file() or output.read_text(encoding="utf-8") != content:
        descriptor, temporary_name = tempfile.mkstemp(prefix="licenses-", suffix=".tmp", dir=output.parent)
        temporary_path = Path(temporary_name)
        try:
            with os.fdopen(descriptor, "w", encoding="utf-8", newline="\n") as report:
                report.write(content)
            temporary_path.replace(output)
        finally:
            temporary_path.unlink(missing_ok=True)
        # Existing release caches may predate this generated asset entirely.
        os.utime(root / "crates/assets/src/assets.rs", None)
    print(f"Third-party notices ready: {output}")
    return file_hash(output)


def source_revision(root):
    revision = subprocess.run(["git", "rev-parse", "HEAD"], cwd=root, capture_output=True, text=True)
    if revision.returncode != 0:
        print("Source has no Git revision; this build cannot be used with --require-clean.")
        return {"source_commit": None, "source_dirty": True}
    changes = subprocess.run(["git", "status", "--porcelain", "--untracked-files=normal"],
                             cwd=root, capture_output=True, text=True, check=True)
    return {"source_commit": revision.stdout.strip(), "source_dirty": bool(changes.stdout.strip())}


def build(arguments, environment):
    starting_revision = source_revision(arguments.source)
    if starting_revision["source_commit"]:
        environment["NOVCODE_COMMIT_SHA"] = starting_revision["source_commit"]
    channel = (arguments.source / "crates/zed/RELEASE_CHANNEL").read_text(encoding="utf-8").strip()
    environment["RELEASE_CHANNEL"] = channel
    environment["ZED_RELEASE_CHANNEL"] = channel
    manifest = arguments.source / "crates/product_config/product.json"
    license_hash = None
    if manifest.is_file() and arguments.profile != "dev":
        license_hash = generate_licenses(arguments, environment)
    command = ["cargo", "build", "--locked", "--profile", arguments.profile, "--jobs", str(arguments.jobs)]
    if arguments.offline:
        command.append("--offline")
    desktop_command = command + ["-p", "zed", "--bin", binary_name(arguments.source)]
    if arguments.features:
        desktop_command.extend(["--features", arguments.features])
    checked_run(desktop_command, cwd=arguments.source, env=environment)
    checked_run(command + ["-p", "cli", "--bin", "cli"], cwd=arguments.source, env=environment)
    output = output_directory(arguments.source, arguments.profile, environment)
    capability_report = output / "novcode-capabilities.json"
    checked_run([
        sys.executable, str(arguments.source / "script/novcode/audit_capabilities.py"),
        "--features", arguments.features, "--output", str(capability_report),
    ], cwd=arguments.source, env=environment)
    if sys.platform == "win32":
        conpty = Path(environment["NOVCODE_CONPTY_DIR"])
        for source, name in [("runtimes/win-x64/native/conpty.dll", "conpty.dll"), ("build/native/runtimes/x64/OpenConsole.exe", "OpenConsole.exe")]:
            source_path = conpty / source
            destination = output / name
            # A running terminal can lock these files even when the runtime has not changed.
            if destination.is_file() and file_hash(source_path) == file_hash(destination):
                continue
            shutil.copy2(source_path, destination)
    if manifest.is_file():
        suffix = ".exe" if sys.platform == "win32" else ""
        artifacts = [name + suffix for name in [binary_name(arguments.source), "cli"]]
        if sys.platform == "win32":
            artifacts.extend(["conpty.dll", "OpenConsole.exe"])
        record = {
            "schema_version": 2, "profile": arguments.profile, "channel": channel,
            "features": read_json(capability_report)["requested_features"],
            "capabilities_sha256": file_hash(capability_report),
            "platform": sys.platform, "architecture": platform.machine(),
            "product_sha256": file_hash(manifest),
            "cargo_lock_sha256": file_hash(arguments.source / "Cargo.lock"),
            "tools_lock_sha256": file_hash(TOOLS_LOCK),
            "licenses_sha256": license_hash,
            "binaries": {name: file_hash(output / name) for name in artifacts},
        }
        ending_revision = source_revision(arguments.source)
        record.update(starting_revision)
        record["source_dirty"] |= ending_revision != starting_revision
        (output / "novcode-build.json").write_text(json.dumps(record, indent=2) + "\n", encoding="utf-8")
    print(f"Build ready: {output}")


def doctor(arguments, environment):
    record = {
        "schema_version": 1,
        "captured_at_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "platform": platform.platform(),
        "architecture": platform.machine(),
        "python": platform.python_version(),
        "logical_cpus": os.cpu_count(),
        "source": str(arguments.source),
        "cargo_lock_sha256": file_hash(arguments.source / "Cargo.lock"),
        "tools_lock_sha256": file_hash(TOOLS_LOCK),
        "tools": {},
    }
    for name, command in [("git_commit", ["git", "rev-parse", "HEAD"]), ("rustc", ["rustc", "--version"]), ("cargo", ["cargo", "--version"]), ("cmake", ["cmake", "--version"]), ("targets", ["rustup", "target", "list", "--installed"])]:
        try:
            search_path = next((value for key, value in environment.items() if key.lower() == "path"), "")
            executable = shutil.which(command[0], path=search_path)
            if executable:
                command = [executable, *command[1:]]
            result = subprocess.run(command, cwd=arguments.source, env=environment, capture_output=True, text=True, encoding="utf-8", errors="replace", check=True)
            record["tools"][name] = result.stdout.strip()
        except (OSError, subprocess.CalledProcessError) as error:
            record["tools"][name] = {"error": str(error)}
    for name in ("VCToolsInstallDir", "WindowsSdkDir", "WindowsSDKVersion", "LK_CUSTOM_WEBRTC", "NOVCODE_CONPTY_DIR"):
        if name in environment:
            record["tools"][name] = environment[name]
    output = json.dumps(record, indent=2, ensure_ascii=False) + "\n"
    if arguments.output:
        arguments.output.parent.mkdir(parents=True, exist_ok=True)
        arguments.output.write_text(output, encoding="utf-8")
    print(output)


def main():
    parser = argparse.ArgumentParser(description="Prepare, build and run the local NovCode checkout (Python 3.12+).")
    parser.add_argument("command", choices=["prepare", "build", "run", "doctor", "licenses", "exec"])
    parser.add_argument("--source", type=Path, default=ROOT)
    parser.add_argument("--cache", type=Path, default=Path(os.environ.get("NOVCODE_CACHE_DIR", ROOT / ".cache/novcode")))
    parser.add_argument("--profile", choices=["dev", "release", "release-fast"], default="dev")
    parser.add_argument("--jobs", type=int, default=2)
    parser.add_argument("--features", default="", help="Desktop capabilities: ai,mcp,collaboration,notebooks,dev-containers, or full")
    parser.add_argument("--offline", action="store_true")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--user-data-dir", type=Path)
    raw_arguments = sys.argv[1:]
    separator = raw_arguments.index("--") if "--" in raw_arguments else len(raw_arguments)
    arguments = parser.parse_args(raw_arguments[:separator])
    arguments.source = arguments.source.resolve()
    arguments.cache = arguments.cache.resolve()
    if arguments.jobs < 1:
        parser.error("--jobs must be positive")
    remainder = raw_arguments[separator + 1:]
    if arguments.command == "run":
        environment = dict(os.environ)
        executable = output_directory(arguments.source, arguments.profile, environment) / (binary_name(arguments.source) + (".exe" if sys.platform == "win32" else ""))
        if not executable.is_file():
            raise RuntimeError(f"Build the selected profile first: {executable}")
        user_data = (arguments.user_data_dir or arguments.source / ".dev-data" / arguments.profile).resolve()
        command = [str(executable), "--user-data-dir", str(user_data), *remainder]
        if not remainder:
            command.append(str(arguments.source))
        subprocess.Popen(command, cwd=arguments.source, creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0))
        print(f"Started {executable}; development data: {user_data}")
        return
    environment = build_environment(arguments.cache, arguments.offline, requested_features(arguments.features, remainder))
    channel = (arguments.source / "crates/zed/RELEASE_CHANNEL").read_text(encoding="utf-8").strip()
    environment["RELEASE_CHANNEL"] = channel
    environment["ZED_RELEASE_CHANNEL"] = channel
    with (arguments.source / "crates/zed/Cargo.toml").open("rb") as manifest:
        environment["RELEASE_VERSION"] = tomllib.load(manifest)["package"]["version"]
    if arguments.command == "build":
        build(arguments, environment)
    elif arguments.command == "doctor":
        doctor(arguments, environment)
    elif arguments.command == "licenses":
        generate_licenses(arguments, environment)
    elif arguments.command == "exec":
        if not remainder:
            parser.error("exec requires a command after --")
        checked_run(remainder, cwd=arguments.source, env=environment)
    else:
        print("Pinned build tools are ready.")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    sys.stderr.reconfigure(encoding="utf-8")
    try:
        main()
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"NovCode: {error}", file=sys.stderr)
        sys.exit(1)
