; Builds the installer with Inno Setup 6:
;   ISCC.exe /DAppVersion=0.1.0 installer\markdown-editor.iss
; Build the program first with: cargo build --release
#ifndef AppVersion
  #error Pass the version with /DAppVersion=1.2.3
#endif
#define AppName "Markdown Editor"
#define AppExe "markdown-editor.exe"
#define FileType "MarkdownEditor.Document"

[Setup]
; Never change this: it is how Windows recognises an older version to update.
AppId={{5114E8B1-6BD8-42FC-B45F-9C8FB0562ED5}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
VersionInfoVersion={#AppVersion}
; Installs for the current user only, so no administrator rights are needed.
PrivilegesRequired=lowest
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 10 version 1703, for the font with the icons.
MinVersion=10.0.15063
ChangesAssociations=yes
WizardStyle=modern
UninstallDisplayName={#AppName}
UninstallDisplayIcon={app}\{#AppExe}
SetupIconFile=..\assets\app.ico
OutputDir=..\target\installer
OutputBaseFilename=markdown-editor-{#AppVersion}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\vendor\scintilla\License.txt"; DestDir: "{app}"; DestName: "Scintilla licence.txt"; Flags: ignoreversion
Source: "..\vendor\tabler\LICENSE"; DestDir: "{app}"; DestName: "Tabler Icons licence.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; Offers the program under "Open with", without changing which program opens these files.
Root: HKA; Subkey: "Software\Classes\{#FileType}"; ValueType: string; ValueData: "Markdown document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#FileType}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Markdown document"
Root: HKA; Subkey: "Software\Classes\{#FileType}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "Software\Classes\{#FileType}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
