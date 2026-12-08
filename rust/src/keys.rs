//! Godot key events to the bytes an xterm-compatible terminal sends.

use alacritty_terminal::term::TermMode;
use godot::global::Key;
use godot::obj::EngineEnum;

#[derive(Clone, Copy, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

impl Mods {
    /// xterm's modifier parameter: 1 + shift + 2*alt + 4*ctrl.
    fn param(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
}

fn csi_letter(letter: char, mods: Mods, app: bool) -> Vec<u8> {
    let m = mods.param();
    if m > 1 {
        format!("\x1b[1;{m}{letter}").into_bytes()
    } else if app {
        format!("\x1bO{letter}").into_bytes()
    } else {
        format!("\x1b[{letter}").into_bytes()
    }
}

fn csi_tilde(n: u8, mods: Mods) -> Vec<u8> {
    let m = mods.param();
    if m > 1 { format!("\x1b[{n};{m}~").into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
}

fn with_alt(mut bytes: Vec<u8>, alt: bool) -> Vec<u8> {
    if alt {
        bytes.insert(0, 0x1b);
    }
    bytes
}

/// The control character for Ctrl+key, if the key has one.
fn ctrl_char(key: Key) -> Option<u8> {
    let k = key.ord();
    match key {
        _ if (Key::A.ord()..=Key::Z.ord()).contains(&k) => Some((k - Key::A.ord()) as u8 + 1),
        Key::SPACE | Key::AT | Key::KEY_2 => Some(0),
        Key::BRACKETLEFT | Key::KEY_3 => Some(0x1b),
        Key::BACKSLASH | Key::KEY_4 => Some(0x1c),
        Key::BRACKETRIGHT | Key::KEY_5 => Some(0x1d),
        Key::ASCIICIRCUM | Key::KEY_6 => Some(0x1e),
        Key::UNDERSCORE | Key::MINUS | Key::SLASH | Key::KEY_7 => Some(0x1f),
        Key::KEY_8 => Some(0x7f),
        _ => None,
    }
}

/// Bytes for a pressed key, or None when the key sends nothing.
pub fn encode(key: Key, unicode: u32, mods: Mods, mode: TermMode) -> Option<Vec<u8>> {
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    let bytes = match key {
        Key::UP => csi_letter('A', mods, app_cursor),
        Key::DOWN => csi_letter('B', mods, app_cursor),
        Key::RIGHT => csi_letter('C', mods, app_cursor),
        Key::LEFT => csi_letter('D', mods, app_cursor),
        Key::HOME => csi_letter('H', mods, app_cursor),
        Key::END => csi_letter('F', mods, app_cursor),
        Key::INSERT => csi_tilde(2, mods),
        Key::DELETE => csi_tilde(3, mods),
        Key::PAGEUP => csi_tilde(5, mods),
        Key::PAGEDOWN => csi_tilde(6, mods),
        Key::F1 => csi_letter('P', mods, true),
        Key::F2 => csi_letter('Q', mods, true),
        Key::F3 => csi_letter('R', mods, true),
        Key::F4 => csi_letter('S', mods, true),
        Key::F5 => csi_tilde(15, mods),
        Key::F6 => csi_tilde(17, mods),
        Key::F7 => csi_tilde(18, mods),
        Key::F8 => csi_tilde(19, mods),
        Key::F9 => csi_tilde(20, mods),
        Key::F10 => csi_tilde(21, mods),
        Key::F11 => csi_tilde(23, mods),
        Key::F12 => csi_tilde(24, mods),
        Key::ENTER | Key::KP_ENTER => {
            // Shift+Enter and Alt+Enter send ESC CR: programs such as
            // Claude Code read it as "new line" instead of "submit".
            let cr: &[u8] = if mode.contains(TermMode::LINE_FEED_NEW_LINE) { b"\r\n" } else { b"\r" };
            with_alt(cr.to_vec(), mods.alt || mods.shift)
        }
        Key::TAB if mods.shift => b"\x1b[Z".to_vec(),
        Key::TAB => with_alt(b"\t".to_vec(), mods.alt),
        Key::BACKSPACE if mods.ctrl => with_alt(vec![0x08], mods.alt),
        Key::BACKSPACE => with_alt(vec![0x7f], mods.alt),
        Key::ESCAPE => vec![0x1b],
        _ => {
            // AltGr arrives as Ctrl+Alt with a printable character: type it.
            let printable = unicode >= 0x20 && unicode != 0x7f;
            if mods.ctrl && !(mods.alt && printable) {
                with_alt(vec![ctrl_char(key)?], mods.alt)
            } else if printable {
                let c = char::from_u32(unicode)?;
                let mut buf = [0u8; 4];
                let text = c.encode_utf8(&mut buf).as_bytes().to_vec();
                with_alt(text, mods.alt && !mods.ctrl)
            } else {
                return None;
            }
        }
    };
    Some(bytes)
}
