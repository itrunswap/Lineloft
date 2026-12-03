#!/usr/bin/env python3

import argparse
import json
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import tomllib
import zipfile

from develop import ROOT, file_hash, read_json, source_revision


def copy(source, destination, executable=False):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    if executable:
        destination.chmod(0o755)


def macos_plist(product, channel, version):
    identity = product["channels"][channel]
    return {
        "CFBundleName": identity["display_name"],
        "CFBundleDisplayName": identity["display_name"],
        "CFBundleIdentifier": identity["app_id"],
        "CFBundleExecutable": product["binary_name"],
        "CFBundlePackageType": "APPL", "CFBundleIconFile": "Lineloft.icns",
        "CFBundleVersion": version, "CFBundleShortVersionString": version,
        "LSMinimumSystemVersion": "12.0", "NSHighResolutionCapable": True,
        "NSPrincipalClass": "NSApplication",
        "NSAppleEventsUsageDescription": "Lineloft can open files in your development tools.",
        "CFBundleURLTypes": [{"CFBundleURLName": identity["app_id"],
                              "CFBundleURLSchemes": [product[key] for key in
                                 ["uri_scheme", "cli_scheme", "dock_action_scheme"]]}],
        "CFBundleDocumentTypes": [{"CFBundleTypeName": "Source code", "CFBundleTypeRole": "Editor",
                                   "LSHandlerRank": "Alternate", "LSItemContentTypes": ["public.text"]}],
    }


def desktop_entry(product, channel):
    identity = product["channels"][channel]
    return ("[Desktop Entry]\nType=Application\n"
            f"Name={identity['display_name']}\nExec={product['binary_name']} %U\n"
            f"Icon={identity['app_id']}\nStartupWMClass={identity['app_id']}\n"
            "Terminal=false\nCategories=Development;IDE;TextEditor;\n"
            f"MimeType=text/plain;x-scheme-handler/{product['uri_scheme']};\n")


def windows_installer(product, channel, version, directory):
    identity = product["channels"][channel]
    # Paths are generated beside the script so building a package never installs it.
    return f'''[Setup]
AppId={identity["app_id"]}
AppName={identity["display_name"]}
AppVersion={version}
AppPublisher={product["publisher"]}
DefaultDirName={{localappdata}}\\Programs\\{identity["display_name"]}
DefaultGroupName={identity["display_name"]}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
AppMutex={identity["instance_id"]}-Instance-Mutex
UninstallDisplayIcon={{app}}\\Lineloft.exe
SetupIconFile={directory}\\Lineloft.ico
OutputDir=.
OutputBaseFilename=lineloft-{version}-{channel}-windows-x64-setup
Compression=lzma2
SolidCompression=yes
CloseApplications=no
[Files]
Source: "{directory}\\*"; DestDir: "{{app}}"; Flags: ignoreversion recursesubdirs createallsubdirs
[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "protocol"; Description: "Register lineloft:// links"; Flags: unchecked
[Icons]
Name: "{{group}}\\{identity["display_name"]}"; Filename: "{{app}}\\Lineloft.exe"; AppUserModelID: "{identity["app_id"]}"
Name: "{{userdesktop}}\\{identity["display_name"]}"; Filename: "{{app}}\\Lineloft.exe"; Tasks: desktopicon
[Registry]
Root: HKCU; Subkey: "Software\\Classes\\{product["uri_scheme"]}"; ValueType: string; ValueName: ""; ValueData: "URL:Lineloft"; Tasks: protocol; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\\Classes\\{product["uri_scheme"]}"; ValueType: string; ValueName: "URL Protocol"; ValueData: ""; Tasks: protocol
Root: HKCU; Subkey: "Software\\Classes\\{product["uri_scheme"]}\\shell\\open\\command"; ValueType: string; ValueName: ""; ValueData: """{{app}}\\Lineloft.exe"" ""%1"""; Tasks: protocol
'''


def package(root, binaries, output, installer=False, dmg=False, require_clean=False):
    manifest = root / "crates/product_config/product.json"
    product = read_json(manifest)
    record_path = binaries / "lineloft-build.json"
    record = read_json(record_path)
    if require_clean and (not record.get("source_commit") or record.get("source_dirty", True)):
        raise ValueError("Release packages require a recorded clean source commit; commit and rebuild first")
    if require_clean and source_revision(root) != {"source_commit": record["source_commit"], "source_dirty": False}:
        raise ValueError("The checkout differs from the recorded build commit; rebuild before packaging")
    if dmg and sys.platform != "darwin":
        raise ValueError("DMG images must be built on macOS")
    if record["profile"] == "dev":
        raise ValueError("Debug builds read assets from the checkout. Package release or release-fast instead.")
    if record["platform"] != sys.platform or record["architecture"] != platform.machine():
        raise ValueError("Package on the same OS and architecture that produced the build")
    if record["product_sha256"] != file_hash(manifest):
        raise ValueError("Product identity changed since the build; rebuild before packaging")
    if record["cargo_lock_sha256"] != file_hash(root / "Cargo.lock"):
        raise ValueError("Cargo.lock changed since the build; rebuild before packaging")
    licenses = root / "assets/licenses.md"
    if not licenses.is_file() or not licenses.stat().st_size:
        raise ValueError("Third-party licenses are missing; rebuild before packaging")
    if record.get("licenses_sha256") != file_hash(licenses):
        raise ValueError("Third-party licenses changed or were not recorded; rebuild before packaging")
    capability_report = binaries / "lineloft-capabilities.json"
    if not capability_report.is_file() or record.get("capabilities_sha256") != file_hash(capability_report):
        raise ValueError("Capability audit is missing or changed; rebuild before packaging")
    capabilities = read_json(capability_report)
    if capabilities.get("errors") != [] or capabilities.get("requested_features") != record.get("features"):
        raise ValueError("Capability audit does not match this build")
    for name, expected in record["binaries"].items():
        if Path(name).name != name or file_hash(binaries / name) != expected:
            raise ValueError(f"Build binary changed: {name}")
    channel = record["channel"]
    with (root / "crates/lineloft/Cargo.toml").open("rb") as source:
        version = tomllib.load(source)["package"]["version"]
    output.mkdir(parents=True, exist_ok=False)
    identity = product["channels"][channel]
    name = product["binary_name"]
    icons = root / "crates/lineloft/resources/branding"
    bundle = output / (identity["display_name"] + (".app" if sys.platform == "darwin" else ""))
    bundle.mkdir()
    if sys.platform == "win32":
        copy(binaries / f"{name}.exe", bundle / "Lineloft.exe")
        copy(binaries / "cli.exe", bundle / "bin/lineloft.exe")
        for helper in ["conpty.dll", "OpenConsole.exe"]:
            copy(binaries / helper, bundle / helper)
        copy(icons / "app-icon.ico", bundle / "Lineloft.ico")
        installer_path = output / "lineloft.iss"
        installer_path.write_text(windows_installer(product, channel, version, bundle.name), encoding="utf-8-sig")
    elif sys.platform == "darwin":
        copy(binaries / name, bundle / f"Contents/MacOS/{name}", True)
        copy(binaries / "cli", bundle / "Contents/MacOS/cli", True)
        copy(icons / "app-icon.icns", bundle / "Contents/Resources/Lineloft.icns")
        (bundle / "Contents/Info.plist").write_bytes(plistlib.dumps(macos_plist(product, channel, version)))
    elif sys.platform == "linux":
        copy(binaries / name, bundle / "libexec/lineloft-editor", True)
        copy(binaries / "cli", bundle / f"bin/{name}", True)
        copy(icons / "app-icon.png", bundle / f"share/icons/hicolor/1024x1024/apps/{identity['app_id']}.png")
        desktop = bundle / f"share/applications/{identity['app_id']}.desktop"
        desktop.parent.mkdir(parents=True, exist_ok=True)
        desktop.write_text(desktop_entry(product, channel), encoding="utf-8")
        libraries = subprocess.run(["ldd", str(bundle / "libexec/lineloft-editor")], check=True, capture_output=True, text=True)
        (bundle / "runtime-libraries.txt").write_text(libraries.stdout, encoding="utf-8")
        if "not found" in libraries.stdout:
            raise RuntimeError("Missing Linux runtime libraries; see runtime-libraries.txt")
    else:
        raise ValueError(f"Unsupported package platform: {sys.platform}")
    resource_root = bundle / "Contents/Resources" if sys.platform == "darwin" else bundle
    for name in ["LICENSE-GPL", "LICENSE-APACHE", "LICENSE-AGPL", "NOTICE"]:
        if (root / name).is_file():
            copy(root / name, resource_root / name)
    copy(licenses, resource_root / "third-party-licenses.md")
    copy(manifest, resource_root / "product.json")
    copy(record_path, resource_root / "lineloft-build.json")
    copy(capability_report, resource_root / "lineloft-capabilities.json")
    (resource_root / "SOURCE.txt").write_text(
        "Lineloft is an independent editor based on the upstream code at commit "
        "c84af5b99cbc366d675064e52b23664a015b6e35.\n"
        "Original source: https://github.com/zed-industries/zed\n"
        "Lineloft source: https://github.com/itrunswap/Lineloft\n"
        f"Source commit: {record.get('source_commit', 'unrecorded')}\n"
        f"Source has local changes: {record.get('source_dirty', True)}\n"
        "No publisher certificate is included. macOS bundles use an ad-hoc signature, without notarization.\n"
        "Linux archives use the host system libraries listed in runtime-libraries.txt.\n", encoding="utf-8")
    if sys.platform == "darwin":
        subprocess.run(["codesign", "--force", "--sign", "-", str(bundle / "Contents/MacOS/cli")], check=True)
        subprocess.run(["codesign", "--force", "--deep", "--sign", "-", str(bundle)], check=True)
        subprocess.run(["codesign", "--verify", "--deep", "--strict", str(bundle)], check=True)
    inventory = {path.relative_to(bundle).as_posix(): file_hash(path)
                 for path in sorted(bundle.rglob("*")) if path.is_file()}
    (output / "SHA256.json").write_text(json.dumps(inventory, indent=2) + "\n", encoding="utf-8")
    archive_name = f"lineloft-{version}-{channel}-{sys.platform}-{platform.machine().lower()}"
    if sys.platform == "win32":
        archive_path = output / (archive_name + ".zip")
        with zipfile.ZipFile(archive_path, "x", compression=zipfile.ZIP_DEFLATED) as archive:
            for path in sorted(bundle.rglob("*")):
                if path.is_file():
                    archive.write(path, path.relative_to(output))
        if installer:
            compiler = shutil.which("ISCC")
            if not compiler:
                raise RuntimeError("Portable ZIP is ready. Install Inno Setup 6 and add ISCC to PATH to build lineloft.iss")
            subprocess.run([compiler, str(installer_path)], cwd=output, check=True)
    else:
        archive_path = output / (archive_name + ".tar.gz")
        with tarfile.open(archive_path, "x:gz") as archive:
            archive.add(bundle, arcname=bundle.name)
    if dmg:
        architecture = {"arm64": "arm64", "x86_64": "x64"}.get(platform.machine().lower())
        if architecture is None:
            raise ValueError(f"Unsupported macOS architecture: {platform.machine()}")
        disk_image = output / f"lineloft-{version}-{channel}-macos-{architecture}.dmg"
        with tempfile.TemporaryDirectory(prefix="dmg-", dir=output) as temporary:
            staging = Path(temporary)
            shutil.copytree(bundle, staging / bundle.name, symlinks=True)
            (staging / "Applications").symlink_to("/Applications", target_is_directory=True)
            subprocess.run(["hdiutil", "create", "-volname", identity["display_name"],
                            "-srcfolder", str(staging), "-ov", "-format", "UDZO", str(disk_image)], check=True)
        subprocess.run(["hdiutil", "verify", str(disk_image)], check=True)
    for artifact in sorted(output.iterdir()):
        if artifact.is_file() and (artifact.suffix in {".zip", ".exe", ".dmg"} or artifact.name.endswith(".tar.gz")):
            artifact.with_name(artifact.name + ".sha256").write_text(
                f"{file_hash(artifact)}  {artifact.name}\n", encoding="ascii")
    print(f"Package: {archive_path}\nSHA-256: {file_hash(archive_path)}")
    return archive_path


def main():
    parser = argparse.ArgumentParser(description="Package a verified local Lineloft build without installing or publishing it.")
    parser.add_argument("--profile", choices=["dev", "release", "release-fast"], default="release")
    parser.add_argument("--binaries", type=Path)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--installer", action="store_true", help="Also compile the Windows Inno Setup installer")
    parser.add_argument("--dmg", action="store_true", help="Also create and verify a macOS disk image")
    parser.add_argument("--require-clean", action="store_true", help="Require a build from a clean, recorded Git commit")
    arguments = parser.parse_args()
    binaries = arguments.binaries or ROOT / "target" / ("debug" if arguments.profile == "dev" else arguments.profile)
    output = arguments.output or ROOT / "dist/lineloft" / time.strftime("%Y%m%d-%H%M%S")
    package(ROOT, binaries.resolve(), output.resolve(), arguments.installer, arguments.dmg, arguments.require_clean)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        main()
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.CalledProcessError) as error:
        print(f"Lineloft package: {error}", file=sys.stderr)
        sys.exit(1)
