//! Terminal palette: the 16 ANSI colors, the 256-color cube and grays, and
//! the default foreground, background, cursor and selection colors.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color as TermColor, NamedColor, Rgb};
use godot::builtin::Color;

pub struct Palette {
    pub ansi: [Color; 16],
    pub foreground: Color,
    pub background: Color,
    pub cursor: Color,
    pub selection: Color,
    pub link: Color,
}

pub fn hex(v: u32) -> Color {
    Color::from_rgb(
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    )
}

fn from_rgb(rgb: Rgb) -> Color {
    Color::from_rgb(rgb.r as f32 / 255.0, rgb.g as f32 / 255.0, rgb.b as f32 / 255.0)
}

pub fn to_rgb(c: Color) -> Rgb {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgb { r: b(c.r), g: b(c.g), b: b(c.b) }
}

pub fn dim(c: Color) -> Color {
    Color::from_rgba(c.r * 0.66, c.g * 0.66, c.b * 0.66, c.a)
}

impl Default for Palette {
    fn default() -> Self {
        // VS Code's dark terminal palette: readable on dark editor themes.
        let ansi = [
            0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, //
            0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
        ]
        .map(hex);
        Self {
            ansi,
            foreground: hex(0xcccccc),
            background: hex(0x1e1e1e),
            cursor: hex(0xcccccc),
            selection: Color::from_rgba(0.25, 0.45, 0.8, 0.55),
            link: hex(0x3b8eea),
        }
    }
}

impl Palette {
    /// One of the 256 indexed colors, without terminal overrides.
    pub fn indexed(&self, i: usize) -> Color {
        match i {
            0..=15 => self.ansi[i],
            16..=231 => {
                const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
                let i = i - 16;
                from_rgb(Rgb { r: LEVELS[i / 36], g: LEVELS[(i / 6) % 6], b: LEVELS[i % 6] })
            }
            _ => {
                let v = (8 + 10 * (i.min(255) - 232)) as u8;
                from_rgb(Rgb { r: v, g: v, b: v })
            }
        }
    }

    /// The color for an index of alacritty's color table (0..269), with
    /// OSC 4/10/11/12 overrides from the program applied.
    pub fn by_index(&self, idx: usize, colors: &Colors) -> Color {
        if let Some(rgb) = colors[idx] {
            return from_rgb(rgb);
        }
        match idx {
            0..=255 => self.indexed(idx),
            256 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            259..=266 => dim(self.ansi[idx - 259]),
            267 => self.foreground,
            268 => dim(self.foreground),
            _ => self.foreground,
        }
    }

    pub fn resolve(&self, color: TermColor, colors: &Colors) -> Color {
        match color {
            TermColor::Spec(rgb) => from_rgb(rgb),
            TermColor::Indexed(i) => self.by_index(i as usize, colors),
            TermColor::Named(n) => self.by_index(n as usize, colors),
        }
    }

    /// Foreground for text with the DIM attribute.
    pub fn resolve_dim(&self, color: TermColor, colors: &Colors) -> Color {
        match color {
            TermColor::Named(n) if (n as usize) < 8 || n == NamedColor::Foreground => {
                self.by_index(n.to_dim() as usize, colors)
            }
            other => dim(self.resolve(other, colors)),
        }
    }
}
