//! Editor Terminal: a real terminal (PTY + VT emulator) as a Godot Control.
//!
//! The emulation is alacritty_terminal (parser, grid, scrollback, selection,
//! PTY with ConPTY on Windows). This crate adds the Godot side: drawing the
//! grid, keyboard and mouse input, and signals for the GDScript editor plugin.

use godot::prelude::*;

mod colors;
mod keys;
mod view;

struct EditorTerminalExtension;

#[gdextension]
unsafe impl ExtensionLibrary for EditorTerminalExtension {}
