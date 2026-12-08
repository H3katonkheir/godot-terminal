# Builds the native library and copies it into addons/editor_terminal/bin.
# Usage: tools/build.ps1 [-Debug]
param([switch]$Debug)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$profile = if ($Debug) { 'debug' } else { 'release' }
Push-Location (Join-Path $root 'rust')
try {
    if ($Debug) { cargo build } else { cargo build --release }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }
} finally { Pop-Location }

$bin = Join-Path $root 'addons/editor_terminal/bin'
New-Item -ItemType Directory -Force $bin | Out-Null
$target = Join-Path $root "rust/target/$profile"
if ($IsMacOS) {
    Copy-Item (Join-Path $target 'libeditor_terminal.dylib') (Join-Path $bin 'libeditor_terminal.macos.dylib')
} elseif ($IsLinux) {
    $arch = if ((uname -m) -eq 'aarch64') { 'arm64' } else { 'x86_64' }
    Copy-Item (Join-Path $target 'libeditor_terminal.so') (Join-Path $bin "libeditor_terminal.linux.$arch.so")
} else {
    Copy-Item (Join-Path $target 'editor_terminal.dll') (Join-Path $bin 'editor_terminal.windows.x86_64.dll')
}
Write-Host "Copied the $profile library to $bin"
