extends SceneTree
## Headless check of the native TerminalView: starts a shell command, waits
## for its output and exit. Run:
##   godot --headless --path . --script res://tests/smoke_test.gd

const Shells := preload("res://addons/editor_terminal/shells.gd")

var failures := 0


func _check(ok: bool, what: String) -> void:
	print(("PASS " if ok else "FAIL ") + what)
	if not ok:
		failures += 1


func _initialize() -> void:
	_run.call_deferred()


func _wait_for(view: Object, predicate: Callable, seconds: float) -> bool:
	var end := Time.get_ticks_msec() + int(seconds * 1000)
	while Time.get_ticks_msec() < end:
		await process_frame
		if predicate.call():
			return true
	return false


func _run() -> void:
	_check(ClassDB.class_exists("TerminalView"), "TerminalView class is registered")
	if not ClassDB.class_exists("TerminalView"):
		quit(1)
		return
	var view: Control = ClassDB.instantiate("TerminalView")
	view.size = Vector2(800, 400)
	root.add_child(view)
	await process_frame
	_check(view.get_columns() > 10 and view.get_rows() > 5, "grid size from control size: %dx%d" % [view.get_columns(), view.get_rows()])
	_check(view.set_link_pattern(preload("res://addons/editor_terminal/links.gd").PATTERN), "link pattern compiles")

	var exit_codes := []
	view.exited.connect(func(code): exit_codes.append(code))
	var titles := []
	view.title_changed.connect(func(t): titles.append(t))

	var program: String
	var args: PackedStringArray
	if Shells.is_windows():
		program = "cmd.exe"
		args = ["/c", "title hello-title && echo hello-from-pty && exit 3"]
	else:
		program = "/bin/sh"
		args = ["-c", "printf '\\033]0;hello-title\\007'; echo hello-from-pty; exit 3"]
	_check(view.start(program, args, ProjectSettings.globalize_path("res://"), {}), "start: " + view.get_last_error())
	var saw := await _wait_for(view, func(): return "hello-from-pty" in view.get_screen_text(), 10.0)
	_check(saw, "output reaches the screen")
	if not saw:
		print(view.get_screen_text())
	var exited: bool = await _wait_for(view, func(): return not exit_codes.is_empty(), 10.0)
	_check(exited and exit_codes[0] == 3, "exit code reported: %s" % [exit_codes])
	_check("hello-title" in titles, "title reported: %s" % [titles])

	# Interactive: type into a shell and read the echo.
	exit_codes.clear()
	if Shells.is_windows():
		_check(view.start("cmd.exe", PackedStringArray(), "", {}), "start interactive cmd")
	else:
		_check(view.start("/bin/sh", PackedStringArray(), "", {}), "start interactive sh")
	await _wait_for(view, func(): return false, 1.5)
	view.write("echo typed-%s\r" % "ok")
	saw = await _wait_for(view, func(): return "typed-ok" in view.get_screen_text().replace("typed-%s", ""), 10.0)
	_check(saw, "typed input is echoed")
	view.feed("\r\nfed-text")
	_check("fed-text" in view.get_screen_text(), "feed shows text")
	view.write("exit\r")
	exited = await _wait_for(view, func(): return not exit_codes.is_empty(), 10.0)
	_check(exited and exit_codes[0] == 0, "clean exit: %s" % [exit_codes])

	view.queue_free()
	await process_frame
	print("FAILURES: %d" % failures)
	quit(1 if failures else 0)
