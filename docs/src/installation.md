---
title: Install Lineloft
description: Download Lineloft for Windows or macOS, or build it from source.
---

# Installing Lineloft

Download the file for your platform from [GitHub Releases](https://github.com/itrunswap/Lineloft/releases). The available platforms are listed on each release. Each published installer or archive has a corresponding SHA-256 checksum file.

| Platform              | File                      | Install                                                     |
| --------------------- | ------------------------- | ----------------------------------------------------------- |
| Windows x64           | `*-windows-x64-setup.exe` | Open the installer and launch Lineloft from the Start menu. |
| Windows x64, portable | `*-win32-amd64.zip`       | Extract the complete archive and launch `Lineloft.exe`.     |
| macOS Apple Silicon   | `*-macos-arm64.dmg`       | Open the DMG and drag Lineloft to Applications.             |
| macOS Intel           | `*-macos-x64.dmg`         | Open the DMG and drag Lineloft to Applications.             |

The macOS bundles target macOS 12.0 and later. Build and signing details are in the [repository README](../../README.md#构建发布包).

For Linux, see [the Linux build instructions](./linux.md). To build for other platforms, use the [native build guides](./development.md).

After installing, open a folder and configure its toolchain using [Project Environments & Smart Mode](./lineloft-project-environments.md).
