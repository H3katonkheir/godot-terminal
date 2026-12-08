extends SceneTree
## Renders a terminal with styled text and saves a screenshot. Run windowed:
##   godot --path . --script res://tests/render_test.gd -- <out.png>

const ESC := "\u001b"


func _initialize() -> void:
	_run.call_deferred()


func _wait(seconds: float) -> void:
	var end := Time.get_ticks_msec() + int(seconds * 1000)
	while Time.get_ticks_msec() < end:
		await process_frame


func _run() -> void:
	root.size = Vector2i(1000, 560)
	var bg := ColorRect.new()
	bg.color = Color("202531")
	bg.set_anchors_preset(Control.PRESET_FULL_RECT)
	root.add_child(bg)
	var view: Control = ClassDB.instantiate("TerminalView")
	view.set_anchors_preset(Control.PRESET_FULL_RECT)
	root.add_child(view)
	var font := SystemFont.new()
	font.font_names = PackedStringArray(["Cascadia Mono", "Consolas", "monospace"])
	var bold := FontVariation.new()
	bold.base_font = font
	bold.variation_embolden = 0.6
	var italic := FontVariation.new()
	italic.base_font = font
	italic.variation_transform = Transform2D(Vector2(1.0, 0.2), Vector2(0.0, 1.0), Vector2.ZERO)
	view.set_fonts(font, bold, italic, null)
	view.set_font_size(15)
	view.set_link_pattern(preload("res://addons/editor_terminal/links.gd").PATTERN)
	await process_frame

	var shell := "powershell.exe" if OS.get_name() == "Windows" else "/bin/sh"
	# An idle program, so the fed demo text is not painted over.
	view.start(shell, PackedStringArray(["-NoProfile", "-Command", "Start-Sleep 30"] if OS.get_name() == "Windows" else ["-c", "sleep 30"]), ProjectSettings.globalize_path("res://"), {})
	view.grab_focus()
	await _wait(2.5)
	var demo := ""
	demo += "%s[1mbold%s[0m %s[3mitalic%s[0m %s[4munderline%s[0m %s[9mstrike%s[0m %s[4:3mcurly%s[0m %s[2mdim%s[0m %s[7minverse%s[0m\r\n" % [ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC, ESC]
	for i in 16:
		demo += "%s[48;5;%dm  " % [ESC, i]
	demo += "%s[0m\r\n" % ESC
	for i in 60:
		var r := int(255.0 * i / 59.0)
		demo += "%s[48;2;%d;%d;%dm " % [ESC, r, 80, 255 - r]
	demo += "%s[0m\r\n" % ESC
	demo += "%s[31mred %s[32mgreen %s[33myellow %s[34mblue %s[35mmagenta %s[36mcyan%s[0m\r\n" % [ESC, ESC, ESC, ESC, ESC, ESC, ESC]
	demo += "box ┌──┬──┐ │ab│cd│ └──┴──┘  wide: 日本語  symbols: ● ⎿ ✻ → ✓\r\n"
	demo += "%s]8;;https://godotengine.org%s\\OSC 8 link%s]8;;%s\\  res://addons/editor_terminal/plugin.gd:12\r\n" % [ESC, ESC, ESC, ESC]
	view.feed(demo)
	view.write("Get-ChildItem addons/editor_terminal | Select-Object Name, Length\r")
	await _wait(2.5)
	await RenderingServer.frame_post_draw
	var out := OS.get_cmdline_user_args()[0] if not OS.get_cmdline_user_args().is_empty() else "user://render.png"
	root.get_texture().get_image().save_png(out)
	print("saved ", out)
	view.stop()
	quit()
