# Builds the plugin, the settings program with the plugin inside, and the files of a release in dist\:
#   ViceLights-<version>.zip   the mod, for Palm and other launchers: a plugins folder, nothing to run
#   ViceLights.exe             the settings program, a file of its own
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Set-Location $root
$version = [regex]::Match((Get-Content plugin\Cargo.toml -Raw), 'version = "([^"]+)"').Groups[1].Value

# Panics name their source file: without this the release would tell where this computer keeps them.
# The encoded form takes paths with spaces; cargo then reads no RUSTFLAGS, so those are added here.
$flags = if ($env:CARGO_ENCODED_RUSTFLAGS) { $env:CARGO_ENCODED_RUSTFLAGS -split [char]0x1f } elseif ($env:RUSTFLAGS) { -split $env:RUSTFLAGS } else { @() }
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { "$env:USERPROFILE\.rustup" }
$flags += "--remap-path-prefix=$cargoHome=cargo", "--remap-path-prefix=$rustupHome=rustup", "--remap-path-prefix=$root=vice-lights"

function Assert-NoPrivatePath($file) {
    $bytes = [Text.Encoding]::GetEncoding(28591) # one character for each byte
    $all = $bytes.GetString([IO.File]::ReadAllBytes($file))
    foreach ($path in $env:USERPROFILE, $env:USERPROFILE.Replace('\', '/'), $env:USERPROFILE.Replace('\', '\\')) {
        foreach ($form in [Text.Encoding]::UTF8, [Text.Encoding]::Unicode) {
            if ($all.IndexOf($bytes.GetString($form.GetBytes($path)), [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$file contains the path of the user's own folder" }
        }
    }
}

$before = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
    cargo build --release -p vice-lights-plugin --lib
    if ($LASTEXITCODE) { exit 1 }
    $dll = Get-ChildItem target\release -Recurse -Filter ViceLights.dll | Sort-Object LastWriteTime | Select-Object -Last 1
    Assert-NoPrivatePath $dll.FullName
    $env:VICE_LIGHTS_PLUGIN = $dll.FullName
    cargo build --release -p vice-lights-app
    if ($LASTEXITCODE) { exit 1 }
} finally {
    $env:VICE_LIGHTS_PLUGIN = $null
    $env:CARGO_ENCODED_RUSTFLAGS = $before
}
$exe = Get-ChildItem target\release -Recurse -Filter ViceLights.exe | Sort-Object LastWriteTime | Select-Object -Last 1
Assert-NoPrivatePath $exe.FullName

$dist = Join-Path $root dist
$stage = Join-Path $dist mod
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
$own = New-Item -ItemType Directory "$stage\plugins\ViceLights"
Copy-Item $dll.FullName "$stage\plugins\ViceLights.asi"
Copy-Item engine\src\ViceLights.ini "$stage\plugins\"
Copy-Item vendor\icue\iCUESDK.x64_2019.dll $own
Copy-Item vendor\icue\LICENSE.txt "$own\LICENSE-iCUE-SDK.txt"
Copy-Item LICENSE "$own\LICENSE.txt"
$zip = "$dist\ViceLights-$version.zip"
Compress-Archive "$stage\plugins" $zip -Force
# A program that is open cannot be replaced, but it can be renamed. What is left of earlier times goes once it is closed.
Get-ChildItem $dist -Filter 'ViceLights.old*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
if (Test-Path "$dist\ViceLights.exe") { Rename-Item "$dist\ViceLights.exe" "ViceLights.old-$(Get-Date -Format HHmmss).exe" }
Copy-Item $exe.FullName "$dist\ViceLights.exe"
Get-ChildItem $dist -Filter 'ViceLights.old*.exe' | Remove-Item -Force -ErrorAction SilentlyContinue
# The runners that have the plugin get the new one at once. While the game runs it is in use: then it says so.
# Not with VICE_LIGHTS_HOME set, as in tests: that is another set of runners.
if (-not $env:VICE_LIGHTS_HOME) {
    $update = Start-Process "$dist\ViceLights.exe" -ArgumentList '--update' -Wait -PassThru -NoNewWindow
    if ($update.ExitCode) { 'NOT UPDATED in a runner: close the game, then run dist\ViceLights.exe --update' } else { 'plugin in the runners is up to date' }
}
Get-Item $zip, "$dist\ViceLights.exe" | ForEach-Object { '{0} {1:N0} KB' -f $_.Name, ($_.Length / 1KB) }
