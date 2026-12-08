//! TerminalView: a Control that runs a program in a pseudo terminal and
//! draws its screen.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use alacritty_terminal::event::{Event as TermEvent, EventListener, OnResize, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::term::{Config, Osc52, TermMode};
use alacritty_terminal::vte::ansi::{CursorShape, Processor, StdSyncHandler};
use alacritty_terminal::{Term, tty};
use polling::{Event as PollEvent, PollMode, Poller};
use godot::classes::control::{CursorShape as MouseShape, FocusMode};
use godot::classes::notify::ControlNotification;
use godot::classes::{
    Control, DisplayServer, Font, IControl, InputEvent, InputEventKey, InputEventMouseButton,
    InputEventMouseMotion, Time,
};
use godot::global::{Key, MouseButton};
use godot::prelude::*;

use crate::colors::{Palette, to_rgb};
use crate::keys::{self, Mods};

#[derive(Clone)]
struct Proxy(mpsc::Sender<TermEvent>);

impl EventListener for Proxy {
    fn send_event(&self, event: TermEvent) {
        let _ = self.0.send(event);
    }
}

#[derive(Clone, Copy)]
struct Size {
    columns: usize,
    lines: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.columns
    }
}

/// The PTY, with one change: on Windows, a child exit is reported a moment
/// late. ConPTY delivers a process's last output asynchronously, and the
/// event loop reads the PTY only once after the exit, so output of programs
/// that exit at once (an error message, say) was lost.
struct Pty(tty::Pty);

impl tty::EventedReadWrite for Pty {
    type Reader = <tty::Pty as tty::EventedReadWrite>::Reader;
    type Writer = <tty::Pty as tty::EventedReadWrite>::Writer;

    unsafe fn register(&mut self, poll: &Arc<Poller>, event: PollEvent, mode: PollMode) -> std::io::Result<()> {
        unsafe { self.0.register(poll, event, mode) }
    }
    fn reregister(&mut self, poll: &Arc<Poller>, event: PollEvent, mode: PollMode) -> std::io::Result<()> {
        self.0.reregister(poll, event, mode)
    }
    fn deregister(&mut self, poll: &Arc<Poller>) -> std::io::Result<()> {
        self.0.deregister(poll)
    }
    fn reader(&mut self) -> &mut Self::Reader {
        self.0.reader()
    }
    fn writer(&mut self) -> &mut Self::Writer {
        self.0.writer()
    }
}

impl tty::EventedPty for Pty {
    fn next_child_event(&mut self) -> Option<tty::ChildEvent> {
        let event = self.0.next_child_event();
        if cfg!(target_os = "windows") && event.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        event
    }
}

impl OnResize for Pty {
    fn on_resize(&mut self, size: WindowSize) {
        self.0.on_resize(size);
    }
}

struct Session {
    term: Arc<FairMutex<Term<Proxy>>>,
    sender: EventLoopSender,
    events: mpsc::Receiver<TermEvent>,
    exit_code: i64,
    running: bool,
}

impl Session {
    fn write(&self, bytes: Vec<u8>) {
        if self.running && !bytes.is_empty() {
            let _ = self.sender.send(Msg::Input(Cow::Owned(bytes)));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The event loop thread exits and drops the PTY, which ends the child
        // (ConPTY closes its console; on Unix the child gets SIGHUP).
        let _ = self.sender.send(Msg::Shutdown);
    }
}

struct TextRun {
    pos: Vector2,
    text: String,
    color: Color,
    style: usize,
}

struct Deco {
    from: Vector2,
    to: Vector2,
    color: Color,
    kind: Flags,
}

/// A terminal: runs a program in a pseudo terminal and shows its screen.
///
/// Call the font and color setters, then `start`. Keys go to the program
/// while the control has focus; Ctrl+Shift+C / Ctrl+C with a selection
/// copies, Ctrl+V / Ctrl+Shift+V / Shift+Insert paste.
#[derive(GodotClass)]
#[class(base=Control, tool)]
pub struct TerminalView {
    base: Base<Control>,
    session: Option<Session>,
    palette: Palette,
    /// Regular, bold, italic, bold italic.
    fonts: [Option<Gd<Font>>; 4],
    font_size: i32,
    cell: Vector2,
    ascent: f32,
    columns: usize,
    lines: usize,
    scrollback: usize,
    title: String,
    last_error: String,
    link_regex: Option<RegexSearch>,
    hovered_link: Option<(Point, Point)>,
    mouse_pos: Vector2,
    selecting: bool,
    swallow_mouse: bool,
    reported_button: Option<u8>,
    last_report: Option<Point>,
    click_count: u32,
    last_click_ms: u64,
    last_click_point: Option<Point>,
    last_scroll_state: (usize, usize),
    wheel_accum: f32,
    dirty: bool,
}

const PADDING: f32 = 4.0;

#[godot_api]
impl IControl for TerminalView {
    fn init(base: Base<Control>) -> Self {
        Self {
            base,
            session: None,
            palette: Palette::default(),
            fonts: [None, None, None, None],
            font_size: 14,
            cell: Vector2::new(8.0, 16.0),
            ascent: 12.0,
            columns: 80,
            lines: 24,
            scrollback: 10_000,
            title: String::new(),
            last_error: String::new(),
            link_regex: None,
            hovered_link: None,
            mouse_pos: Vector2::ZERO,
            selecting: false,
            swallow_mouse: false,
            reported_button: None,
            last_report: None,
            click_count: 0,
            last_click_ms: 0,
            last_click_point: None,
            last_scroll_state: (0, 0),
            wheel_accum: 0.0,
            dirty: true,
        }
    }

    fn ready(&mut self) {
        let mut base = self.base_mut();
        base.set_focus_mode(FocusMode::ALL);
        base.set_clip_contents(true);
        base.set_default_cursor_shape(MouseShape::IBEAM);
        base.set_process(true);
        drop(base);
        self.update_metrics();
    }

    fn on_notification(&mut self, what: ControlNotification) {
        match what {
            ControlNotification::RESIZED | ControlNotification::THEME_CHANGED => self.update_metrics(),
            ControlNotification::FOCUS_ENTER => self.set_focused(true),
            ControlNotification::FOCUS_EXIT => self.set_focused(false),
            ControlNotification::MOUSE_EXIT => self.set_hovered_link(None),
            _ => {}
        }
    }

    fn process(&mut self, _delta: f64) {
        self.pump_events();
        let state = self.scroll_state();
        if state != self.last_scroll_state {
            self.last_scroll_state = state;
            self.emit_deferred("scroll_changed", &[]);
        }
        if self.dirty {
            self.dirty = false;
            self.base_mut().queue_redraw();
        }
    }

    fn draw(&mut self) {
        self.draw_screen();
    }

    fn gui_input(&mut self, event: Gd<InputEvent>) {
        let event = match event.try_cast::<InputEventKey>() {
            Ok(key) => return self.key_input(key),
            Err(e) => e,
        };
        let event = match event.try_cast::<InputEventMouseButton>() {
            Ok(mb) => return self.mouse_button(mb),
            Err(e) => e,
        };
        if let Ok(mm) = event.try_cast::<InputEventMouseMotion>() {
            self.mouse_motion(mm);
        }
    }
}

#[godot_api]
impl TerminalView {
    /// The program set a title (OSC 0/2); empty when it reset it.
    #[signal]
    fn title_changed(title: GString);
    /// The program exited.
    #[signal]
    fn exited(exit_code: i64);
    #[signal]
    fn bell();
    /// Ctrl+click on a link: an OSC 8 hyperlink (is_uri true) or text that
    /// matches the link pattern.
    #[signal]
    fn link_activated(text: GString, is_uri: bool);
    /// Right click outside mouse-reporting programs (or Shift+right click).
    #[signal]
    fn context_menu_requested(position: Vector2);
    /// Scrollback size or scroll position changed.
    #[signal]
    fn scroll_changed();

    /// Starts `program` with `args` in `cwd`. Extra `env` entries are added
    /// to the editor's environment. Stops a running program first. Returns
    /// false on failure; see `get_last_error`.
    #[func]
    fn start(&mut self, program: GString, args: PackedStringArray, cwd: GString, env: VarDictionary) -> bool {
        self.session = None;
        self.title.clear();
        self.update_metrics();

        let mut env_map = HashMap::new();
        env_map.insert("TERM".to_owned(), "xterm-256color".to_owned());
        env_map.insert("COLORTERM".to_owned(), "truecolor".to_owned());
        env_map.insert("TERM_PROGRAM".to_owned(), "godot-editor-terminal".to_owned());
        for (k, v) in env.iter_shared() {
            env_map.insert(k.to_string(), v.to_string());
        }
        let cwd = cwd.to_string();
        let options = tty::Options {
            shell: Some(tty::Shell::new(
                program.to_string(),
                args.as_slice().iter().map(|a| a.to_string()).collect(),
            )),
            working_directory: (!cwd.is_empty()).then(|| PathBuf::from(cwd)),
            drain_on_exit: true,
            env: env_map,
            #[cfg(target_os = "windows")]
            escape_args: true,
        };

        let pty = match tty::new(&options, self.window_size(), 0) {
            Ok(pty) => pty,
            Err(e) => {
                self.last_error = format!("Could not start {program}: {e}");
                return false;
            }
        };
        let (tx, rx) = mpsc::channel();
        let proxy = Proxy(tx);
        let config = Config {
            scrolling_history: self.scrollback,
            osc52: Osc52::OnlyCopy,
            ..Config::default()
        };
        let size = Size { columns: self.columns, lines: self.lines };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        term.lock().is_focused = self.base().has_focus();
        let event_loop = match EventLoop::new(term.clone(), proxy, Pty(pty), true, false) {
            Ok(l) => l,
            Err(e) => {
                self.last_error = format!("Could not start the terminal: {e}");
                return false;
            }
        };
        let sender = event_loop.channel();
        event_loop.spawn();
        self.session = Some(Session { term, sender, events: rx, exit_code: 0, running: true });
        self.last_error.clear();
        self.dirty = true;
        true
    }

    /// Ends the program, if one is running.
    #[func]
    fn stop(&mut self) {
        self.session = None;
        self.dirty = true;
    }

    #[func]
    fn is_running(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.running)
    }

    #[func]
    fn get_last_error(&self) -> GString {
        GString::from(&self.last_error)
    }

    #[func]
    fn get_title(&self) -> GString {
        GString::from(&self.title)
    }

    /// Sends text to the program as if typed.
    #[func]
    fn write(&mut self, text: GString) {
        if let Some(s) = &self.session {
            s.write(text.to_string().into_bytes());
        }
    }

    /// Shows text (with escape sequences) on the screen, as if the program
    /// printed it. For status lines such as "process exited".
    #[func]
    fn feed(&mut self, text: GString) {
        if let Some(s) = &self.session {
            let mut term = s.term.lock();
            let mut parser: Processor<StdSyncHandler> = Processor::new();
            parser.advance(&mut *term, text.to_string().as_bytes());
        }
        self.dirty = true;
    }

    /// Pastes text: bracketed when the program asked for it.
    #[func]
    fn paste(&mut self, text: GString) {
        let Some(s) = &self.session else { return };
        let text = text.to_string().replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = s.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let bytes = if bracketed {
            format!("\x1b[200~{}\x1b[201~", text.replace('\x1b', "")).into_bytes()
        } else {
            text.into_bytes()
        };
        s.write(bytes);
        self.scroll_to_bottom();
    }

    #[func]
    fn has_selection(&self) -> bool {
        self.session.as_ref().is_some_and(|s| s.term.lock().selection.as_ref().is_some_and(|sel| !sel.is_empty()))
    }

    #[func]
    fn get_selected_text(&self) -> GString {
        let text = self.session.as_ref().and_then(|s| s.term.lock().selection_to_string());
        GString::from(&text.unwrap_or_default())
    }

    /// Copies the selection to the clipboard. Returns false when nothing is selected.
    #[func]
    fn copy_selection(&mut self) -> bool {
        let text = self.get_selected_text();
        if text.is_empty() {
            return false;
        }
        DisplayServer::singleton().clipboard_set(&text);
        true
    }

    #[func]
    fn paste_clipboard(&mut self) {
        let text = DisplayServer::singleton().clipboard_get();
        self.paste(text);
    }

    #[func]
    fn select_all(&mut self) {
        if let Some(s) = &self.session {
            let mut term = s.term.lock();
            let top = term.grid().topmost_line();
            let bottom = term.grid().bottommost_line();
            let last = term.grid().last_column();
            let mut sel = Selection::new(SelectionType::Simple, Point::new(top, Column(0)), Side::Left);
            sel.update(Point::new(bottom, last), Side::Right);
            term.selection = Some(sel);
        }
        self.dirty = true;
    }

    #[func]
    fn clear_selection(&mut self) {
        if let Some(s) = &self.session {
            s.term.lock().selection = None;
        }
        self.dirty = true;
    }

    /// Drops the scrollback history.
    #[func]
    fn clear_scrollback(&mut self) {
        if let Some(s) = &self.session {
            let mut term = s.term.lock();
            term.selection = None;
            term.grid_mut().clear_history();
        }
        self.dirty = true;
    }

    /// Lines of scrollback above the screen.
    #[func]
    fn get_history_size(&self) -> i64 {
        self.scroll_state().0 as i64
    }

    /// How many lines the view is scrolled up into the scrollback.
    #[func]
    fn get_display_offset(&self) -> i64 {
        self.scroll_state().1 as i64
    }

    #[func]
    fn set_display_offset(&mut self, offset: i64) {
        if let Some(s) = &self.session {
            let mut term = s.term.lock();
            let current = term.grid().display_offset() as i64;
            term.scroll_display(Scroll::Delta((offset - current) as i32));
        }
        self.dirty = true;
    }

    #[func]
    fn scroll_to_bottom(&mut self) {
        if let Some(s) = &self.session {
            s.term.lock().scroll_display(Scroll::Bottom);
        }
        self.dirty = true;
    }

    /// The text on the screen (not the scrollback), one line per row.
    #[func]
    fn get_screen_text(&self) -> GString {
        let Some(s) = &self.session else { return GString::new() };
        let term = s.term.lock();
        let grid = term.grid();
        let last = Point::new(Line(grid.screen_lines() as i32 - 1), grid.last_column());
        GString::from(&term.bounds_to_string(Point::new(Line(0), Column(0)), last))
    }

    #[func]
    fn get_columns(&self) -> i64 {
        self.columns as i64
    }

    #[func]
    fn get_rows(&self) -> i64 {
        self.lines as i64
    }

    #[func]
    fn get_cell_size(&self) -> Vector2 {
        self.cell
    }

    /// Fonts for regular, bold, italic and bold italic text. Null entries
    /// fall back to `regular`, and a null `regular` to the theme font.
    #[func]
    fn set_fonts(&mut self, regular: Option<Gd<Font>>, bold: Option<Gd<Font>>, italic: Option<Gd<Font>>, bold_italic: Option<Gd<Font>>) {
        self.fonts = [regular, bold, italic, bold_italic];
        self.update_metrics();
    }

    #[func]
    fn set_font_size(&mut self, size: i32) {
        self.font_size = size.clamp(6, 96);
        self.update_metrics();
    }

    #[func]
    fn get_font_size(&self) -> i32 {
        self.font_size
    }

    /// Default foreground, background, cursor and selection colors, the link
    /// underline color, and the 16 ANSI colors (an empty array keeps them).
    #[func]
    fn set_colors(&mut self, foreground: Color, background: Color, cursor: Color, selection: Color, link: Color, ansi: PackedColorArray) {
        self.palette.foreground = foreground;
        self.palette.background = background;
        self.palette.cursor = cursor;
        self.palette.selection = selection;
        self.palette.link = link;
        for (i, c) in ansi.as_slice().iter().take(16).enumerate() {
            self.palette.ansi[i] = *c;
        }
        self.dirty = true;
    }

    /// Lines of scrollback kept; applies to terminals started afterwards.
    #[func]
    fn set_scrollback_lines(&mut self, lines: i64) {
        self.scrollback = lines.clamp(0, 1_000_000) as usize;
    }

    /// Regex for Ctrl+click links in plain text (regex-automata syntax, no
    /// look-around). Returns false when the pattern does not compile.
    #[func]
    fn set_link_pattern(&mut self, pattern: GString) -> bool {
        let pattern = pattern.to_string();
        if pattern.is_empty() {
            self.link_regex = None;
            return true;
        }
        match RegexSearch::new(&pattern) {
            Ok(regex) => {
                self.link_regex = Some(regex);
                true
            }
            Err(e) => {
                self.last_error = format!("Invalid link pattern: {e}");
                false
            }
        }
    }
}

impl TerminalView {
    fn emit_deferred(&mut self, signal: &str, args: &[Variant]) {
        let mut all = vec![signal.to_variant()];
        all.extend_from_slice(args);
        self.base_mut().call_deferred("emit_signal", &all);
    }

    fn font(&self, style: usize) -> Option<Gd<Font>> {
        self.fonts[style]
            .clone()
            .or_else(|| self.fonts[0].clone())
            .or_else(|| self.base().get_theme_default_font())
    }

    fn window_size(&self) -> WindowSize {
        WindowSize {
            num_lines: self.lines as u16,
            num_cols: self.columns as u16,
            cell_width: self.cell.x as u16,
            cell_height: self.cell.y as u16,
        }
    }

    fn scroll_state(&self) -> (usize, usize) {
        match &self.session {
            Some(s) => {
                let term = s.term.lock();
                (term.grid().history_size(), term.grid().display_offset())
            }
            None => (0, 0),
        }
    }

    /// Recomputes the cell size and the grid size; resizes the PTY on change.
    fn update_metrics(&mut self) {
        if let Some(font) = self.font(0) {
            let size = self.font_size;
            let w = font.get_char_size('M' as u32, size).x;
            let h = font.get_height_ex().font_size(size).done();
            self.cell = Vector2::new(w.max(1.0), h.ceil().max(1.0));
            self.ascent = font.get_ascent_ex().font_size(size).done();
        }
        let area = self.base().get_size() - Vector2::new(PADDING * 2.0, PADDING * 2.0);
        let columns = ((area.x / self.cell.x).floor() as usize).max(2);
        let lines = ((area.y / self.cell.y).floor() as usize).max(1);
        if (columns, lines) != (self.columns, self.lines) {
            self.columns = columns;
            self.lines = lines;
            let ws = self.window_size();
            if let Some(s) = &self.session {
                s.term.lock().resize(Size { columns, lines });
                let _ = s.sender.send(Msg::Resize(ws));
            }
        }
        self.dirty = true;
    }

    fn set_focused(&mut self, focused: bool) {
        if let Some(s) = &self.session {
            let report = {
                let mut term = s.term.lock();
                term.is_focused = focused;
                term.mode().contains(TermMode::FOCUS_IN_OUT)
            };
            if report {
                s.write(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
            }
        }
        self.dirty = true;
    }

    fn pump_events(&mut self) {
        let Some(s) = &mut self.session else { return };
        let events: Vec<TermEvent> = s.events.try_iter().collect();
        let mut signals: Vec<(&str, Vec<Variant>)> = Vec::new();
        for event in events {
            match event {
                TermEvent::Wakeup | TermEvent::MouseCursorDirty | TermEvent::CursorBlinkingChange => {
                    self.dirty = true
                }
                TermEvent::Title(title) => {
                    signals.push(("title_changed", vec![title.to_variant()]));
                    self.title = title;
                }
                TermEvent::ResetTitle => {
                    self.title.clear();
                    signals.push(("title_changed", vec!["".to_variant()]));
                }
                TermEvent::ClipboardStore(_, text) => DisplayServer::singleton().clipboard_set(&text),
                TermEvent::ClipboardLoad(..) => {}
                TermEvent::ColorRequest(index, format) => {
                    let color = {
                        let term = s.term.lock();
                        self.palette.by_index(index, term.colors())
                    };
                    s.write(format(to_rgb(color)).into_bytes());
                }
                TermEvent::PtyWrite(text) => s.write(text.into_bytes()),
                TermEvent::TextAreaSizeRequest(format) => {
                    let ws = WindowSize {
                        num_lines: self.lines as u16,
                        num_cols: self.columns as u16,
                        cell_width: self.cell.x as u16,
                        cell_height: self.cell.y as u16,
                    };
                    s.write(format(ws).into_bytes());
                }
                TermEvent::Bell => signals.push(("bell", vec![])),
                TermEvent::ChildExit(status) => s.exit_code = status.code().unwrap_or(-1) as i64,
                TermEvent::Exit => {
                    if s.running {
                        s.running = false;
                        signals.push(("exited", vec![s.exit_code.to_variant()]));
                    }
                    self.dirty = true;
                }
            }
        }
        for (name, args) in signals {
            self.emit_deferred(name, &args);
        }
    }

    // region drawing

    fn draw_screen(&mut self) {
        let size = self.base().get_size();
        let bg_default = self.palette.background;
        let cell = self.cell;
        let origin = Vector2::new(PADDING, PADDING);
        let mut rects: Vec<(Rect2, Color)> = vec![(Rect2::new(Vector2::ZERO, size), bg_default)];
        let mut runs: Vec<TextRun> = Vec::new();
        let mut decos: Vec<Deco> = Vec::new();
        let mut cursor_draw: Option<(Rect2, CursorShape, Color)> = None;
        let focused = self.base().has_focus();

        if let Some(s) = &self.session {
            let term = s.term.lock();
            let content = term.renderable_content();
            let offset = content.display_offset as i32;
            let colors = content.colors;
            let selection = content.selection;
            let cursor = content.cursor;
            let cursor_shape = if !focused && cursor.shape != CursorShape::Hidden {
                CursorShape::HollowBlock
            } else {
                cursor.shape
            };
            let cursor_color = colors[258].map(|_| self.palette.by_index(258, colors)).unwrap_or(self.palette.cursor);
            let link = self.hovered_link;

            let mut current: Option<(i32, usize, Color, usize, f32)> = None; // row, next col, color, style, x
            let mut text = String::new();
            let flush = |current: &mut Option<(i32, usize, Color, usize, f32)>, text: &mut String, runs: &mut Vec<TextRun>| {
                if let Some((row, _, color, style, x)) = current.take() {
                    if !text.is_empty() {
                        let y = origin.y + row as f32 * cell.y + self.ascent;
                        runs.push(TextRun { pos: Vector2::new(x, y), text: std::mem::take(text), color, style });
                    }
                }
                text.clear();
            };

            for indexed in content.display_iter {
                let point = indexed.point;
                let c = &indexed.cell;
                if c.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                let row = point.line.0 + offset;
                let col = point.column.0;
                let width = if c.flags.contains(Flags::WIDE_CHAR) { 2.0 } else { 1.0 };
                let x = origin.x + col as f32 * cell.x;
                let y = origin.y + row as f32 * cell.y;

                let mut fg = if c.flags.contains(Flags::DIM) {
                    self.palette.resolve_dim(c.fg, colors)
                } else {
                    self.palette.resolve(c.fg, colors)
                };
                let mut bg = self.palette.resolve(c.bg, colors);
                if c.flags.contains(Flags::INVERSE) {
                    std::mem::swap(&mut fg, &mut bg);
                }
                if selection.is_some_and(|sel| sel.contains(point)) {
                    bg = blend(bg, self.palette.selection);
                }
                let is_cursor = point == cursor.point && cursor_shape == CursorShape::Block;
                if is_cursor {
                    bg = cursor_color;
                    fg = self.palette.background;
                }
                if bg != bg_default {
                    let rect = Rect2::new(Vector2::new(x, y), Vector2::new(cell.x * width, cell.y));
                    match rects.last_mut() {
                        Some((r, color)) if *color == bg && (r.position.y - y).abs() < 0.5 && (r.end().x - x).abs() < 0.5 => {
                            r.size.x += rect.size.x;
                        }
                        _ => rects.push((rect, bg)),
                    }
                }
                if point == cursor.point && cursor_shape != CursorShape::Block && cursor_shape != CursorShape::Hidden {
                    cursor_draw = Some((Rect2::new(Vector2::new(x, y), Vector2::new(cell.x * width, cell.y)), cursor_shape, cursor_color));
                }

                let in_link = link.is_some_and(|(a, b)| point >= a && point <= b);
                let underline = c.flags.intersects(Flags::ALL_UNDERLINES) || in_link;
                if underline || c.flags.contains(Flags::STRIKEOUT) {
                    let deco_color = if in_link {
                        self.palette.link
                    } else {
                        c.underline_color().map(|u| self.palette.resolve(u, colors)).unwrap_or(fg)
                    };
                    let from = Vector2::new(x, y);
                    let to = Vector2::new(x + cell.x * width, y);
                    if underline {
                        let kind = if in_link { Flags::UNDERLINE } else { c.flags & Flags::ALL_UNDERLINES };
                        decos.push(Deco { from, to, color: deco_color, kind });
                    }
                    if c.flags.contains(Flags::STRIKEOUT) {
                        decos.push(Deco { from, to, color: fg, kind: Flags::STRIKEOUT });
                    }
                }

                if c.flags.contains(Flags::HIDDEN) || c.c == ' ' || c.c == '\0' || c.c == '\t' {
                    flush(&mut current, &mut text, &mut runs);
                    continue;
                }
                let style = (c.flags.contains(Flags::BOLD) as usize) | ((c.flags.contains(Flags::ITALIC) as usize) << 1);
                let simple = c.c.is_ascii() && width == 1.0 && c.zerowidth().is_none();
                let continues = matches!(current, Some((r, next, color, st, _)) if r == row && next == col && color == fg && st == style);
                if !(simple && continues) {
                    flush(&mut current, &mut text, &mut runs);
                }
                text.push(c.c);
                if let Some(zw) = c.zerowidth() {
                    text.extend(zw.iter());
                }
                if simple {
                    match &mut current {
                        Some((_, next, ..)) => *next = col + 1,
                        None => current = Some((row, col + 1, fg, style, x)),
                    }
                } else {
                    // Non-ASCII glyphs each sit at their own cell, so fallback
                    // fonts with other advances cannot shift the rest of the line.
                    current = Some((row, usize::MAX, fg, style, x));
                    flush(&mut current, &mut text, &mut runs);
                }
            }
            flush(&mut current, &mut text, &mut runs);
        }

        // Issue the draw calls with the terminal unlocked.
        let fonts: Vec<Option<Gd<Font>>> = (0..4).map(|i| self.font(i)).collect();
        let font_size = self.font_size;
        let thickness = (font_size as f32 / 14.0).round().max(1.0);
        let underline_y = (self.ascent + thickness + 1.0).min(cell.y - thickness);
        let mut base = self.base_mut();
        for (rect, color) in rects {
            base.draw_rect(rect, color);
        }
        for run in runs {
            if let Some(font) = &fonts[run.style] {
                base.draw_string_ex(font, run.pos, &run.text)
                    .font_size(font_size)
                    .modulate(run.color)
                    .done();
            }
        }
        for d in decos {
            if d.kind.contains(Flags::STRIKEOUT) {
                let y = d.from.y + (cell.y * 0.55).round();
                base.draw_line_ex(Vector2::new(d.from.x, y), Vector2::new(d.to.x, y), d.color).width(thickness).done();
                continue;
            }
            let y = d.from.y + underline_y;
            let (a, b) = (Vector2::new(d.from.x, y), Vector2::new(d.to.x, y));
            if d.kind.contains(Flags::UNDERCURL) {
                let mut points = PackedVector2Array::new();
                let step = (cell.x / 2.0).max(2.0);
                let mut x = a.x;
                let mut up = true;
                while x <= b.x + 0.01 {
                    points.push(Vector2::new(x, y + if up { -thickness } else { thickness }));
                    up = !up;
                    x += step;
                }
                base.draw_polyline_ex(&points, d.color).width(thickness).done();
            } else if d.kind.contains(Flags::DOTTED_UNDERLINE) {
                base.draw_dashed_line_ex(a, b, d.color).width(thickness).dash(thickness * 2.0).done();
            } else if d.kind.contains(Flags::DASHED_UNDERLINE) {
                base.draw_dashed_line_ex(a, b, d.color).width(thickness).dash(cell.x * 0.6).done();
            } else if d.kind.contains(Flags::DOUBLE_UNDERLINE) {
                let up = Vector2::new(0.0, thickness + 1.0);
                base.draw_line_ex(a - up, b - up, d.color).width(thickness).done();
                base.draw_line_ex(a, b, d.color).width(thickness).done();
            } else {
                base.draw_line_ex(a, b, d.color).width(thickness).done();
            }
        }
        if let Some((rect, shape, color)) = cursor_draw {
            match shape {
                CursorShape::Beam => {
                    base.draw_rect(Rect2::new(rect.position, Vector2::new(thickness.max(2.0), rect.size.y)), color)
                }
                CursorShape::Underline => base.draw_rect(
                    Rect2::new(rect.position + Vector2::new(0.0, rect.size.y - thickness.max(2.0)), Vector2::new(rect.size.x, thickness.max(2.0))),
                    color,
                ),
                _ => base
                    .draw_rect_ex(Rect2::new(rect.position + Vector2::new(0.5, 0.5), rect.size - Vector2::new(1.0, 1.0)), color)
                    .filled(false)
                    .width(1.0)
                    .done(),
            }
        }
    }

    // endregion

    // region keyboard

    fn key_input(&mut self, key: Gd<InputEventKey>) {
        let mods = Mods { shift: key.is_shift_pressed(), alt: key.is_alt_pressed(), ctrl: key.is_ctrl_pressed() || key.is_meta_pressed() };
        let keycode = key.get_keycode();

        // Ctrl shows links under the pointer.
        if keycode == Key::CTRL || keycode == Key::META {
            let pos = self.mouse_pos;
            self.update_hovered_link(pos, key.is_pressed());
            self.base_mut().accept_event();
            return;
        }
        if !key.is_pressed() {
            self.base_mut().accept_event();
            return;
        }
        let Some(session) = &self.session else { return };
        let mode = *session.term.lock().mode();

        // Clipboard and scrollback shortcuts.
        let has_selection = self.has_selection();
        let handled = match keycode {
            Key::C if mods.ctrl && (mods.shift || has_selection) && !mods.alt => {
                self.copy_selection();
                self.clear_selection();
                true
            }
            Key::V if mods.ctrl && !mods.alt => {
                let text = DisplayServer::singleton().clipboard_get();
                if text.is_empty() {
                    // Nothing to paste as text (an image, say): let the program read the clipboard.
                    self.write_input(vec![0x16]);
                } else {
                    self.paste(text);
                }
                true
            }
            Key::INSERT if mods.shift && !mods.ctrl => {
                self.paste_clipboard();
                true
            }
            Key::PAGEUP | Key::PAGEDOWN if mods.shift && !mode.contains(TermMode::ALT_SCREEN) => {
                if let Some(s) = &self.session {
                    s.term.lock().scroll_display(if keycode == Key::PAGEUP { Scroll::PageUp } else { Scroll::PageDown });
                }
                self.dirty = true;
                true
            }
            _ => false,
        };
        if handled {
            self.base_mut().accept_event();
            return;
        }

        let unicode = key.get_unicode() as u32;
        if let Some(bytes) = keys::encode(keycode, unicode, mods, mode) {
            self.write_input(bytes);
            self.base_mut().accept_event();
        }
    }

    /// Writes typed input: scrolls to the bottom and drops the selection.
    fn write_input(&mut self, bytes: Vec<u8>) {
        if let Some(s) = &self.session {
            {
                let mut term = s.term.lock();
                term.scroll_display(Scroll::Bottom);
                term.selection = None;
            }
            s.write(bytes);
        }
        self.dirty = true;
    }

    // endregion

    // region mouse

    /// The grid point and cell side under a position in the control.
    fn point_at(&self, pos: Vector2) -> (Point, Side) {
        let offset = self.scroll_state().1 as i32;
        let x = (pos.x - PADDING).max(0.0);
        let y = (pos.y - PADDING).max(0.0);
        let col = ((x / self.cell.x) as usize).min(self.columns - 1);
        let row = ((y / self.cell.y) as usize).min(self.lines - 1);
        let side = if (x / self.cell.x).fract() < 0.5 { Side::Left } else { Side::Right };
        (Point::new(Line(row as i32 - offset), Column(col)), side)
    }

    fn mouse_mode(&self, shift: bool) -> Option<TermMode> {
        let mode = *self.session.as_ref()?.term.lock().mode();
        (mode.intersects(TermMode::MOUSE_MODE) && !shift).then_some(mode)
    }

    /// Sends a mouse report. `button`: 0 left, 1 middle, 2 right, 3 none,
    /// 64/65 wheel up/down.
    fn report_mouse(&mut self, mode: TermMode, button: u8, pressed: bool, motion: bool, point: Point, mods: Mods) {
        let offset = self.scroll_state().1 as i32;
        let col = point.column.0 + 1;
        let row = (point.line.0 + offset) as usize + 1;
        let mut code = button + if mods.shift { 4 } else { 0 } + if mods.alt { 8 } else { 0 } + if mods.ctrl { 16 } else { 0 };
        if motion {
            code += 32;
        }
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            format!("\x1b[<{};{};{}{}", code, col, row, if pressed { 'M' } else { 'm' }).into_bytes()
        } else {
            if !pressed {
                code = (code & !3) | 3;
            }
            let mut out = b"\x1b[M".to_vec();
            let mut push = |v: usize| {
                let v = v + 32;
                if mode.contains(TermMode::UTF8_MOUSE) {
                    if let Some(c) = char::from_u32(v as u32) {
                        let mut buf = [0u8; 4];
                        out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
                    }
                } else {
                    out.push(v.min(255) as u8);
                }
            };
            push(code as usize);
            push(col);
            push(row);
            out
        };
        if let Some(s) = &self.session {
            s.write(bytes);
        }
    }

    fn mods_of_mouse(shift: bool, alt: bool, ctrl: bool) -> Mods {
        Mods { shift, alt, ctrl }
    }

    fn mouse_button(&mut self, mb: Gd<InputEventMouseButton>) {
        self.base_mut().accept_event();
        if self.session.is_none() {
            return;
        }
        let pos = mb.get_position();
        self.mouse_pos = pos;
        let mods = Self::mods_of_mouse(mb.is_shift_pressed(), mb.is_alt_pressed(), mb.is_ctrl_pressed() || mb.is_meta_pressed());
        let button = mb.get_button_index();
        let pressed = mb.is_pressed();
        let (point, side) = self.point_at(pos);

        if pressed && !self.base().has_focus() {
            self.base_mut().grab_focus();
        }

        // Wheel.
        if matches!(button, MouseButton::WHEEL_UP | MouseButton::WHEEL_DOWN) {
            if !pressed {
                return;
            }
            let up = button == MouseButton::WHEEL_UP;
            let factor = if mb.get_factor() > 0.0 { mb.get_factor() } else { 1.0 };
            self.wheel_accum += factor * 3.0;
            let steps = self.wheel_accum.floor() as i32;
            if steps == 0 {
                return;
            }
            self.wheel_accum -= steps as f32;
            if let Some(mode) = self.mouse_mode(mods.shift) {
                for _ in 0..steps.max(1) / 3 + 1 {
                    self.report_mouse(mode, if up { 64 } else { 65 }, true, false, point, mods);
                }
                return;
            }
            let mode = *self.session.as_ref().unwrap().term.lock().mode();
            if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
                let seq: &[u8] = match (up, mode.contains(TermMode::APP_CURSOR)) {
                    (true, true) => b"\x1bOA",
                    (true, false) => b"\x1b[A",
                    (false, true) => b"\x1bOB",
                    (false, false) => b"\x1b[B",
                };
                let bytes = seq.repeat(steps as usize);
                if let Some(s) = &self.session {
                    s.write(bytes);
                }
            } else if let Some(s) = &self.session {
                s.term.lock().scroll_display(Scroll::Delta(if up { steps } else { -steps }));
                self.dirty = true;
            }
            return;
        }

        let code = match button {
            MouseButton::LEFT => 0,
            MouseButton::MIDDLE => 1,
            MouseButton::RIGHT => 2,
            _ => return,
        };

        if !pressed {
            if self.swallow_mouse {
                self.swallow_mouse = false;
                return;
            }
            if let Some(b) = self.reported_button.take() {
                if let Some(mode) = self.mouse_mode(false) {
                    self.report_mouse(mode, b, false, false, point, mods);
                }
                return;
            }
            if button == MouseButton::LEFT && self.selecting {
                self.selecting = false;
                if let Some(s) = &self.session {
                    let mut term = s.term.lock();
                    if term.selection.as_ref().is_some_and(|sel| sel.is_empty()) {
                        term.selection = None;
                    }
                }
                self.dirty = true;
            }
            return;
        }

        // Ctrl+click opens links, also inside mouse-reporting programs.
        if button == MouseButton::LEFT && mods.ctrl {
            if let Some((_, _, text, is_uri)) = self.link_at(point) {
                self.swallow_mouse = true;
                self.emit_deferred("link_activated", &[text.to_variant(), is_uri.to_variant()]);
                return;
            }
        }

        if let Some(mode) = self.mouse_mode(mods.shift) {
            self.reported_button = Some(code);
            self.last_report = Some(point);
            self.report_mouse(mode, code, true, false, point, mods);
            return;
        }

        match button {
            MouseButton::LEFT => {
                let now = Time::singleton().get_ticks_msec();
                if now - self.last_click_ms < 400 && self.last_click_point.is_some_and(|p| p.line == point.line && p.column.0.abs_diff(point.column.0) <= 1) {
                    self.click_count = self.click_count % 3 + 1;
                } else {
                    self.click_count = 1;
                }
                self.last_click_ms = now;
                self.last_click_point = Some(point);
                let ty = match self.click_count {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ => SelectionType::Simple,
                };
                if let Some(s) = &self.session {
                    let mut term = s.term.lock();
                    match &mut term.selection {
                        Some(sel) if mods.shift && self.click_count == 1 => sel.update(point, side),
                        _ => term.selection = Some(Selection::new(ty, point, side)),
                    }
                }
                self.selecting = true;
                self.dirty = true;
            }
            MouseButton::RIGHT => self.emit_deferred("context_menu_requested", &[pos.to_variant()]),
            MouseButton::MIDDLE => self.paste_clipboard(),
            _ => {}
        }
    }

    fn mouse_motion(&mut self, mm: Gd<InputEventMouseMotion>) {
        if self.session.is_none() {
            return;
        }
        let pos = mm.get_position();
        self.mouse_pos = pos;
        let ctrl = mm.is_ctrl_pressed() || mm.is_meta_pressed();
        self.update_hovered_link(pos, ctrl);
        let (point, side) = self.point_at(pos);

        if self.selecting {
            if let Some(s) = &self.session {
                let mut term = s.term.lock();
                if pos.y < 0.0 {
                    term.scroll_display(Scroll::Delta(1));
                } else if pos.y > self.base().get_size().y {
                    term.scroll_display(Scroll::Delta(-1));
                }
                if let Some(sel) = &mut term.selection {
                    sel.update(point, side);
                }
            }
            self.dirty = true;
            return;
        }

        let mods = Self::mods_of_mouse(mm.is_shift_pressed(), mm.is_alt_pressed(), ctrl);
        if let Some(mode) = self.mouse_mode(false) {
            if self.last_report == Some(point) {
                return;
            }
            let held = self.reported_button;
            let report = mode.contains(TermMode::MOUSE_MOTION) || (mode.contains(TermMode::MOUSE_DRAG) && held.is_some());
            if report {
                self.last_report = Some(point);
                self.report_mouse(mode, held.unwrap_or(3), true, true, point, mods);
            }
        }
    }

    fn set_hovered_link(&mut self, link: Option<(Point, Point)>) {
        if self.hovered_link != link {
            self.hovered_link = link;
            let shape = if link.is_some() { MouseShape::POINTING_HAND } else { MouseShape::IBEAM };
            self.base_mut().set_default_cursor_shape(shape);
            self.dirty = true;
        }
    }

    fn update_hovered_link(&mut self, pos: Vector2, ctrl: bool) {
        let inside = Rect2::new(Vector2::ZERO, self.base().get_size()).contains_point(pos);
        let link = if ctrl && inside && self.session.is_some() {
            let (point, _) = self.point_at(pos);
            self.link_at(point).map(|(a, b, ..)| (a, b))
        } else {
            None
        };
        self.set_hovered_link(link);
    }

    /// The link under a grid point: (start, end, text, is_uri).
    fn link_at(&mut self, point: Point) -> Option<(Point, Point, String, bool)> {
        let s = self.session.as_ref()?;
        let term = s.term.lock();
        let grid = term.grid();
        if point.line < grid.topmost_line() || point.line > grid.bottommost_line() {
            return None;
        }

        // OSC 8 hyperlink.
        if let Some(link) = grid[point].hyperlink() {
            let same = |p: Point| grid[p].hyperlink().as_ref() == Some(&link);
            let mut start = point;
            while start.column.0 > 0 && same(Point::new(start.line, start.column - 1)) {
                start.column -= 1;
            }
            let mut end = point;
            while end.column < grid.last_column() && same(Point::new(end.line, end.column + 1)) {
                end.column += 1;
            }
            return Some((start, end, link.uri().to_owned(), true));
        }

        // Plain text matching the link pattern, across wrapped lines.
        let regex = self.link_regex.as_mut()?;
        let start = term.line_search_left(point);
        let end = term.line_search_right(point);
        for m in RegexIter::new(start, end, Direction::Right, &term, regex) {
            if *m.start() > point {
                break;
            }
            if *m.end() >= point {
                let text = term.bounds_to_string(*m.start(), *m.end());
                return Some((*m.start(), *m.end(), text, false));
            }
        }
        None
    }

    // endregion
}

/// `over` drawn on `under` with `over`'s alpha.
fn blend(under: Color, over: Color) -> Color {
    let a = over.a;
    Color::from_rgb(under.r + (over.r - under.r) * a, under.g + (over.g - under.g) * a, under.b + (over.b - under.b) * a)
}
