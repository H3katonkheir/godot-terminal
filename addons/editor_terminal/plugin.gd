@tool
extends EditorPlugin
## Adds the Terminal dock (bottom panel by default) and its editor settings.

const TerminalPanel := preload("terminal_panel.gd")
const ICON := preload("icons/terminal.svg")

## Per-user settings, shown in Editor Settings > Terminal.
const SETTINGS := [
	{name = "terminal/startup_command", type = TYPE_STRING, default = "",
		hint = PROPERTY_HINT_PLACEHOLDER_TEXT, hint_string = "e.g. claude"},
	{name = "terminal/default_shell", type = TYPE_STRING, default = "",
		hint = PROPERTY_HINT_PLACEHOLDER_TEXT, hint_string = "powershell, pwsh, cmd, git-bash, wsl, a shell path, or custom"},
	{name = "terminal/custom_shell", type = TYPE_STRING, default = "",
		hint = PROPERTY_HINT_PLACEHOLDER_TEXT, hint_string = "\"C:/msys64/usr/bin/zsh.exe\" -l"},
	{name = "terminal/show_program_titles", type = TYPE_BOOL, default = true},
	{name = "terminal/font_size", type = TYPE_INT, default = 0,
		hint = PROPERTY_HINT_RANGE, hint_string = "0,64,1"},
	{name = "terminal/scrollback_lines", type = TYPE_INT, default = 10000,
		hint = PROPERTY_HINT_RANGE, hint_string = "0,200000,100"},
]

var _panel: Control
var _dock: Control


func _enter_tree() -> void:
	_add_settings()
	_panel = TerminalPanel.new()
	if ClassDB.class_exists("EditorDock"):
		# Godot 4.6+: a dock the user can move to any slot or float.
		_dock = ClassDB.instantiate("EditorDock")
		_dock.set("title", "Terminal")
		_dock.set("layout_key", "editor_terminal")
		_dock.set("default_slot", 8)  # EditorDock.DOCK_SLOT_BOTTOM
		_dock.set("dock_icon", ICON)
		_dock.set("dock_shortcut", _shortcut())
		_dock.add_child(_panel)
		call("add_dock", _dock)
	else:
		add_control_to_bottom_panel(_panel, "Terminal", _shortcut())


func _exit_tree() -> void:
	if _dock:
		call("remove_dock", _dock)
		_dock.queue_free()
		_dock = null
	elif _panel:
		remove_control_from_bottom_panel(_panel)
		_panel.queue_free()
	_panel = null


func _shortcut() -> Shortcut:
	# Ctrl+` (Cmd+` on macOS), as in VS Code.
	var key := InputEventKey.new()
	key.keycode = KEY_QUOTELEFT
	key.command_or_control_autoremap = true
	var shortcut := Shortcut.new()
	shortcut.events = [key]
	return shortcut


func _add_settings() -> void:
	var settings := EditorInterface.get_editor_settings()
	for s in SETTINGS:
		if not settings.has_setting(s.name):
			settings.set_setting(s.name, s.default)
		settings.set_initial_value(s.name, s.default, false)
		settings.add_property_info({
			name = s.name,
			type = s.type,
			hint = s.get("hint", PROPERTY_HINT_NONE),
			hint_string = s.get("hint_string", ""),
		})
