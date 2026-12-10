# Changelog

## Unreleased

- LICENSE and README now ship inside `addons/editor_terminal/`, so the
  downloaded zip has nothing at its root besides `addons/`.

## 0.1.0

- Terminal dock (bottom panel by default; movable on Godot 4.6+), Ctrl+` to toggle.
- Several terminals in tabs, in any installed shell; default shell and startup command.
- Full VT emulation (alacritty_terminal): 256 colors and truecolor, bold, italic,
  underline styles, mouse reporting, bracketed paste, alternate screen, scrollback.
- Ctrl+click links: res:// and project paths open in the editor at the line; URLs
  open in the browser; OSC 8 hyperlinks.
- Matches the script editor's font and colors.
