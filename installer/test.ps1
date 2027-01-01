# Installs, starts, updates and removes the program. Meant for GitHub's machines:
# it replaces and then removes any installed copy.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'

$app = "$env:LOCALAPPDATA\Programs\Stryk"
$exe = "$app\stryk.exe"
$shortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Stryk.lnk"
# What versions up to 0.5.0 leave behind, from when the program had another name.
$oldExe = "$app\markdown-editor.exe"
$oldShortcut = "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Markdown Editor.lnk"
$oldKey = 'HKCU:\Software\MarkdownEditor'
$apps = 'HKCU:\Software\RegisteredApplications'
$command = 'HKCU:\Software\Classes\MarkdownEditor.Document\shell\open\command'
$openWith = 'HKCU:\Software\Classes\.md\OpenWithProgids'
# Without -LiteralPath, the star would mean every key.
$menu = 'HKCU:\Software\Classes\*\shell\Stryk'
$folderMenu = 'HKCU:\Software\Classes\Directory\shell\Stryk'
$anyFile = 'HKCU:\Software\Classes\Applications\stryk.exe\shell\open\command'
$env:STRYK_CONFIG = Join-Path ([IO.Path]::GetTempPath()) "stryk-$PID"

function Check([string]$what, [bool]$passed) {
    if (-not $passed) { throw "Failed: $what" }
    Write-Host "ok: $what"
}
function Invoke-Quietly([string]$file, [string[]]$more = @()) {
    $process = Start-Process $file (@('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART') + $more) -PassThru
    if (-not $process.WaitForExit(120000)) { $process.Kill(); throw "$file did not finish" }
    Check "$(Split-Path $file -Leaf) succeeded" ($process.ExitCode -eq 0)
}
function Test-OpenWith {
    (Test-Path $openWith) -and ((Get-Item $openWith).Property -contains 'MarkdownEditor.Document')
}
# The way that Windows' default apps find the program.
function Get-Associations {
    $path = (Get-ItemProperty $apps -ErrorAction Ignore).Stryk
    if ($path -and (Test-Path "HKCU:\$path\FileAssociations")) { Get-ItemProperty "HKCU:\$path\FileAssociations" }
}

Invoke-Quietly $Setup
Check 'program installed' (Test-Path $exe)
Check 'Start menu entry' (Test-Path $shortcut)
Check 'opens files' ((Get-ItemProperty $command).'(default)' -eq "`"$exe`" `"%1`"")
Check 'offered under Open with' (Test-OpenWith)
Check 'offered for every file' ((Get-ItemProperty $anyFile).'(default)' -eq "`"$exe`" `"%1`"")
foreach ($key in $menu, $folderMenu) {
    Check "in the right-click menu: $key" (
        (Get-ItemProperty -LiteralPath "$key\command").'(default)' -eq "`"$exe`" `"%1`"")
}
$types = Get-Associations
Check 'offered as default app' ($types.'.md' -eq 'MarkdownEditor.Document' -and $types.'.txt' -eq 'MarkdownEditor.Text')
# What opens a file without the tick for source code stays as it is, such as what runs a .js file.
function Test-SourceEntry([string]$ending) {
    (Get-Item "HKCU:\Software\Classes\$ending\OpenWithProgids" -ErrorAction Ignore).Property -contains 'Stryk.Source'
}
Check 'no source files without the tick' (
    -not $types.'.rs' -and -not $types.'.js' -and -not (Test-SourceEntry .rs) -and -not (Test-SourceEntry .js))

$running = Start-Process $exe -PassThru
$null = $running.Handle # Keeps the exit code available.
Check 'program starts' ($running.WaitForInputIdle(20000) -and -not $running.HasExited)
Start-Sleep 2
Invoke-Quietly $Setup
Check 'open program closed for the update' ($running.WaitForExit(5000) -and $running.ExitCode -eq 0)

Check 'right-click menu is no double click' ((Get-Item -LiteralPath $menu).Property -contains 'NeverDefault' -and
    (Get-Item -LiteralPath $folderMenu).Property -contains 'NeverDefault')
# What the switch in the settings does.
Remove-Item -LiteralPath $menu, $folderMenu -Recurse
Set-ItemProperty 'HKCU:\Software\Stryk' RightClickMenu off
Invoke-Quietly $Setup
Check 'update leaves the right-click menu switched off' ((Test-Path -LiteralPath $menu, $folderMenu) -notcontains $true)
Invoke-Quietly $Setup '/MERGETASKS=!openfiles'
Check 'another task leaves it switched off too' ((Test-Path -LiteralPath $menu, $folderMenu) -notcontains $true)
Remove-ItemProperty 'HKCU:\Software\Stryk' RightClickMenu
Invoke-Quietly $Setup
Check 'right-click menu back' ((Test-Path -LiteralPath $menu, $folderMenu) -notcontains $false)

# The choices in the setup.
function Get-Opener([string]$ending) {
    (Get-ItemProperty "HKCU:\Software\Classes\$ending" -ErrorAction Ignore).'(default)'
}
Check 'opens no files without the tick' ((Get-Opener .md) -ne 'MarkdownEditor.Document')
Set-Item 'HKCU:\Software\Classes\.md' Other.Document
Invoke-Quietly $Setup '/TASKS=openfiles'
Check 'opens files with the tick' ((Get-Opener .md) -eq 'MarkdownEditor.Document' -and
    (Get-Opener .markdown) -eq 'MarkdownEditor.Document' -and (Get-Opener .txt) -eq 'MarkdownEditor.Text')
Check 'no right-click menu without the tick' ((Test-Path -LiteralPath $menu, $folderMenu) -notcontains $true)
Invoke-Quietly $Setup
Check 'update keeps both choices' ((Get-Opener .md) -eq 'MarkdownEditor.Document' -and
    (Test-Path -LiteralPath $menu, $folderMenu) -notcontains $true)
Invoke-Quietly $Setup '/TASKS=rightclick'
Check 'files given back' ((Get-Opener .md) -eq 'Other.Document' -and -not (Get-Opener .txt))
Check 'right-click menu with the tick' ((Test-Path -LiteralPath $menu, $folderMenu) -notcontains $false)
$null = New-Item 'HKCU:\Software\Classes\.css' -Value Other.Sheet -Force
# Versions before 0.77.1 wrote this.
Set-ItemProperty 'HKCU:\Software\Stryk\Capabilities\FileAssociations' .bat Stryk.Source
$null = New-Item 'HKCU:\Software\Classes\.bat\OpenWithProgids' -Force
Set-ItemProperty 'HKCU:\Software\Classes\.bat\OpenWithProgids' Stryk.Source ''
Invoke-Quietly $Setup '/TASKS=rightclick,openfiles,opensources'
Check 'opens source files with the tick' ((Get-Opener .rs) -eq 'Stryk.Source' -and (Get-Opener .css) -eq 'Stryk.Source')
$kept = '.bat', '.cmd', '.ps1', '.py', '.html' | ForEach-Object { Get-Opener $_ }
Check 'leaves what runs as it is' ($kept -notcontains 'Stryk.Source')
$types = Get-Associations
Check 'offered for source files' ($types.'.rs' -eq 'Stryk.Source' -and $types.'.js' -eq 'Stryk.Source')
Check 'offered under Open with for source files' ((Test-SourceEntry .rs) -and (Test-SourceEntry .js))
Invoke-Quietly $Setup '/TASKS=rightclick,openfiles'
Check 'source files given back without the tick' ((Get-Opener .css) -eq 'Other.Sheet' -and -not (Get-Opener .rs) -and
    -not (Test-SourceEntry .js) -and -not (Get-Associations).'.js')
Invoke-Quietly $Setup '/TASKS=rightclick,openfiles,opensources'
Check 'not offered as default app for what runs' (-not $types.'.bat' -and -not $types.'.cmd' -and -not $types.'.py')
# With such an entry, Windows asks at a double click instead of running the file.
Check 'not offered under Open with for what runs' (
    (Get-Item 'HKCU:\Software\Classes\.bat\OpenWithProgids' -ErrorAction Ignore).Property -notcontains 'Stryk.Source')

Copy-Item $exe $oldExe
Copy-Item $shortcut $oldShortcut
$null = New-Item "$oldKey\Capabilities" -Force
Set-ItemProperty $apps 'Markdown Editor' 'Software\MarkdownEditor\Capabilities'
$running = Start-Process $oldExe -PassThru
$null = $running.Handle
Check 'program with the old name starts' ($running.WaitForInputIdle(20000) -and -not $running.HasExited)
Start-Sleep 2
Invoke-Quietly $Setup
Check 'program with the old name closed' ($running.WaitForExit(5000) -and $running.ExitCode -eq 0)
Check 'program with the old name removed' (-not (Test-Path $oldExe) -and -not (Test-Path $oldShortcut))
Check 'old name not offered any more' (
    -not (Test-Path $oldKey) -and (Get-Item $apps).Property -notcontains 'Markdown Editor')
Check 'program with the new name still there' ((Test-Path $exe) -and (Test-Path $shortcut) -and (Get-Associations))

Invoke-Quietly "$app\unins000.exe"
# The uninstaller finishes in a copy of itself.
for ($i = 0; $i -lt 50 -and (Test-Path $app); $i++) { Start-Sleep -Milliseconds 200 }
Check 'program removed' (-not (Test-Path $app))
Check 'Start menu entry removed' (-not (Test-Path $shortcut))
Check 'files given back at the end' ((Get-Opener .md) -eq 'Other.Document' -and -not (Get-Opener .txt))
Check 'source files given back at the end' ((Get-Opener .css) -eq 'Other.Sheet' -and -not (Get-Opener .rs))
Check 'no keys left for source files' (-not (Test-Path 'HKCU:\Software\Classes\.rs') -and
    -not (Test-Path 'HKCU:\Software\Classes\.css\OpenWithProgids'))
Check 'file type removed' (-not (Test-Path $command) -and -not (Test-OpenWith))
Check 'right-click menu removed' (
    (Test-Path -LiteralPath $menu, $folderMenu) -notcontains $true -and -not (Test-Path $anyFile))
Check 'default app removed' (-not (Get-Associations) -and -not (Test-Path 'HKCU:\Software\Stryk'))
