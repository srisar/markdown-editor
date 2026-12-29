; Builds the installer with Inno Setup 6:
;   ISCC.exe /DAppVersion=0.1.0 installer\stryk.iss
; Build the program first with: cargo build --release
#ifndef AppVersion
  #error Pass the version with /DAppVersion=1.2.3
#endif
#define AppName "Stryk"
#define AppExe "stryk.exe"
; What the program was called up to version 0.5.0.
#define OldName "Markdown Editor"
#define OldExe "markdown-editor.exe"
; From the old name. Windows keeps the user's choice under these, so another name would undo it.
#define FileType "MarkdownEditor.Document"
#define TextType "MarkdownEditor.Text"
#define Capabilities "Software\Stryk\Capabilities"

[Setup]
; Never change this: it is how Windows recognises an older version to update.
AppId={{5114E8B1-6BD8-42FC-B45F-9C8FB0562ED5}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Gravitide
AppPublisherURL=https://gravitide.dev
AppSupportURL=https://github.com/srisar/stryk/issues
AppUpdatesURL=https://github.com/srisar/stryk/releases/latest
AppCopyright=Copyright (c) 2026 Gravitide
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
OutputBaseFilename=stryk-{#AppVersion}-setup

[Tasks]
Name: desktopicon; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "Licence.txt"; Flags: ignoreversion
Source: "..\THIRD-PARTY.txt"; DestDir: "{app}"; DestName: "Other licences.txt"; Flags: ignoreversion
Source: "..\vendor\scintilla\License.txt"; DestDir: "{app}"; DestName: "Scintilla licence.txt"; Flags: ignoreversion
Source: "..\vendor\lexilla\License.txt"; DestDir: "{app}"; DestName: "Lexilla licence.txt"; Flags: ignoreversion
Source: "..\vendor\tabler\LICENSE"; DestDir: "{app}"; DestName: "Tabler Icons licence.txt"; Flags: ignoreversion

[InstallDelete]
Type: files; Name: "{app}\{#OldExe}"
Type: files; Name: "{autoprograms}\{#OldName}.lnk"
Type: files; Name: "{autodesktop}\{#OldName}.lnk"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: none; ValueName: "{#OldName}"; Flags: deletevalue
Root: HKA; Subkey: "Software\MarkdownEditor"; ValueType: none; Flags: deletekey
; Offers the program under "Open with" and in Windows' default apps, without changing which program opens these
; files. src/default_app.rs writes the same for a copy that isn't installed.
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "{#Capabilities}"; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Stryk"; Flags: uninsdeletekey
Root: HKA; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "Edits markdown, text and source code"
Root: HKA; Subkey: "{#Capabilities}"; ValueType: string; ValueName: "ApplicationIcon"; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\{#FileType}"; ValueType: string; ValueData: "Markdown document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#FileType}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Markdown document"
Root: HKA; Subkey: "Software\Classes\{#FileType}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\{#FileType}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "Software\Classes\{#FileType}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\{#TextType}"; ValueType: string; ValueData: "Text document"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#TextType}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Text document"
Root: HKA; Subkey: "Software\Classes\{#TextType}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\{#TextType}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "Software\Classes\{#TextType}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".md"; ValueData: "{#FileType}"
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".markdown"; ValueData: "{#FileType}"
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".txt"; ValueData: "{#TextType}"
Root: HKA; Subkey: "Software\Classes\.txt\OpenWithProgids"; ValueType: string; ValueName: "{#TextType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
; The right-click menus of every file and folder. The first line of each removes it with the program, also if it was
; switched on later.
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; Flags: dontcreatekey uninsdeletekey
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueData: "Open with {#AppName}"; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueName: "NeverDefault"; ValueData: ""; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; Flags: dontcreatekey uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueData: "Open with {#AppName}"; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueName: "NeverDefault"; ValueData: ""; Check: IsMenuWanted
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""; Check: IsMenuWanted

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
// Not if the user has switched it off in Stryk's settings, see src/default_app.rs.
function IsMenuWanted: Boolean;
var
  Switch: String;
begin
  Result := not (RegQueryStringValue(HKA, 'Software\Stryk', 'RightClickMenu', Switch) and (Switch = 'off'));
end;
