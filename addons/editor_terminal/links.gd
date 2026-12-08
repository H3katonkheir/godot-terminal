@tool
extends RefCounted
## Ctrl+click links: web URLs open in the browser, project files open in
## the editor (scripts at the clicked line).

## Link text in terminal output (regex-automata syntax: no look-around).
## Web and file URLs, res:// and user:// paths, and file paths with an
## extension, each with an optional :line or :line:column.
const PATTERN := "(?:https?|file)://[^\\s<>\"'`]*[^\\s<>\"'`.,;:!?)\\]}]" \
		+ "|(?:res|user)://[^\\s<>\"'`():,]+(?::[0-9]+){0,2}" \
		+ "|(?:[A-Za-z]:[\\\\/])?(?:[\\w.~-]+[\\\\/])*[\\w-][\\w.-]*\\.[A-Za-z][\\w]*(?::[0-9]+){0,2}"

## Extensions the script editor opens at a line.
const SCRIPT_EXTENSIONS := ["gd", "cs", "gdshader", "gdshaderinc", "json", "txt", "md", "cfg", "csv", "glsl"]


## Opens a link. Returns true when it did something.
static func activate(text: String, is_uri: bool) -> bool:
	text = text.strip_edges()
	var lower := text.to_lower()
	if lower.begins_with("http://") or lower.begins_with("https://"):
		OS.shell_open(text)
		return true
	if lower.begins_with("file://"):
		return open_path(_file_uri_to_path(text))
	if is_uri:
		# Other OSC 8 schemes (mailto:, vscode:, ...) are not opened.
		return false
	return open_path(text)


static func _file_uri_to_path(uri: String) -> String:
	var path := uri.substr("file://".length()).uri_decode()
	# file://host/path: drop the host; file:///C:/x -> C:/x
	if not path.begins_with("/"):
		path = path.substr(path.find("/")) if path.find("/") >= 0 else path
	if path.length() > 2 and path[0] == "/" and path[2] == ":":
		path = path.substr(1)
	var hash := path.find("#")
	if hash >= 0:
		# file:///x.gd#L12 or #12
		var line := path.substr(hash + 1).trim_prefix("L")
		path = path.substr(0, hash)
		if line.is_valid_int():
			path += ":" + line
	return path


## Splits "path:line:column" into [path, line, column]; 0 when absent.
static func split_location(text: String) -> Array:
	var line := 0
	var column := 0
	var parts := text.rsplit(":", true, 2)
	# Keep drive letters (C:/...) in the path.
	if parts.size() == 3 and parts[1].is_valid_int() and parts[2].is_valid_int():
		return [parts[0], parts[1].to_int(), parts[2].to_int()]
	parts = text.rsplit(":", true, 1)
	if parts.size() == 2 and parts[1].is_valid_int():
		return [parts[0], parts[1].to_int(), 0]
	return [text, line, column]


## A res:// path for a path in terminal output, or "" when it is not a
## file in the project.
static func to_resource_path(path: String) -> String:
	path = path.replace("\\", "/")
	if path.begins_with("res://") or path.begins_with("user://"):
		return path if FileAccess.file_exists(path) else ""
	var root := ProjectSettings.globalize_path("res://").replace("\\", "/").trim_suffix("/")
	var absolute := path.begins_with("/") or (path.length() > 1 and path[1] == ":")
	var full := path if absolute else root.path_join(path.trim_prefix("./"))
	full = full.simplify_path()
	if not full.to_lower().begins_with(root.to_lower() + "/"):
		return ""
	var res := "res://" + full.substr(root.length() + 1)
	return res if FileAccess.file_exists(res) else ""


## Opens a project file in the editor. Returns true when it did.
static func open_path(text: String) -> bool:
	var location := split_location(text)
	var res := to_resource_path(location[0])
	if res.is_empty():
		return false
	var line: int = location[1]
	var column: int = location[2]
	var ext := res.get_extension().to_lower()
	if ext in ["tscn", "scn"]:
		EditorInterface.open_scene_from_path(res)
		return true
	if ext in SCRIPT_EXTENSIONS and ResourceLoader.exists(res):
		var resource := load(res)
		if resource is Script:
			# edit_script takes the 1-based line, as printed in terminal output.
			EditorInterface.edit_script(resource, line if line > 0 else -1, max(column - 1, 0))
			EditorInterface.set_main_screen_editor("Script")
			return true
		if resource is Resource:
			EditorInterface.edit_resource(resource)
			if line > 0:
				_goto_line_later(line)
			return true
	if ResourceLoader.exists(res) and ext in ["tres", "res", "gdshader", "material"]:
		EditorInterface.edit_resource(load(res))
		return true
	# Anything else: show it in the FileSystem dock.
	EditorInterface.select_file(res)
	return true


## After edit_resource opens a text file in the script editor, move its caret.
static func _goto_line_later(line: int) -> void:
	await Engine.get_main_loop().process_frame
	var editor := EditorInterface.get_script_editor().get_current_editor()
	if editor:
		var base := editor.get_base_editor()
		if base is CodeEdit:
			base.set_caret_line(line - 1)
			base.center_viewport_to_caret()
