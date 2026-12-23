# Makes or renews the draft of the release from what tools\build.ps1 built. A version that is out stays as it is.
# With -Notes it only shows the notes.
param([switch]$Notes)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$version = [regex]::Match((Get-Content plugin\Cargo.toml -Raw), 'version = "([^"]+)"').Groups[1].Value
$section = [regex]::Match((Get-Content CHANGELOG.md -Raw), "(?ms)^## $([regex]::Escape($version))\r?\n(.+?)(?=^## |\z)")
if (-not $section.Success) { throw "CHANGELOG.md has no section $version" }
$text = @"
Vice Lights lights up your PC and your room with GTA VI: police lights, ambilight, music and more on Corsair, OpenRGB, DualSense, Philips Hue and Home Assistant. [Try it in your browser](https://corgan2222.github.io/vice-lights/).

**Install:** give ``ViceLights-$version.zip`` to your mod manager, or open ``ViceLights.exe`` and click Install. More in the [README](https://github.com/corgan2222/vice-lights#set-it-up).

## New in $version

$($section.Groups[1].Value.Trim())
"@
if ($Notes) { return $text }

$tag = "v$version"
$known = gh release list --limit 100 --json tagName,isDraft | ConvertFrom-Json | Where-Object tagName -eq $tag
if ($LASTEXITCODE) { exit 1 }
if ($known -and -not $known.isDraft) { "$tag is out. The next draft comes with a new version in plugin\Cargo.toml."; exit }

$zip = "dist\ViceLights-$version.zip"
Get-FileHash $zip, dist\ViceLights.exe | ForEach-Object { '{0}  {1}' -f $_.Hash.ToLower(), (Split-Path $_.Path -Leaf) } | Set-Content dist\SHA256SUMS.txt
$text | Set-Content dist\notes.md
if ($known) { gh release edit $tag --target $env:GITHUB_SHA --notes-file dist\notes.md }
else { gh release create $tag --draft --target $env:GITHUB_SHA --title "Vice Lights $tag" --notes-file dist\notes.md }
if ($LASTEXITCODE) { exit 1 }
gh release upload $tag --clobber $zip dist\ViceLights.exe dist\SHA256SUMS.txt
exit $LASTEXITCODE
