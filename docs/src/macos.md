---
title: Lineloft on macOS
description: Build, install and troubleshoot Lineloft on macOS.
---

# Lineloft on macOS

Lineloft is developed primarily on macOS, making it a first-class platform with full feature support.

## Installing Lineloft

Download the disk image for Apple Silicon or Intel from [GitHub Releases](https://github.com/itrunswap/Lineloft/releases). Open the image and drag Lineloft to Applications.

For development builds, use the [macOS build instructions](./development/macos.md).

## System Requirements

- macOS 12.0 (Monterey) or later
- Apple Silicon (M1/M2/M3/M4) or Intel processor

Lineloft uses Metal for GPU-accelerated rendering, which is available on all supported macOS versions.

## Installing the CLI

Lineloft includes a command-line tool for opening files and projects from Terminal. To install it:

1. Open Lineloft
2. Open the command palette with `Cmd+Shift+P`
3. Run {#action cli::InstallCliBinary}

This creates a `lineloft` command in `/usr/local/bin`. You can then open files and folders:

```sh
lineloft .                    # Open current folder
lineloft file.txt             # Open a file
lineloft project/ file.txt    # Open a folder and a file
```

See the [CLI Reference](./reference/cli.md) for all available options.

## Uninstall

1. Quit Lineloft if it's running
2. Drag Lineloft from Applications to the Trash
3. Optionally, remove your settings and extensions:

```sh
rm -rf ~/.config/lineloft
rm -rf ~/Library/Application\ Support/Lineloft
rm -rf ~/Library/Caches/Lineloft
rm -rf ~/Library/Logs/Lineloft
rm -rf ~/Library/Saved\ Application\ State/dev.lineloft.Lineloft.savedState
```

If you installed the CLI, remove it with:

```sh
rm /usr/local/bin/lineloft
```

## Troubleshooting

### Lineloft won't open or shows "damaged" warning

If macOS reports that Lineloft is damaged or can't be opened, it's likely a Gatekeeper issue. Try:

1. Right-click (or Control-click) on Lineloft in Applications
2. Select "Open" from the context menu
3. Click "Open" in the dialog that appears

This tells macOS to trust the application.

If that doesn't work, remove the quarantine attribute:

```sh
xattr -cr /Applications/Lineloft.app
```

### CLI command not found

If the `lineloft` command isn't available after installation:

1. Check that `/usr/local/bin` is in your PATH
2. Try reinstalling the CLI via {#action cli::InstallCliBinary} in the command palette
3. Open a new terminal window to reload your PATH

### Can't install CLI {#cant-install-cli}

{#action cli::InstallCliBinary} writes a `lineloft` symlink to `/usr/local/bin`, which requires administrator privileges. If your macOS account isn't in the `admin` group, Lineloft can't create that symlink and will report that it can't install the CLI automatically.

Instead, you can add an alias pointing to the `cli` binary bundled inside the app. The path depends on where Lineloft is installed:

```sh
# Default install (Lineloft in /Applications)
alias lineloft="/Applications/Lineloft.app/Contents/MacOS/cli"

# User install (Lineloft in ~/Applications)
alias lineloft="$HOME/Applications/Lineloft.app/Contents/MacOS/cli"

# Preview build (Lineloft Preview in ~/Applications)
alias lineloft="$HOME/Applications/Lineloft Preview.app/Contents/MacOS/cli"
```

Add the line that matches your install to your shell configuration file. Use `~/.zshrc` for Zsh (the default on modern macOS) or `~/.bashrc` for Bash.

After you restart your shell, you will be able to use `lineloft` from your terminal:

```sh
lineloft .              # Open current folder
lineloft file.txt       # Open a file
```

### GPU or rendering issues

Lineloft uses Metal for rendering. If you experience graphical glitches:

1. Ensure macOS is up to date
2. Restart your Mac to reset the GPU state
3. Check Activity Monitor for GPU pressure from other apps

### High memory or CPU usage

If Lineloft uses more resources than expected:

1. Check for runaway language servers in the terminal output ({#action lineloft::OpenLog})
2. Try disabling extensions one by one to identify conflicts
3. For large projects, consider using [project settings](./reference/all-settings.md#file-scan-exclusions) to exclude unnecessary folders from indexing

For additional help, see the [Troubleshooting guide](./troubleshooting.md) or visit the [project discussions](https://github.com/itrunswap/Lineloft/discussions).
