---
title: Built-in Terminal - Lineloft
description: Lineloft's integrated terminal with multiple instances, custom shells, and deep editor integration.
---

# Terminal

Lineloft includes a built-in terminal emulator that supports multiple terminal instances, custom shells, and deep integration with the editor.

## Opening Terminals

| Action                  | macOS           | Linux/Windows   |
| ----------------------- | --------------- | --------------- |
| Toggle terminal panel   | `` Ctrl+` ``    | `` Ctrl+` ``    |
| Open new terminal       | `Ctrl+~`        | `Ctrl+~`        |
| Open terminal in center | Command palette | Command palette |

You can also open a terminal from the command palette with {#action terminal_panel::Toggle} or {#action workspace::NewTerminal}.

### Terminal Panel vs Center Terminal

Terminals can open in two locations:

- **Terminal Panel** — Docked at the bottom (default), left, or right of the workspace. Toggle with `` Ctrl+` ``.
- **Center Pane** — Opens as a regular tab alongside your files. Use {#action workspace::NewCenterTerminal} from the command palette.

## Working with Multiple Terminals

Create additional terminals with `Cmd+N` (macOS) or `Ctrl+N` (Linux/Windows) while focused in the terminal panel. Each terminal appears as a tab in the panel.

In the Fleet workbench, plain shell tabs appear as **Terminal**, **Terminal 2** and so on. Moving a tab or closing its neighbor preserves its number. Right-click a terminal tab and choose **Rename…** to label that session. Clear the name to restore its default title. Hover over a tab to see its shell and directory.

Split terminals horizontally with `Cmd+D` (macOS) or `Ctrl+Shift+5` (Linux/Windows).

## Configuring the Shell

In Lineloft, open **Settings > Terminal > Environment > Default Terminal Profile**.
Choose **System default**, an installed shell, or a saved profile. Installed shells
are detected from `PATH` and standard installation locations. On Windows this
includes available PowerShell, CMD, Git Bash, Nushell, and WSL executables.

Choose **Add Terminal Profile…** to enter a name and executable. **Browse…** accepts
an executable or an installation folder containing one supported shell. If the
folder contains several shells, select the executable. Enter each argument in its
own field, without enclosing quotes. For example, a WSL profile uses `wsl.exe`,
then separate `-d` and `Ubuntu` arguments. Detection does not enumerate WSL
distributions or start shell programs.

**Save and Select** saves the profile locally and applies it to the selected
Global or project setting. **Edit Current Profile…** edits the selected profile;
**Restore Inherited Setting** removes the override. **Refresh Detected Shells**
checks for new installations. The selected profile also applies to new Run
tasks that inherit their shell. A project profile takes priority over the global
profile. Open a new terminal to use the change. Existing
terminal sessions keep their shell. Remote projects accept remote executable
paths; local executable browsing is unavailable for those project settings.

Use **Edit in settings.json** to view or edit the underlying configuration.
By default, the system shell is used. To select a different shell in JSON:

```json [settings]
{
  "terminal": {
    "shell": {
      "program": "/bin/zsh"
    }
  }
}
```

To pass arguments to your shell:

```json [settings]
{
  "terminal": {
    "shell": {
      "with_arguments": {
        "program": "/bin/bash",
        "args": ["--login"]
      }
    }
  }
}
```

## Working Directory

Open **Settings > Terminal > Environment > Working Directory** to control where
new terminals start. Select **Always**, then use **Browse Folder…** or enter a
folder path. This is separate from choosing the shell executable.

Control where new terminals start:

| Value                                         | Behavior                                                                                                          |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| `"current_file_directory"`                    | Uses the current file's directory, falling back to the project directory, then the first project in the workspace |
| `"current_project_directory"`                 | Uses the current file's project directory (default)                                                               |
| `"first_project_directory"`                   | Uses the first project in your workspace                                                                          |
| `"always_home"`                               | Always starts in your home directory                                                                              |
| `{ "always": { "directory": "~/projects" } }` | Always starts in a specific directory                                                                             |

```json [settings]
{
  "terminal": {
    "working_directory": "first_project_directory"
  }
}
```

## Environment Variables

Add environment variables to all terminal sessions:

```json [settings]
{
  "terminal": {
    "env": {
      "EDITOR": "lineloft --wait",
      "MY_VAR": "value"
    }
  }
}
```

> **Tip:** Use `:` to separate multiple values in a single variable: `"PATH": "/custom/path:$PATH"`

### Python Virtual Environment Detection

Lineloft can automatically activate Python virtual environments when opening a terminal. By default, it searches for `.env`, `env`, `.venv`, and `venv` directories:

```json [settings]
{
  "terminal": {
    "detect_venv": {
      "on": {
        "directories": [".venv", "venv"],
        "activate_script": "default"
      }
    }
  }
}
```

The `activate_script` option supports `"default"`, `"csh"`, `"fish"`, and `"nushell"`.

To disable virtual environment detection:

```json [settings]
{
  "terminal": {
    "detect_venv": "off"
  }
}
```

## Fonts and Appearance

Lineloft includes JetBrains Mono, Inter Variable, Lilex, and IBM Plex Sans.
On Windows, Inter appears as **Inter Variable Text** in the font picker.
The font picker lists bundled and installed system fonts alphabetically, with one
font name per row. It opens at the current font and closes after you select a font.
JetBrains Mono suits code and console text; Inter Variable suits interface labels.
Missing characters, including Chinese glyphs, use the available fallback fonts.

Configure each area separately in Settings:

| Area             | Settings page                       | JSON keys                                            |
| ---------------- | ----------------------------------- | ---------------------------------------------------- |
| Interface        | Appearance > UI Font                | `ui_font_family`, `ui_font_size`                     |
| Editor           | Appearance > Buffer Font            | `buffer_font_family`, `buffer_font_size`             |
| Terminal         | Terminal > Font                     | `terminal.font_family`, `terminal.font_size`         |
| Run/debug output | Terminal > Run & Debug Console Font | `terminal.run_font_family`, `terminal.run_font_size` |

Unset console font options inherit the terminal font, which in turn inherits the
editor font. Fonts do not need to be installed into Windows to use bundled
families in Lineloft.

The terminal can use different fonts from the editor:

```json [settings]
{
  "terminal": {
    "font_family": "JetBrains Mono",
    "font_size": 14,
    "font_features": {
      "calt": false
    },
    "line_height": "comfortable"
  }
}
```

Line height options:

- `"comfortable"` — 1.618 ratio, good for reading (default)
- `"standard"` — 1.3 ratio, better for TUI applications with box-drawing characters
- `{ "custom": 1.5 }` — Custom ratio

### Run and Debug Output Colors

In Lineloft, open **Settings > Terminal > Run & Debug Console Font**:

- **Request Colored Output** asks newly started Run/debug terminal tasks to emit
  ANSI colors. It supplies `SPRING_OUTPUT_ANSI_ENABLED=ALWAYS`, `CLICOLOR=1`, and
  `FORCE_COLOR=1` unless those environment variables are already set. `NO_COLOR`
  or `FORCE_COLOR=0` disables this automatic request. Explicit task environment
  values are retained. Normal interactive terminal sessions are unaffected.
- **Highlight Log Levels** highlights recognized plain-text log prefixes such as
  INFO, WARN, ERROR, DEBUG, and TRACE when no explicit foreground color is present.
  Original ANSI colors and copied output text are preserved. Arbitrary words in
  message bodies are not highlighted.

Both options are enabled by default. Restart a running task to apply environment
changes. A custom Logback/Log4j pattern still needs its own color tokens for
colored timestamps and logger names; plain-level highlighting does not recreate
an application's entire logging pattern. ANSI requests also depend on whether
the program supports these environment variables.

In **Run & Debug > Running**, the restart arrow appears immediately before the
red stop button. It restarts that instance. The stop button stops only that
instance; other running configurations continue. The ellipsis menu retains
configuration editing actions.

### Cursor

Configure cursor appearance:

```json [settings]
{
  "terminal": {
    "cursor_shape": "bar",
    "blinking": "on"
  }
}
```

Cursor shapes: `"block"`, `"bar"`, `"underline"`, `"hollow"`

Blinking options: `"off"`, `"terminal_controlled"` (default), `"on"`

### Minimum Contrast

Lineloft adjusts terminal colors to maintain readability. The default value of `45` ensures text remains visible. Set to `0` to disable contrast adjustment and use exact theme colors:

```json [settings]
{
  "terminal": {
    "minimum_contrast": 0
  }
}
```

## Scrolling

Navigate terminal history with these keybindings:

| Action           | macOS                          | Linux/Windows    |
| ---------------- | ------------------------------ | ---------------- |
| Scroll page up   | `Shift+PageUp` or `Cmd+Up`     | `Shift+PageUp`   |
| Scroll page down | `Shift+PageDown` or `Cmd+Down` | `Shift+PageDown` |
| Scroll line up   | `Shift+Up`                     | `Shift+Up`       |
| Scroll line down | `Shift+Down`                   | `Shift+Down`     |
| Scroll to top    | `Shift+Home` or `Cmd+Home`     | `Shift+Home`     |
| Scroll to bottom | `Shift+End` or `Cmd+End`       | `Shift+End`      |

Adjust scroll speed with:

```json [settings]
{
  "terminal": {
    "scroll_multiplier": 3.0
  }
}
```

## Copy and Paste

| Action | macOS   | Linux/Windows  |
| ------ | ------- | -------------- |
| Copy   | `Cmd+C` | `Ctrl+Shift+C` |
| Paste  | `Cmd+V` | `Ctrl+Shift+V` |

### Copy on Select

Automatically copy selected text to the clipboard:

```json [settings]
{
  "terminal": {
    "copy_on_select": true
  }
}
```

### Keep Selection After Copy

By default, text stays selected after copying. To clear the selection:

```json [settings]
{
  "terminal": {
    "keep_selection_on_copy": false
  }
}
```

## Search

Search terminal content with `Cmd+F` (macOS) or `Ctrl+Shift+F` (Linux/Windows). This opens the same search bar used in the editor.

## Vi Mode

Toggle vi-style navigation in the terminal with `Ctrl+Shift+Space`. This allows you to navigate and select text using vi keybindings.

## Clear Terminal

Clear the terminal screen:

- macOS: `Cmd+K`
- Linux/Windows: `Ctrl+Shift+L`

## Option as Meta (macOS)

For Emacs users or applications that use Meta key combinations, enable Option as Meta:

```json [settings]
{
  "terminal": {
    "option_as_meta": true
  }
}
```

This reinterprets the Option key as Meta, allowing sequences like `Alt+X` to work correctly.

## Alternate Scroll Mode

When enabled, mouse scroll events are converted to arrow key presses in applications like `vim` or `less`:

```json [settings]
{
  "terminal": {
    "alternate_scroll": "on"
  }
}
```

## Path Hyperlinks

Lineloft detects file paths in terminal output and makes them clickable. `Cmd+Click` (macOS) or `Ctrl+Click` (Linux/Windows) opens the file in Lineloft, jumping to the line number if one is detected.

Common formats recognized:

- `src/main.rs:42` — Opens at line 42
- `src/main.rs:42:10` — Opens at line 42, column 10
- `File "script.py", line 10` — Python tracebacks

By default, `Cmd+Click`/`Ctrl+Click` opens links even when the running application has enabled mouse reporting (e.g. vim with `mouse=a`, htop). If you prefer those clicks to be forwarded to the application instead, disable `open_links_in_mouse_mode`; links can then still be opened with `Shift+Cmd+Click` (`Shift+Ctrl+Click`):

```json
{
  "terminal": {
    "open_links_in_mouse_mode": false
  }
}
```

## Panel Configuration

### Dock Position

```json [settings]
{
  "terminal": {
    "dock": "bottom"
  }
}
```

Options: `"bottom"` (default), `"left"`, `"right"`

### Default Size

```json [settings]
{
  "terminal": {
    "default_width": 640,
    "default_height": 320
  }
}
```

### Terminal Button

Hide the terminal button in the status bar:

```json [settings]
{
  "terminal": {
    "button": false
  }
}
```

### Toolbar

Show the terminal title in a breadcrumb toolbar:

```json [settings]
{
  "terminal": {
    "toolbar": {
      "breadcrumbs": true
    }
  }
}
```

The title can be set by your shell using the escape sequence `\e]2;Title\007`.

## Integration with Tasks

The terminal integrates with Lineloft's [task system](./tasks.md). When you run a task, it executes in the terminal. Rerun the last task from a terminal with:

- macOS: `Cmd+Alt+R`
- Linux/Windows: `Ctrl+Shift+R` or `Alt+T`

## AI Assistance

Get help with terminal commands using the [Inline Assistant](./ai/inline-assistant.md):

- macOS: `Ctrl+Enter`
- Linux/Windows: `Ctrl+Enter` or `Ctrl+I`

This opens the Inline Assistant to help explain errors, suggest commands, or troubleshoot issues. AI agents in the [Agent Panel](./ai/agent-panel.md) can also run terminal commands as part of their workflow.

## Sending Text and Keystrokes

For advanced keybinding customization, you can send raw text or keystrokes to the terminal:

```json [keymap]
{
  "context": "Terminal",
  "bindings": {
    "alt-left": ["terminal::SendText", "\u001bb"],
    "ctrl-c": ["terminal::SendKeystroke", "ctrl-c"]
  }
}
```

## All Terminal Settings

For the complete list of terminal settings, see the [Terminal section in All Settings](./reference/all-settings.md#terminal).

## What's Next

- [Tasks](./tasks.md) — Run commands and scripts from Lineloft
- [REPL](./repl.md) — Interactive code execution
- [CLI Reference](./reference/cli.md) — Command-line interface for opening files in Lineloft
