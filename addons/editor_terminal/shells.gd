@tool
extends RefCounted
## Installed shells, and the command line that starts one.
##
## A shell profile is a Dictionary:
## { id: String, name: String, args: PackedStringArray (program first), env: Dictionary }


static func is_windows() -> bool:
	return OS.get_name() == "Windows"


static func _existing(path: String) -> String:
	return path if not path.is_empty() and FileAccess.file_exists(path) else ""


## The full path of an executable on PATH, or "".
static func on_path(exe: String) -> String:
	var separator := ";" if is_windows() else ":"
	for dir in OS.get_environment("PATH").split(separator, false):
		var path := _existing(dir.path_join(exe))
		if not path.is_empty():
			return path
	return ""


static func _profile(id: String, name: String, path: String, extra_args := [], env := {}) -> Dictionary:
	if path.is_empty():
		return {}
	var args := PackedStringArray([path])
	args.append_array(extra_args)
	return {id = id, name = name, args = args, env = env}


## Git for Windows' bash.exe. Not the bash.exe on PATH: System32\bash.exe is WSL.
static func _git_bash() -> String:
	var dirs: Array[String] = []
	var git := on_path("git.exe")
	if not git.is_empty():
		# git.exe is in <Git>\cmd or <Git>\mingw64\bin.
		dirs.append(git.get_base_dir().get_base_dir())
		dirs.append(git.get_base_dir().get_base_dir().get_base_dir())
	for env in ["ProgramFiles", "ProgramW6432"]:
		if not OS.get_environment(env).is_empty():
			dirs.append(OS.get_environment(env).path_join("Git"))
	if not OS.get_environment("LOCALAPPDATA").is_empty():
		dirs.append(OS.get_environment("LOCALAPPDATA").path_join("Programs/Git"))
	for dir in dirs:
		var bash := _existing(dir.path_join("bin/bash.exe"))
		if not bash.is_empty():
			return bash
	return ""


static func _windows_shells() -> Array:
	var root := OS.get_environment("SystemRoot")
	var sys32 := (root if not root.is_empty() else "C:/Windows").path_join("System32")
	var powershell := on_path("powershell.exe")
	if powershell.is_empty():
		powershell = _existing(sys32.path_join("WindowsPowerShell/v1.0/powershell.exe"))
	var pwsh := on_path("pwsh.exe")
	if pwsh.is_empty() and not OS.get_environment("ProgramFiles").is_empty():
		pwsh = _existing(OS.get_environment("ProgramFiles").path_join("PowerShell/7/pwsh.exe"))
	var cmd := _existing(OS.get_environment("ComSpec"))
	if cmd.is_empty():
		cmd = _existing(sys32.path_join("cmd.exe"))
	var shells: Array = [
		_profile("powershell", "Windows PowerShell", powershell, ["-NoLogo"]),
		_profile("pwsh", "PowerShell", pwsh, ["-NoLogo"]),
		_profile("cmd", "Command Prompt", cmd),
		# CHERE_INVOKING: a login shell stays in the project folder instead of going to $HOME.
		_profile("git-bash", "Git Bash", _git_bash(), ["-l"], {CHERE_INVOKING = "1"}),
		_profile("wsl", "WSL", _existing(sys32.path_join("wsl.exe"))),
	]
	return shells.filter(func(s: Dictionary) -> bool: return not s.is_empty())


## $SHELL first, then the other shells in /etc/shells that exist.
static func _unix_shells() -> Array:
	var paths: Array[String] = []
	var login := OS.get_environment("SHELL")
	paths.append(login if not login.is_empty() else "/bin/bash")
	for line in FileAccess.get_file_as_string("/etc/shells").split("\n"):
		line = line.strip_edges()
		if not line.is_empty() and not line.begins_with("#"):
			paths.append(line)
	var seen := {}
	var files: Array[String] = []
	for path in paths:
		var real := _existing(path)
		if real.is_empty():
			continue
		# /bin/bash and /usr/bin/bash are often the same file.
		var canonical := real
		var output := []
		if OS.execute("realpath", [real], output) == 0 and not output.is_empty():
			canonical = str(output[0]).strip_edges()
		if not seen.has(canonical):
			seen[canonical] = true
			files.append(real)
	var names := {}
	for f in files:
		names[f.get_file()] = names.get(f.get_file(), 0) + 1
	var shells: Array = []
	for f in files:
		var name := f.get_file() if names[f.get_file()] == 1 else "%s (%s)" % [f.get_file(), f]
		shells.append(_profile(f, name, f, ["-l"]))
	return shells


## Installed shells, the platform default first. Does not start processes,
## except realpath on Linux and macOS.
static func detect() -> Array:
	return _windows_shells() if is_windows() else _unix_shells()


## True when WSL has a Linux distribution: wsl.exe exists without one.
## Starts a process; call it from a thread.
static func wsl_has_distro(wsl_path: String) -> bool:
	var output := []
	var code := OS.execute(wsl_path, ["--list", "--quiet"], output, true)
	return code == 0 and not output.is_empty() and not str(output[0]).strip_edges().is_empty()


## Splits a command line into arguments, with "double quotes" grouping.
static func split_command_line(line: String) -> PackedStringArray:
	var args := PackedStringArray()
	var current := ""
	var quoted := false
	var has_token := false
	for c in line:
		if c == "\"":
			quoted = not quoted
			has_token = true
		elif (c == " " or c == "\t") and not quoted:
			if has_token:
				args.append(current)
			current = ""
			has_token = false
		else:
			current += c
			has_token = true
	if has_token:
		args.append(current)
	return args


## The profile for the custom command line setting, or {}.
static func custom_shell(command_line: String) -> Dictionary:
	var args := split_command_line(command_line.strip_edges())
	if args.is_empty():
		return {}
	return {id = "custom", name = "Custom (%s)" % args[0].get_file(), args = args, env = {}}


## How a shell takes a startup command, from its executable's file name.
static func _kind(exe: String) -> String:
	var name := exe.get_file().to_lower().trim_suffix(".exe")
	match name:
		"powershell", "pwsh":
			return "powershell"
		"cmd", "wsl", "fish":
			return name
	return "posix"


## The program and arguments to start a shell profile with. A non-blank
## startup command runs inside the shell, and the shell stays open after it
## exits.
static func command(shell: Dictionary, startup_command: String) -> PackedStringArray:
	var args: PackedStringArray = shell.args.duplicate()
	var startup := startup_command.strip_edges()
	if startup.is_empty():
		return args
	var exe := args[0]
	match _kind(exe):
		"powershell":
			args.append_array(["-NoExit", "-Command", startup])
		"cmd":
			args.append_array(["/K", startup])
		"fish":
			args.append_array(["-C", startup])
		"wsl":
			args.append_array(["-e", "sh", "-lic", startup + "; exec \"${SHELL:-sh}\" -l"])
		_:
			# $0 is the exe argument after the script. $BASH, when set, is the
			# same shell as a POSIX path (Git Bash's $0 is a Windows path).
			args.append_array(["-i", "-c", startup + "; exec \"${BASH:-$0}\" -l", exe])
	return args
