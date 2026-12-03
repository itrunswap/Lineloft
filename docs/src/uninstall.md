---
title: Uninstall Lineloft
description: Uninstall Lineloft and locate the per-user settings and data directories.
---

# Uninstall Lineloft

Quit Lineloft, then remove it using the same installation method:

- **Windows installer** — Open **Settings → Apps → Installed apps**, select Lineloft, and choose **Uninstall**.
- **Windows ZIP** — Remove the extracted Lineloft folder.
- **macOS** — Move `Lineloft.app` from Applications to the Trash.
- **Linux** — Remove the application and its launchers. The [Linux guide](./linux.md#uninstalling-lineloft) lists the application and settings paths.

To remove local settings or cache data too, back up anything you want to keep and locate the corresponding folder:

| Platform | Settings                                            | Application data                                       |
| -------- | --------------------------------------------------- | ------------------------------------------------------ |
| Windows  | `%APPDATA%\Lineloft`                                | `%LOCALAPPDATA%\Lineloft`                              |
| macOS    | `~/.config/lineloft`                                | `~/Library/Application Support/Lineloft`               |
| Linux    | `$XDG_CONFIG_HOME/lineloft` or `~/.config/lineloft` | `$XDG_DATA_HOME/lineloft` or `~/.local/share/lineloft` |

Projects store their settings, tasks and debug configurations in their own `.lineloft` directories.
