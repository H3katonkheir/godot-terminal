# Godot Editor Terminal

A real terminal inside the Godot editor: a **Terminal** dock, next to Output,
running your shell in the project folder.

![The Terminal dock in the Godot editor](docs/screenshot-editor.png)

- Real terminal emulation, from [alacritty_terminal](https://crates.io/crates/alacritty_terminal)
  (Alacritty's emulator), with ConPTY on Windows and a PTY on macOS and
  Linux. Full-screen programs work: Claude Code, vim, htop, lazygit, ...
- 256 colors and truecolor, bold, italic, underline styles, mouse reporting,
  bracketed paste, scrollback, OSC 8 hyperlinks, OSC 52 copy.
- **Ctrl+click** (Cmd+click on macOS) a path such as
  `res://player/player.gd:42` or `scenes/main.tscn` to open it in the editor,
  scripts at that line. Godot errors and stack traces are clickable. Web links
  open in the browser. Hold Ctrl to see links underlined.
- Several terminals at once, each in its own tab, in any installed shell
  (PowerShell, Command Prompt, Git Bash, WSL, ...; `$SHELL` and `/etc/shells`
  on macOS and Linux).
- Optional startup command (for example `claude`), set per user.
- Uses the script editor's font and colors, so it matches your theme.
- Editor-only: the native library has only editor entries in its
  `.gdextension`, so it is never part of an exported game.

## Install

1. Get the addon, one of:
   - **AssetLib / Asset Store** in the editor: search for *Editor Terminal*.
   - The `editor-terminal.zip` from the
     [latest release](https://github.com/H3katonkheir/godot-terminal/releases/latest):
     copy its `addons/editor_terminal` into your project's `addons` folder.
2. **Project > Project Settings > Plugins**: enable **Editor Terminal**.
3. Open the **Terminal** tab in the bottom panel, or press **Ctrl+`**.

Requires Godot 4.4 or later. On Godot 4.6+ the Terminal is a dock you can move
to any slot or float; on older versions it is a bottom-panel tab.

Libraries are included for Windows x86_64, Linux x86_64/arm64 and macOS
(arm64, x86_64). Tested on Windows x86_64 with Godot 4.7; the macOS and Linux
builds come from CI and are untested.

## Using it

| Action | Keys |
|---|---|
| Show or hide the Terminal | Ctrl+` |
| Copy | Ctrl+Shift+C, or Ctrl+C with a selection |
| Paste | Ctrl+V, Ctrl+Shift+V, Shift+Insert, middle click |
| New line in Claude Code (and other programs reading ESC CR) | Shift+Enter |
| Scroll the scrollback | Mouse wheel, Shift+PageUp / Shift+PageDown |
| Select a word / line | Double / triple click; Shift+click extends |
| Select in programs that capture the mouse | Shift+drag |
| Open a link | Ctrl+click |

Keys go to the terminal while it has focus, so editor shortcuts such as
Ctrl+S do not fire there. Click elsewhere in the editor to use them.

- **+** (top right) opens a terminal with the default shell. The arrow next
  to it opens one with any installed shell, sets the **Default Shell**, toggles
  **Show Program Titles**, and opens **Terminal Settings...** (the startup
  command).
- Right-click inside a terminal: Copy, Paste, Select All, Clear Scrollback,
  New, Restart, Close. Right-click a tab: Restart, Close.
- A terminal's tab closes when its shell exits normally. When it exits with
  an error the tab stays, so you can read the output: press Enter to restart
  it or Esc to close it.
- A tab shows the title its program sets (Claude Code's, for example), or the
  shell name. Hover a tab to see both.

## Settings

Per user, for all projects, in **Editor > Editor Settings > Terminal**:

| Setting | Meaning |
|---|---|
| `startup_command` | Runs inside the shell of the first terminal (one opened when no other is open); the shell stays open after it exits. Empty: a plain shell. |
| `default_shell` | `powershell`, `pwsh`, `cmd`, `git-bash`, `wsl`, a shell path on macOS and Linux, or `custom`. Empty: PowerShell on Windows, `$SHELL` elsewhere. |
| `custom_shell` | Any other shell, as a command line, e.g. `"C:/msys64/usr/bin/zsh.exe" -l`. Listed in the shell menu as Custom. |
| `show_program_titles` | Name tabs after the program's title (on) or the shell (off). |
| `font_size` | 0 uses the script editor's font size. |
| `scrollback_lines` | Lines of history per terminal. |

Font and colors come from **Text Editor > Theme** and the editor's code font.

## Building

Needs Rust 1.94 or later.

```powershell
tools/build.ps1          # release build, copied into addons/editor_terminal/bin
tools/build.ps1 -Debug
```

Close the editor before rebuilding on Windows: it locks the loaded library.

### Tests

The repository root is a Godot project for development.

```powershell
godot --headless --path . --script res://tests/smoke_test.gd   # native view: start, output, input, exit codes
godot --path . --script res://tests/render_test.gd -- out.png  # screenshot of styled output
$env:EDITOR_TERMINAL_PROBE = "$PWD"; godot --editor --path .   # drives the real dock, Ctrl+clicks a link
```

## How it works

`rust/` is a GDExtension (godot-rust) with one class, `TerminalView`, a
`Control` that runs a program in a pseudo terminal, draws its grid and turns
keys and mouse events into terminal input. `addons/editor_terminal/*.gd` is
the editor plugin: the dock, tabs, shell detection, settings and links.

## Security

An editor plugin runs with full access to your machine, like any program you
start, and this one starts shells. Read the plugin's GDScript and Rust before
installing it. OSC 52 clipboard *reads* are refused; programs can only copy.

## License

MIT, see [LICENSE](LICENSE). Dependencies keep their own licenses (Apache-2.0
for alacritty_terminal, MPL-2.0 for godot-rust).
