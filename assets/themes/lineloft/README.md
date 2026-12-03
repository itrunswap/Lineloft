# Lineloft workbench themes

The bundled themes are original adaptations for Lineloft's GPUI controls and
Tree-sitter captures. They do not include JetBrains UI code, icons or fonts from
an installed IDE.

| Theme | Appearance | Intended style |
| --- | --- | --- |
| Lineloft Islands Dark | Dark | Separated surfaces, restrained blue focus, Fleet-inspired syntax |
| Lineloft Islands Light | Light | White surfaces with a light gray window background |
| IDEA Dark | Dark | Neutral charcoal surfaces and warm keywords |
| IDEA Light | Light | White editor, blue keywords and green strings |
| Darcula | Dark | Lower-contrast gray surfaces and the familiar muted palette |

Theme colors and workbench layout are independent: switching themes does not
switch between Classic and Fleet layouts. Syntax colors depend on the captures
provided by each language. Semantic token providers can supply additional detail;
these themes do not enable or start language services.

## Settings

In **Settings → Appearance → Theme**, choose a static theme, or choose separate
Light and Dark themes in Dynamic mode. The two appearance-specific pickers only
list matching themes. Existing `Lineloft Dark` / `Lineloft Light` settings resolve
to the corresponding Islands theme without rewriting the user's file. Overrides
under either old name remain supported; overrides under the new name take
precedence. A user theme explicitly registered under an old name takes priority
over the compatibility alias.

In the Fleet layout, the theme picker lists the current theme first. **Follow
System** uses your configured light and dark pair. If you start from a static
theme, it keeps that theme for its appearance and uses the default for the other.
Click **Follow System** again to keep the current appearance and retain both choices.
The Terminal and Run console font controls show which font they inherit.

In **Settings → Appearance → Interface Font**, **Font Size** controls primary
Fleet text in logical pixels (default **13**, before display scaling and UI zoom).
Secondary captions use a smaller size. Fleet's **Advanced Spacing → Spacing Scale**
adjusts rem-based spacing. Classic's **Font Size** sets the Classic UI scale. The Fleet defaults use bundled Inter
Variable Text for the UI and JetBrains Mono 13 with a 1.7 line height for code.
Explicit user font-family, size and line-height choices take precedence; Classic
defaults are unchanged. Editor, console and terminal fonts remain separately
configurable.

## Interaction colors

- `tab.active_background` / `tab.active_border`: selected tab without pane focus.
- `tab.focused_background` / `tab.focused_border`: selected tab with pane focus.
- `tab.active_foreground` / `tab.inactive_foreground`: selected/unselected text.
- `editor.active_line.background`: current line without editor focus.
- `editor.focused_line.background`: current line with editor focus.
- `players[0].selection`: local selection with editor focus.
- `editor.inactive_selection.background`: selection without editor focus.

An unfocused application window uses the inactive state. Themes that omit the
new editor focus colors retain the existing current-line and faded-selection
behavior. File-tree Git colors remain independent of selection and focus.

Visual references: [Fleet Islands UI](https://blog.jetbrains.com/fleet/2024/12/introducing-fleets-new-islands-ui/),
[IntelliJ UI themes](https://www.jetbrains.com/help/idea/user-interface-themes.html),
[IntelliJ color schemes](https://www.jetbrains.com/help/idea/configuring-colors-and-fonts.html).
