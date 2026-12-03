---
title: Installing Extensions
description: "Browse, install, and manage extensions from the Lineloft Extension Gallery."
---

# Installing Extensions {#installing-extensions}

Extensions add functionality to Lineloft, including languages, themes, and AI tools. Browse and install compatible extensions from the Extension Gallery. The gallery uses the public extension registry unless a registry is configured using `server_url`.

Open the Extension Gallery with {#kb lineloft::Extensions}, or select "Lineloft > Extensions" from the menu bar.

## Installation Location

- On macOS, extensions are installed in `~/Library/Application Support/Lineloft/extensions`.
- On Linux, they are installed in either `$XDG_DATA_HOME/lineloft/extensions` or `~/.local/share/lineloft/extensions`.
- On Windows, the directory is `%LOCALAPPDATA%\Lineloft\extensions`.

This directory contains two subdirectories:

- `installed`, which contains the source code for each extension.
- `work` which contains files created by the extension itself, such as downloaded language servers.

## Auto-installing

To automate extension installation/uninstallation see the docs for [auto_install_extensions](../reference/all-settings.md#auto-install-extensions).
