@tool
extends EditorPlugin
## Development only. With EDITOR_TERMINAL_PROBE=<folder>, opens the Terminal
## dock, runs a command, Ctrl+clicks a res:// link in the output, saves
## screenshots to <folder> and quits the editor. Exit code 0 when the link
## opened the script.

const PANEL_SCRIPT := "res://addons/editor_terminal/terminal_panel.gd"


func _enter_tree() -> void:
	if not OS.get_environment("EDITOR_TERMINAL_PROBE").is_empty():
		_run.call_deferred()


func _wait(seconds: float) -> void:
	var end := Time.get_ticks_msec() + int(seconds * 1000)
	while Time.get_ticks_msec() < end:
		await get_tree().process_frame


func _shot(name: String) -> void:
	await RenderingServer.frame_post_draw
	var path := OS.get_environment("EDITOR_TERMINAL_PROBE").path_join(name)
	EditorInterface.get_base_control().get_viewport().get_texture().get_image().save_png(path)
	print("probe: saved ", path)


func _find_panel(node: Node) -> Node:
	var script: Script = node.get_script()
	if script and script.resource_path == PANEL_SCRIPT:
		return node
	for child in node.get_children():
		var found := _find_panel(child)
		if found:
			return found
	return null


func _run() -> void:
	await _wait(3.0)
	var panel := _find_panel(EditorInterface.get_base_control())
	if panel == null:
		print("probe: FAIL no terminal panel")
		get_tree().quit(1)
		return
	var dock := panel.get_parent()
	if dock.has_method("make_visible"):
		dock.make_visible()
	await _wait(4.0)
	var t = panel._current()
	if t == null:
		print("probe: FAIL no terminal started")
		get_tree().quit(1)
		return
	var view: Control = t.view
	view.write("echo 'open res://addons/editor_terminal/plugin.gd:12 here'\r")
	await _wait(2.0)
	await _shot("probe_1_dock.png")

	# Find the echoed link (the last line containing it) and Ctrl+click it.
	var lines: PackedStringArray = view.get_screen_text().split("\n")
	var row := -1
	for i in lines.size():
		if lines[i].begins_with("open res://"):
			row = i
	if row < 0:
		print("probe: FAIL echo output not found:\n", view.get_screen_text())
		get_tree().quit(1)
		return
	var col := lines[row].find("plugin.gd")
	var cell: Vector2 = view.get_cell_size()
	var local := Vector2(4, 4) + Vector2((col + 2) * cell.x, (row + 0.5) * cell.y)
	var viewport := view.get_viewport()
	var global := view.get_global_transform_with_canvas() * local
	for pressed in [true, false]:
		var click := InputEventMouseButton.new()
		click.button_index = MOUSE_BUTTON_LEFT
		click.pressed = pressed
		click.ctrl_pressed = true
		click.position = global
		click.global_position = global
		viewport.push_input(click)
		await get_tree().process_frame
	await _wait(1.5)
	await _shot("probe_2_after_click.png")
	var script := EditorInterface.get_script_editor().get_current_script()
	var opened := script != null and script.resource_path == "res://addons/editor_terminal/plugin.gd"
	var caret := -1
	var editor := EditorInterface.get_script_editor().get_current_editor()
	if editor and editor.get_base_editor() is CodeEdit:
		caret = editor.get_base_editor().get_caret_line()
	opened = opened and caret == 11  # line 12, 0-based
	var title: String = panel._tabs.get_tab_title(panel._tabs.current_tab)
	print("probe: link opened script: ", opened, " (", script.resource_path if script else "none", ", caret line ", caret, ", tab title ", title, ")")
	get_tree().quit(0 if opened else 1)
