---
title: CLI Reference
description: "Reference for Lineloft's command-line interface (CLI), including opening files and directories, integrating with tools, and controlling Lineloft from scripts."
---

# CLI Reference

Use Lineloft's command-line interface (CLI) to open files and directories, integrate with other tools, and control Lineloft from scripts.

## Installation

**macOS:** Run the {#action cli::InstallCliBinary} command from the command palette ({#kb command_palette::Toggle}) to install the `lineloft` CLI to `/usr/local/bin/lineloft`.

**Linux:** The CLI is included with Lineloft packages. The binary name may vary by distribution (commonly `lineloft` or `zeditor`).

**Windows:** The CLI is included with Lineloft. Add Lineloft's installation directory to your PATH, or use the full path to `lineloft.exe`.

## Usage

```sh
lineloft [OPTIONS] [PATHS]...
```

## Opening Files and Directories

Open a file:

```sh
lineloft myfile.txt
```

Open a directory as a workspace:

```sh
lineloft ~/projects/myproject
```

Open multiple files or directories:

```sh
lineloft file1.txt file2.txt ~/projects/myproject
```

Open a file at a specific line and column:

```sh
lineloft myfile.txt:42        # Open at line 42
lineloft myfile.txt:42:10     # Open at line 42, column 10
```

## Options

### `-w`, `--wait`

Wait for all opened files to be closed before the CLI exits. When opening a directory, waits until the window is closed.

This is useful for integrating Lineloft with tools that expect an editor to block until editing is complete (e.g., `git commit`):

```sh
export EDITOR="lineloft --wait"
git commit  # Opens Lineloft and waits for you to close the commit message file
```

### `-n`, `--new`

Open paths in a new workspace window, even if the paths are already open in an existing window:

```sh
lineloft -n ~/projects/myproject
```

### `-a`, `--add`

Add paths to the currently focused workspace instead of opening a new window. When multiple workspace windows are open, files open in the focused window:

```sh
lineloft -a newfile.txt
```

### `-r`, `--reuse`

Reuse an existing window, replacing its current workspace with the new paths:

```sh
lineloft -r ~/projects/different-project
```

### `-e`, `--existing`

Open paths in an existing Lineloft window instead of creating a new one:

```sh
lineloft -e myfile.txt
```

By default (without `-n`, `-a`, `-r`, or `-e`), directories open in the current window's sidebar. You can change this default with the `cli_default_open_behavior` setting. See [Windows & Projects](../windows-and-projects.md) for more details.

### `--diff <OLD_PATH> <NEW_PATH>`

Open a diff view comparing two files. Can be specified multiple times:

```sh
lineloft --diff file1.txt file2.txt
lineloft --diff old.rs new.rs --diff old2.rs new2.rs
```

### `--foreground`

Run Lineloft in the foreground, keeping the terminal attached. Useful for debugging:

```sh
lineloft --foreground
```

### `--user-data-dir <DIR>`

Use a custom directory for all user data (database, extensions, logs) instead of the default location:

```sh
lineloft --user-data-dir ~/.lineloft-custom
```

Default locations:

- **macOS:** `~/Library/Application Support/Lineloft`
- **Linux:** `$XDG_DATA_HOME/lineloft` (typically `~/.local/share/lineloft`)
- **Windows:** `%LOCALAPPDATA%\Lineloft`

### `-v`, `--version`

Print Lineloft's version and exit:

```sh
lineloft --version
```

### `--completions <SHELL>`

Generate shell completions for the `lineloft` CLI:

#### Bash

Add to `~/.bashrc`:

```bash
eval "$(lineloft --completions bash)"
```

#### Elvish

Add to `~/.config/elvish/rc.elv`:

```elvish
set edit:completion:arg-completer[lineloft] = { |@args|
    eval (lineloft --completions elvish | slurp)
    $edit:completion:arg-completer[lineloft] $@args
}
```

#### Fish

Add to `~/.config/fish/config.fish`:

```fish
lineloft --completions fish | source
```

#### Nushell

Add to `~/.config/nushell/config.nu`:

```nu
mkdir ($nu.data-dir | path join "vendor/autoload")
^lineloft --completions nushell | save --force ($nu.data-dir | path join "vendor/autoload/lineloft.nu")
```

#### Powershell

Add to `$PROFILE`:

```powershell
(&lineloft --completions powershell) | Out-String | Invoke-Expression
```

#### Zsh

Add to `~/.zshrc`:

```zsh
eval "$(lineloft --completions zsh)"
```

### `--uninstall`

Uninstall Lineloft and remove all related files (macOS and Linux only):

```sh
lineloft --uninstall
```

### `--lineloft <PATH>`

Specify a custom path to the Lineloft application or binary:

```sh
lineloft --lineloft /path/to/Lineloft.app myfile.txt
```

## Reading from Standard Input

Read content from stdin by passing `-` as the path:

```sh
echo "Hello, World!" | lineloft -
cat myfile.txt | lineloft -
ps aux | lineloft -
```

This creates a temporary file with the stdin content and opens it in Lineloft.

## URL Handling

The CLI can open `lineloft://`, `file://`, and `ssh://` URLs:

```sh
lineloft lineloft://settings
lineloft file:///Users/whatever/.zshrc
lineloft ssh://me@example.com/abs/path
lineloft ssh://me@example.com:/abs/path
lineloft ssh://me@example.com/~/project
lineloft ssh://me@example.com:~/project
```

## Using Lineloft as Your Default Editor

Set Lineloft as your default editor for Git and other tools:

```sh
export EDITOR="lineloft --wait"
export VISUAL="lineloft --wait"
```

Add these lines to your shell configuration file (e.g., `~/.bashrc`, `~/.zshrc`).

## macOS: Switching Release Channels

On macOS, you can launch a specific release channel by passing the channel name as the first argument:

```sh
lineloft --stable myfile.txt
lineloft --preview myfile.txt
lineloft --nightly myfile.txt
```

## WSL Integration (Windows)

On Windows, the CLI supports opening paths from WSL distributions. This is handled automatically when launching Lineloft from within WSL.

## Exit Codes

| Code | Meaning                           |
| ---- | --------------------------------- |
| `0`  | Success                           |
| `1`  | Error (details printed to stderr) |

When using `--wait`, the exit code reflects whether the files were saved before closing.
