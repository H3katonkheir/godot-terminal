@tool
extends VBoxContainer
## The Terminal dock: a tab per terminal, a + button and a shell menu.

const Shells := preload("shells.gd")
const Links := preload("links.gd")

const SETTING_STARTUP := "terminal/startup_command"
const SETTING_SHELL := "terminal/default_shell"
const SETTING_CUSTOM := "terminal/custom_shell"
const SETTING_TITLES := "terminal/show_program_titles"
const SETTING_FONT_SIZE := "terminal/font_size"
const SETTING_SCROLLBACK := "terminal/scrollback_lines"

## ANSI colors for dark and light editor themes (VS Code's terminal palettes).
const DARK_ANSI := [
	0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5,
	0x666666, 0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xffffff,
]
const LIGHT_ANSI := [
	0x000000, 0xcd3131, 0x107c10, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555,
	0x666666, 0xcd3131, 0x14ce14, 0xb5ba00, 0x0451a5, 0xbc05bc, 0x0598bc, 0xa5a5a5,
]

## One terminal: its view, scrollbar and how it was started.
class Terminal:
	var box: HBoxContainer
	var view: Control  # TerminalView
	var scrollbar: VScrollBar
	var shell: Dictionary
	var startup: bool
	var title := ""
	var exited := false
	var syncing := false

var _tabs: TabBar
var _pages: Control
var _empty: CenterContainer
var _new_button: Button
var _shell_button: MenuButton
var _view_menu: PopupMenu
var _tab_menu: PopupMenu
var _menu_terminal: Terminal
var _tab_menu_index := -1
var _shells: Array = []
var _wsl_thread: Thread
var _fonts: Array = []
var _font_size := 14
var _settings_dialog: AcceptDialog
var _startup_edit: LineEdit


func _init() -> void:
	name = "Terminal"
	size_flags_vertical = SIZE_EXPAND_FILL
	custom_minimum_size = Vector2(0, 120)
	add_theme_constant_override("separation", 0)

	var bar := HBoxContainer.new()
	add_child(bar)
	_tabs = TabBar.new()
	_tabs.size_flags_horizontal = SIZE_EXPAND_FILL
	_tabs.tab_close_display_policy = TabBar.CLOSE_BUTTON_SHOW_ACTIVE_ONLY
	_tabs.drag_to_rearrange_enabled = true
	_tabs.select_with_rmb = true
	_tabs.max_tab_width = 260
	_tabs.clip_tabs = true
	_tabs.tab_changed.connect(_on_tab_changed)
	_tabs.tab_close_pressed.connect(close_terminal)
	_tabs.tab_rmb_clicked.connect(_on_tab_rmb_clicked)
	bar.add_child(_tabs)

	_new_button = Button.new()
	_new_button.flat = true
	_new_button.tooltip_text = "New Terminal"
	_new_button.pressed.connect(func(): new_terminal())
	bar.add_child(_new_button)

	_shell_button = MenuButton.new()
	_shell_button.flat = true
	_shell_button.tooltip_text = "New Terminal With..."
	_shell_button.about_to_popup.connect(_fill_shell_menu.bind(_shell_button.get_popup()))
	_shell_button.get_popup().id_pressed.connect(_on_shell_menu_id.bind(_shell_button.get_popup()))
	bar.add_child(_shell_button)

	_pages = Control.new()
	_pages.size_flags_vertical = SIZE_EXPAND_FILL
	_pages.clip_contents = true
	add_child(_pages)

	_empty = CenterContainer.new()
	_empty.set_anchors_preset(PRESET_FULL_RECT)
	var empty_button := Button.new()
	empty_button.text = "New Terminal"
	empty_button.pressed.connect(func(): new_terminal())
	_empty.add_child(empty_button)
	_pages.add_child(_empty)

	_view_menu = PopupMenu.new()
	_view_menu.id_pressed.connect(_on_view_menu_id)
	add_child(_view_menu)
	_tab_menu = PopupMenu.new()
	_tab_menu.id_pressed.connect(_on_tab_menu_id)
	add_child(_tab_menu)


func _ready() -> void:
	_shells = Shells.detect()
	_check_wsl()
	_apply_editor_theme()
	EditorInterface.get_editor_settings().settings_changed.connect(_on_settings_changed)
	visibility_changed.connect(_on_visibility_changed)


func _exit_tree() -> void:
	if _wsl_thread and _wsl_thread.is_started():
		_wsl_thread.wait_to_finish()


func _notification(what: int) -> void:
	if what == NOTIFICATION_THEME_CHANGED and is_inside_tree():
		_apply_editor_theme()


## Starts a terminal when the dock is first shown, and focuses the current one.
func _on_visibility_changed() -> void:
	if not is_visible_in_tree():
		return
	if _tabs.tab_count == 0:
		new_terminal()
	else:
		_focus_current.call_deferred()


# region shells

## WSL is listed only when it has a Linux distribution; checking starts a process.
func _check_wsl() -> void:
	var wsl := _shells.filter(func(s): return s.id == "wsl")
	if wsl.is_empty():
		return
	_wsl_thread = Thread.new()
	_wsl_thread.start(func():
		var ok := Shells.wsl_has_distro(wsl[0].args[0])
		_wsl_checked.call_deferred(ok))


func _wsl_checked(has_distro: bool) -> void:
	_wsl_thread.wait_to_finish()
	if not has_distro:
		_shells = _shells.filter(func(s): return s.id != "wsl")


func _all_shells() -> Array:
	var all := _shells.duplicate()
	var custom := Shells.custom_shell(_setting(SETTING_CUSTOM, ""))
	if not custom.is_empty():
		all.append(custom)
	return all


## The shell picked as default, else the custom command line, else the first detected.
func _default_shell() -> Dictionary:
	var id: String = _setting(SETTING_SHELL, "")
	for shell in _all_shells():
		if shell.id == id:
			return shell
	var custom := Shells.custom_shell(_setting(SETTING_CUSTOM, ""))
	if not custom.is_empty():
		return custom
	if not _shells.is_empty():
		return _shells[0]
	if Shells.is_windows():
		return {id = "cmd", name = "Command Prompt", args = PackedStringArray(["cmd.exe"]), env = {}}
	return {id = "/bin/sh", name = "sh", args = PackedStringArray(["/bin/sh", "-l"]), env = {}}


func _fill_shell_menu(menu: PopupMenu) -> void:
	menu.clear(true)
	var shells := _all_shells()
	for i in shells.size():
		menu.add_item(shells[i].name, i)
	menu.add_separator()
	var defaults := PopupMenu.new()
	defaults.name = "DefaultShell"
	var current: String = _default_shell().id
	for i in shells.size():
		defaults.add_radio_check_item(shells[i].name, i)
		defaults.set_item_checked(defaults.get_item_index(i), shells[i].id == current)
	defaults.id_pressed.connect(func(index: int):
		_set_setting(SETTING_SHELL, shells[index].id))
	menu.add_submenu_node_item("Default Shell", defaults)
	menu.add_check_item("Show Program Titles", 1000)
	menu.set_item_checked(menu.get_item_index(1000), _setting(SETTING_TITLES, true))
	menu.add_item("Terminal Settings...", 1001)


func _on_shell_menu_id(id: int, menu: PopupMenu) -> void:
	match id:
		1000:
			_set_setting(SETTING_TITLES, not _setting(SETTING_TITLES, true))
			for i in _tabs.tab_count:
				_update_tab_title(_terminal(i))
		1001:
			_show_settings()
		_:
			var shells := _all_shells()
			if id < shells.size():
				new_terminal(shells[id])

# endregion

# region terminals

## Opens a terminal with a shell profile (the default shell when empty).
func new_terminal(shell := {}) -> void:
	if not ClassDB.class_exists("TerminalView"):
		push_error("Editor Terminal: the native library did not load (TerminalView is missing). See addons/editor_terminal/bin.")
		return
	if shell.is_empty():
		shell = _default_shell()
	var t := Terminal.new()
	t.shell = shell
	# The startup command runs in a terminal opened when no other is open.
	t.startup = _tabs.tab_count == 0

	t.box = HBoxContainer.new()
	t.box.set_anchors_preset(PRESET_FULL_RECT)
	t.box.add_theme_constant_override("separation", 0)
	t.view = ClassDB.instantiate("TerminalView")
	t.view.size_flags_horizontal = SIZE_EXPAND_FILL
	t.view.size_flags_vertical = SIZE_EXPAND_FILL
	t.box.add_child(t.view)
	t.scrollbar = VScrollBar.new()
	t.scrollbar.step = 1
	t.box.add_child(t.scrollbar)
	_pages.add_child(t.box)

	_style_view(t.view)
	t.view.set_link_pattern(Links.PATTERN)
	t.view.set_scrollback_lines(_setting(SETTING_SCROLLBACK, 10000))
	t.view.title_changed.connect(func(_title): _update_tab_title(t))
	t.view.exited.connect(_on_exited.bind(t))
	t.view.link_activated.connect(func(text: String, is_uri: bool): Links.activate(text, is_uri))
	t.view.context_menu_requested.connect(_on_context_menu.bind(t))
	t.view.scroll_changed.connect(_sync_scrollbar.bind(t))
	t.view.gui_input.connect(_on_view_input.bind(t))
	t.scrollbar.value_changed.connect(_on_scrollbar.bind(t))

	_tabs.add_tab(shell.name)
	_tabs.set_tab_metadata(_tabs.tab_count - 1, t)
	_tabs.current_tab = _tabs.tab_count - 1
	_show_current()
	# Start after layout so the PTY gets the real size.
	_start.call_deferred(t)


func _start(t: Terminal) -> void:
	if not is_instance_valid(t.view):
		return
	var args := Shells.command(t.shell, _setting(SETTING_STARTUP, "") if t.startup else "")
	var program := args[0]
	args.remove_at(0)
	var cwd := ProjectSettings.globalize_path("res://")
	t.exited = false
	if not t.view.start(program, args, cwd, t.shell.get("env", {})):
		t.exited = true
		t.view.feed("\u001b[31m%s\u001b[0m\r\n" % t.view.get_last_error())
		push_error("Editor Terminal: " + t.view.get_last_error())
	_update_tab_title(t)
	_focus_current()


func restart_terminal(t: Terminal) -> void:
	t.view.stop()
	t.view.clear_scrollback()
	_start(t)


func close_terminal(index: int) -> void:
	var t := _terminal(index)
	if t == null:
		return
	t.view.stop()
	t.box.queue_free()
	_tabs.remove_tab(index)
	_show_current()


func _terminal(index: int) -> Terminal:
	if index < 0 or index >= _tabs.tab_count:
		return null
	return _tabs.get_tab_metadata(index)


func _index_of(t: Terminal) -> int:
	for i in _tabs.tab_count:
		if _tabs.get_tab_metadata(i) == t:
			return i
	return -1


func _current() -> Terminal:
	return _terminal(_tabs.current_tab)


func _on_tab_changed(_index: int) -> void:
	_show_current()


func _show_current() -> void:
	var current := _current()
	for i in _tabs.tab_count:
		var t := _terminal(i)
		if t:  # null while a new tab is being added
			t.box.visible = t == current
	_empty.visible = current == null
	_focus_current.call_deferred()


func _focus_current() -> void:
	var t := _current()
	if t and is_instance_valid(t.view) and t.view.is_visible_in_tree():
		t.view.grab_focus()


## A clean exit closes the tab; otherwise the tab stays to show the output.
func _on_exited(code: int, t: Terminal) -> void:
	t.exited = true
	var index := _index_of(t)
	if index < 0:
		return
	if code == 0:
		close_terminal(index)
		return
	t.view.feed("\r\n\u001b[2m[Process exited with code %d. Press Enter to restart, Esc to close.]\u001b[0m" % code)
	_update_tab_title(t)


func _on_view_input(event: InputEvent, t: Terminal) -> void:
	if not t.exited or not (event is InputEventKey) or not event.pressed:
		return
	if event.keycode == KEY_ENTER or event.keycode == KEY_KP_ENTER:
		t.view.accept_event()
		restart_terminal(t)
	elif event.keycode == KEY_ESCAPE:
		t.view.accept_event()
		close_terminal(_index_of(t))


func _update_tab_title(t: Terminal) -> void:
	var index := _index_of(t)
	if index < 0:
		return
	var program_title: String = t.view.get_title()
	# Windows shells title their console with their own exe path: not useful.
	if program_title.to_lower().ends_with(".exe"):
		program_title = ""
	var show_program: bool = _setting(SETTING_TITLES, true)
	var title: String = program_title if show_program and not program_title.is_empty() else t.shell.name
	if t.exited:
		title += " (exited)"
	_tabs.set_tab_title(index, title)
	_tabs.set_tab_tooltip(index, t.shell.name if program_title.is_empty() else "%s\n%s" % [program_title, t.shell.name])


func _sync_scrollbar(t: Terminal) -> void:
	var history: int = t.view.get_history_size()
	var rows: int = t.view.get_rows()
	t.syncing = true
	t.scrollbar.max_value = history + rows
	t.scrollbar.page = rows
	t.scrollbar.value = history - t.view.get_display_offset()
	t.scrollbar.visible = history > 0
	t.syncing = false


func _on_scrollbar(value: float, t: Terminal) -> void:
	if not t.syncing:
		t.view.set_display_offset(t.view.get_history_size() - int(value))

# endregion

# region menus

enum { MENU_COPY, MENU_PASTE, MENU_SELECT_ALL, MENU_CLEAR, MENU_NEW, MENU_RESTART, MENU_CLOSE }


func _on_context_menu(position: Vector2, t: Terminal) -> void:
	_menu_terminal = t
	_view_menu.clear()
	_view_menu.add_item("Copy", MENU_COPY)
	_view_menu.set_item_disabled(_view_menu.get_item_index(MENU_COPY), not t.view.has_selection())
	_view_menu.add_item("Paste", MENU_PASTE)
	_view_menu.add_item("Select All", MENU_SELECT_ALL)
	_view_menu.add_item("Clear Scrollback", MENU_CLEAR)
	_view_menu.add_separator()
	_view_menu.add_item("New Terminal", MENU_NEW)
	_view_menu.add_item("Restart Terminal", MENU_RESTART)
	_view_menu.add_item("Close Terminal", MENU_CLOSE)
	_popup_at(_view_menu, t.view.get_screen_position() + position)


func _on_view_menu_id(id: int) -> void:
	var t := _menu_terminal
	if t == null or not is_instance_valid(t.view):
		return
	match id:
		MENU_COPY:
			t.view.copy_selection()
		MENU_PASTE:
			t.view.paste_clipboard()
		MENU_SELECT_ALL:
			t.view.select_all()
		MENU_CLEAR:
			t.view.clear_scrollback()
		MENU_NEW:
			new_terminal()
		MENU_RESTART:
			restart_terminal(t)
		MENU_CLOSE:
			close_terminal(_index_of(t))
	t.view.grab_focus()


func _on_tab_rmb_clicked(index: int) -> void:
	_tab_menu_index = index
	_tab_menu.clear()
	_tab_menu.add_item("Restart Terminal", MENU_RESTART)
	_tab_menu.add_item("Close Terminal", MENU_CLOSE)
	_popup_at(_tab_menu, get_screen_position() + get_local_mouse_position())


func _on_tab_menu_id(id: int) -> void:
	var t := _terminal(_tab_menu_index)
	if t == null:
		return
	if id == MENU_RESTART:
		restart_terminal(t)
	elif id == MENU_CLOSE:
		close_terminal(_tab_menu_index)


func _popup_at(menu: PopupMenu, screen_position: Vector2) -> void:
	menu.reset_size()
	menu.popup(Rect2i(Vector2i(screen_position), Vector2i.ZERO))


func _show_settings() -> void:
	if _settings_dialog == null:
		_settings_dialog = AcceptDialog.new()
		_settings_dialog.title = "Terminal Settings"
		var box := VBoxContainer.new()
		var label := Label.new()
		label.text = "Startup command (runs in the first terminal; the shell stays open after it exits):"
		box.add_child(label)
		_startup_edit = LineEdit.new()
		_startup_edit.placeholder_text = "e.g. claude"
		_startup_edit.custom_minimum_size.x = 420
		box.add_child(_startup_edit)
		var hint := Label.new()
		hint.text = "More options: Editor Settings > Terminal."
		hint.modulate.a = 0.6
		box.add_child(hint)
		_settings_dialog.add_child(box)
		_settings_dialog.confirmed.connect(func(): _set_setting(SETTING_STARTUP, _startup_edit.text.strip_edges()))
		_startup_edit.text_submitted.connect(func(_t):
			_settings_dialog.hide()
			_set_setting(SETTING_STARTUP, _startup_edit.text.strip_edges()))
		add_child(_settings_dialog)
	_startup_edit.text = _setting(SETTING_STARTUP, "")
	_settings_dialog.popup_centered()
	_startup_edit.grab_focus()

# endregion

# region editor settings and theme

func _setting(setting: String, default: Variant) -> Variant:
	var settings := EditorInterface.get_editor_settings()
	return settings.get_setting(setting) if settings.has_setting(setting) else default


func _set_setting(setting: String, value: Variant) -> void:
	EditorInterface.get_editor_settings().set_setting(setting, value)


func _on_settings_changed() -> void:
	var changed := EditorInterface.get_editor_settings().get_changed_settings()
	for setting in changed:
		if setting.begins_with("text_editor/theme") or setting.begins_with("interface/") or setting.begins_with("terminal/"):
			_apply_editor_theme()
			for i in _tabs.tab_count:
				_update_tab_title(_terminal(i))
			return


func _apply_editor_theme() -> void:
	var theme := EditorInterface.get_editor_theme()
	if theme == null:
		return
	_new_button.icon = theme.get_icon("Add", "EditorIcons")
	_shell_button.icon = theme.get_icon("GuiDropdown", "EditorIcons")

	var base: Font = theme.get_font("source", "EditorFonts")
	_font_size = theme.get_font_size("source_size", "EditorFonts")
	var override: int = _setting(SETTING_FONT_SIZE, 0)
	if override > 0:
		_font_size = int(override * EditorInterface.get_editor_scale())
	# Ligatures off: a terminal shows each character in its own cell.
	var ts := TextServerManager.get_primary_interface()
	var no_ligatures := {ts.name_to_tag("calt"): 0, ts.name_to_tag("liga"): 0, ts.name_to_tag("dlig"): 0}
	_fonts = []
	for style in 4:
		var font := FontVariation.new()
		font.base_font = base
		font.opentype_features = no_ligatures
		if style & 1:
			font.variation_embolden = 0.6
		if style & 2:
			font.variation_transform = Transform2D(Vector2(1.0, 0.2), Vector2(0.0, 1.0), Vector2.ZERO)
		_fonts.append(font)
	for i in _tabs.tab_count:
		_style_view(_terminal(i).view)


## Fonts and colors of the script editor, so the terminal matches it.
func _style_view(view: Control) -> void:
	if _fonts.is_empty():
		return
	view.set_fonts(_fonts[0], _fonts[1], _fonts[2], _fonts[3])
	view.set_font_size(_font_size)
	var bg: Color = _setting("text_editor/theme/highlighting/background_color", Color("1e1e1e"))
	var fg: Color = _setting("text_editor/theme/highlighting/text_color", Color("cccccc"))
	var caret: Color = _setting("text_editor/theme/highlighting/caret_color", fg)
	var selection: Color = _setting("text_editor/theme/highlighting/selection_color", Color(0.25, 0.45, 0.8, 0.55))
	var link: Color = EditorInterface.get_editor_theme().get_color("accent_color", "Editor")
	bg.a = 1.0
	var ansi := PackedColorArray()
	for hex in (LIGHT_ANSI if bg.get_luminance() > 0.5 else DARK_ANSI):
		ansi.append(Color.hex((hex << 8) | 0xff))
	view.set_colors(fg, bg, caret, selection, link, ansi)

# endregion
