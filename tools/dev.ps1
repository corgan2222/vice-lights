# For work on the mod: builds the plugin and swaps it in the running game, without a restart.
# ViceHook loads plugins of its mods folder from copies and can load them again; VISE cannot. So the plugin moves
# there, once with the game closed. tools\build.ps1 puts it back into plugins, as players have it.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
cargo build --release -p vice-lights-plugin --lib
if ($LASTEXITCODE) { exit 1 }

$runner = "$env:LOCALAPPDATA\vodka"
if (-not (Test-Path "$runner\mods\ViceHook.dll")) { 'ViceHook is not in the runner'; exit 1 }
$vise = "$runner\plugins\ViceLights.asi"
if (Test-Path $vise) {
    try { Remove-Item $vise -Force } catch { 'The game holds the copy in plugins. Close it once and run this again; from then on no restart is needed.'; exit 1 }
}
Copy-Item target\release\ViceLights.dll "$runner\mods\ViceLights.asi" -Force
if (-not (Get-Process vodka -ErrorAction SilentlyContinue)) { 'Ready. The game loads it at its next start.'; exit }

$log = "$runner\mods\ViceHook.log"
$before = @(Get-Content $log).Count
Set-Content "$runner\mods\ViceConsole.run" 'reload'
foreach ($i in 1..60) {
    Start-Sleep -Milliseconds 500
    $new = @(Get-Content $log | Select-Object -Skip $before)
    $said = $new -match 'ViceLights\.asi|Vice Lights: loaded'
    if ($said -match 'Vice Lights: loaded') { break }
}
Remove-Item "$runner\mods\ViceConsole.run" -ErrorAction SilentlyContinue
$said
if ($said -match 'Vice Lights: loaded') { 'Swapped in the running game.' } else { 'NOT swapped: see ViceHook.log'; exit 1 }
