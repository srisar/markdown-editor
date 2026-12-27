# Installs, starts, updates and removes the program. Meant for GitHub's machines:
# it replaces and then removes any installed copy.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'

$app = "$env:LOCALAPPDATA\Programs\Markdown Editor"
$exe = "$app\markdown-editor.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Markdown Editor.lnk"
$command = 'HKCU:\Software\Classes\MarkdownEditor.Document\shell\open\command'
$openWith = 'HKCU:\Software\Classes\.md\OpenWithProgids'
$env:MARKDOWN_EDITOR_CONFIG = Join-Path ([IO.Path]::GetTempPath()) "mdeditor-$PID"

function Check([string]$what, [bool]$passed) {
    if (-not $passed) { throw "Failed: $what" }
    Write-Host "ok: $what"
}
function Invoke-Quietly([string]$file) {
    $process = Start-Process $file '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$file did not finish" }
    Check "$(Split-Path $file -Leaf) succeeded" ($process.ExitCode -eq 0)
}
function Test-OpenWith {
    (Test-Path $openWith) -and ((Get-Item $openWith).Property -contains 'MarkdownEditor.Document')
}
# The way that Windows' default apps find the program.
function Get-Associations {
    $path = (Get-ItemProperty 'HKCU:\Software\RegisteredApplications' -ErrorAction Ignore).'Markdown Editor'
    if ($path -and (Test-Path "HKCU:\$path\FileAssociations")) { Get-ItemProperty "HKCU:\$path\FileAssociations" }
}

Invoke-Quietly $Setup
Check 'program installed' (Test-Path $exe)
Check 'Start menu entry' (Test-Path $shortcut)
Check 'opens files' ((Get-ItemProperty $command).'(default)' -eq "`"$exe`" `"%1`"")
Check 'offered under Open with' (Test-OpenWith)
$types = Get-Associations
Check 'offered as default app' ($types.'.md' -eq 'MarkdownEditor.Document' -and $types.'.txt' -eq 'MarkdownEditor.Text')

$running = Start-Process $exe -PassThru
$null = $running.Handle # Keeps the exit code available.
Check 'program starts' ($running.WaitForInputIdle(20000) -and -not $running.HasExited)
Start-Sleep 2
Invoke-Quietly $Setup
Check 'open program closed for the update' ($running.WaitForExit(5000) -and $running.ExitCode -eq 0)

Invoke-Quietly "$app\unins000.exe"
# The uninstaller finishes in a copy of itself.
for ($i = 0; $i -lt 50 -and (Test-Path $app); $i++) { Start-Sleep -Milliseconds 200 }
Check 'program removed' (-not (Test-Path $app))
Check 'Start menu entry removed' (-not (Test-Path $shortcut))
Check 'file type removed' (-not (Test-Path $command) -and -not (Test-OpenWith))
Check 'default app removed' (-not (Get-Associations) -and -not (Test-Path 'HKCU:\Software\MarkdownEditor'))
