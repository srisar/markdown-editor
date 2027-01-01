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
#define SourceType "Stryk.Source"
; Every ending of the languages in core/src/languages.rs, in its order. A test in src/default_app.rs compares them.
#define Sources ".bat .cmd .c .cs .csx .cpp .cc .cxx .h .hh .hpp .hxx .ino .inl .ipp .ixx .cmake .css .dart .diff .patch .dockerfile .glsl .vert .frag .comp .geom .tesc .tese .go .groovy .gradle .hs .hlsl .fx .hlsli .html .htm .xhtml .cshtml .jsp .aspx .ini .cfg .conf .properties .inf .reg .editorconfig .gitconfig .gitmodules .env .npmrc .flake8 .java .js .mjs .cjs .jsx .json5 .json .jsonc .geojson .webmanifest .ipynb .babelrc .eslintrc .prettierrc .jl .kt .kts .tex .sty .cls .ltx .less .lua .mk .mak .nim .nims .m .mm .pas .pp .dpr .lpr .dpk .pl .pm .php .phtml .php5 .ps1 .psm1 .psd1 .proto .py .pyw .pyi .pyx .r .rb .rake .gemspec .ru .rs .scala .sc .sbt .scss .sh .bash .zsh .ksh .bashrc .bash_profile .bash_aliases .bash_logout .profile .zshrc .zprofile .zshenv .sql .ddl .dml .svelte .swift .toml .ts .mts .cts .tsx .vb .vbs .bas .frm .vba .vue .xml .svg .xsd .xsl .xslt .xaml .axaml .csproj .vbproj .fsproj .vcxproj .props .targets .plist .resx .config .nuspec .rss .atom .kml .gpx .storyboard .xib .wsdl .manifest .yml .yaml .clang-format .clang-tidy .clangd .zig .zon"
; Those of them that Windows runs, or that open in a browser or as something else than a text. The tick for source code
; leaves these as they are, as a script that opens in an editor doesn't run any more. The program isn't registered
; for them at all: src/default_app.rs says why.
#define Kept ".bat .cmd .ps1 .reg .inf .py .pyw .pl .rb .lua .sh .bash .vbs .html .htm .xhtml .svg .rss .atom .kml .gpx .mts .ipynb .csproj .vbproj .fsproj .vcxproj"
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
Name: rightclick; Description: "Add ""Open with {#AppName}"" to the right-click menu of files and folders"; GroupDescription: "Files and folders:"
Name: openfiles; Description: "Open .md, .markdown and .txt files with {#AppName}"; GroupDescription: "Files and folders:"; Flags: unchecked
Name: opensources; Description: "Open source code files with {#AppName}, such as .rs, .css and .json. Files that run or open in the browser, such as .py and .html, stay as they are"; GroupDescription: "Files and folders:"; Flags: unchecked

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
; Offers the program under "Open with" and in Windows' default apps. Which program opens these files only changes
; with the ticks for it, see SetOpener. src/default_app.rs writes the same for a copy that isn't installed.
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
Root: HKA; Subkey: "Software\Classes\{#SourceType}"; ValueType: string; ValueData: "Source code"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#SourceType}"; ValueType: string; ValueName: "FriendlyTypeName"; ValueData: "Source code"
Root: HKA; Subkey: "Software\Classes\{#SourceType}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#AppExe},0"
Root: HKA; Subkey: "Software\Classes\{#SourceType}\shell\open"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"
Root: HKA; Subkey: "Software\Classes\{#SourceType}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
Root: HKA; Subkey: "Software\Classes\{#SourceType}\ScriptEngine"; ValueType: string; ValueData: "JScript"
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".md"; ValueData: "{#FileType}"
Root: HKA; Subkey: "Software\Classes\.md\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".markdown"; ValueData: "{#FileType}"
Root: HKA; Subkey: "Software\Classes\.markdown\OpenWithProgids"; ValueType: string; ValueName: "{#FileType}"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: ".txt"; ValueData: "{#TextType}"
Root: HKA; Subkey: "Software\Classes\.txt\OpenWithProgids"; ValueType: string; ValueName: "{#TextType}"; ValueData: ""; Flags: uninsdeletevalue
; The same two for each ending of source code, but only with the tick. Or Windows would ask at a double click on a .js
; file, which it runs otherwise.
#define Ending
#define Rest
#sub OfferSource
  #expr Ending = Copy(Rest, 1, Pos(" ", Rest) - 1)
#if Pos(" " + Ending + " ", " " + Kept + " ") == 0
; The first two are for uninstalling, also for what the program wrote itself.
Root: HKA; Subkey: "Software\Classes\{#Ending}"; ValueType: none; Flags: dontcreatekey uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{#Ending}\OpenWithProgids"; ValueType: none; ValueName: "{#SourceType}"; Flags: dontcreatekey uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: string; ValueName: "{#Ending}"; ValueData: "{#SourceType}"; Tasks: opensources
Root: HKA; Subkey: "Software\Classes\{#Ending}\OpenWithProgids"; ValueType: string; ValueName: "{#SourceType}"; ValueData: ""; Tasks: opensources
#else
; Versions before 0.77.1 wrote these.
Root: HKA; Subkey: "{#Capabilities}\FileAssociations"; ValueType: none; ValueName: "{#Ending}"; Flags: deletevalue
Root: HKA; Subkey: "Software\Classes\{#Ending}\OpenWithProgids"; ValueType: none; ValueName: "{#SourceType}"; Flags: deletevalue dontcreatekey
#endif
#endsub
#for {Rest = Sources + " "; Pos(" ", Rest) > 0; Rest = Copy(Rest, Pos(" ", Rest) + 1)} OfferSource
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}"; ValueType: string; ValueName: "FriendlyAppName"; ValueData: "{#AppName}"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Applications\{#AppExe}\shell\open\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""
; The right-click menus of every file and folder. The first line of each removes it with the program, also if it was
; switched on later.
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; Flags: dontcreatekey uninsdeletekey
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueData: "Open with {#AppName}"; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: string; ValueName: "NeverDefault"; ValueData: ""; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; Flags: dontcreatekey uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueData: "Open with {#AppName}"; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\{#AppExe},0"; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: string; ValueName: "NeverDefault"; ValueData: ""; Tasks: rightclick
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}\command"; ValueType: string; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: rightclick
; The same as the switch in Stryk's settings, see src/default_app.rs.
Root: HKA; Subkey: "Software\Stryk"; ValueType: none; ValueName: "RightClickMenu"; Flags: deletevalue; Tasks: rightclick
Root: HKA; Subkey: "Software\Stryk"; ValueType: string; ValueName: "RightClickMenu"; ValueData: "off"; Tasks: not rightclick
Root: HKA; Subkey: "Software\Classes\*\shell\{#AppName}"; ValueType: none; Flags: deletekey; Tasks: not rightclick
Root: HKA; Subkey: "Software\Classes\Directory\shell\{#AppName}"; ValueType: none; Flags: deletekey; Tasks: not rightclick
; Changes nothing by itself. What opens the files is set here, before Windows is told about all of this.
Root: HKA; Subkey: "Software\Stryk"; ValueType: none; AfterInstall: SetOpeners

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; Only the user can change what was chosen in Windows before.
Filename: "ms-settings:defaultapps?registeredAppUser={#AppName}"; Description: "Another program opens some of these files: choose {#AppName} in the settings of Windows"; Flags: shellexec nowait postinstall skipifsilent; Tasks: openfiles or opensources; Check: IsOtherChosen

[Code]
const
  Classes = 'Software\Classes\';
  // What opened the files before, to give it back.
  Before = 'Software\Stryk\Before';
  Choices = 'Software\Microsoft\Windows\CurrentVersion\Explorer\FileExts\';

var
  IsMenuTickSet: Boolean;

// The tick for the right-click menu shows how it is now, as it can be switched in Stryk's settings too. Without this
// it would be as in the last setup.
procedure CurPageChanged(Page: Integer);
var
  Switch: String;
begin
  if (Page <> wpSelectTasks) or IsMenuTickSet then
    exit;
  IsMenuTickSet := True;
  if (ExpandConstant('{param:TASKS|?}') <> '?') or
    (Pos('rightclick', Lowercase(ExpandConstant('{param:MERGETASKS|}'))) > 0) then
    exit;
  if RegQueryStringValue(HKA, 'Software\Stryk', 'RightClickMenu', Switch) and (Switch = 'off') then
    WizardSelectTasks('!rightclick')
  else
    WizardSelectTasks('rightclick');
end;

// Has the program open the files with this ending, or gives them back to what opened them before.
procedure SetOpener(Ending, Kind, Task: String);
var
  Now, Old: String;
  IsOurs: Boolean;
begin
  if not RegQueryStringValue(HKA, Classes + Ending, '', Now) then
    Now := '';
  IsOurs := CompareText(Now, Kind) = 0;
  if not IsUninstaller and WizardIsTaskSelected(Task) then begin
    if IsOurs then
      exit;
    RegWriteStringValue(HKA, Before, Ending, Now);
    RegWriteStringValue(HKA, Classes + Ending, '', Kind);
  end else if IsOurs then begin
    if RegQueryStringValue(HKA, Before, Ending, Old) and (Old <> '') then
      RegWriteStringValue(HKA, Classes + Ending, '', Old)
    else
      RegDeleteValue(HKA, Classes + Ending, '');
    if Task = 'opensources' then begin
      RegDeleteValue(HKA, Classes + Ending + '\OpenWithProgids', Kind);
      RegDeleteValue(HKA, '{#Capabilities}\FileAssociations', Ending);
    end;
  end;
end;

// The endings that the tick for source code is about.
function SourceEndings: TStringList;
var
  Kept: TStringList;
  I: Integer;
begin
  Result := TStringList.Create;
  Result.Delimiter := ' ';
  Result.DelimitedText := '{#Sources}';
  Kept := TStringList.Create;
  Kept.Delimiter := ' ';
  Kept.DelimitedText := '{#Kept}';
  for I := Result.Count - 1 downto 0 do
    if Kept.IndexOf(Result[I]) >= 0 then
      Result.Delete(I);
  Kept.Free;
end;

// The other endings are those in src/default_app.rs.
procedure SetOpeners;
var
  Sources: TStringList;
  I: Integer;
begin
  SetOpener('.md', '{#FileType}', 'openfiles');
  SetOpener('.markdown', '{#FileType}', 'openfiles');
  SetOpener('.txt', '{#TextType}', 'openfiles');
  Sources := SourceEndings;
  for I := 0 to Sources.Count - 1 do
    SetOpener(Sources[I], '{#SourceType}', 'opensources');
  Sources.Free;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    SetOpeners;
end;

// Whether another program was chosen in Windows. That comes before what a setup writes. Newer versions of Windows 11
// have it in a second place.
function IsChosen(Ending, Kind: String): Boolean;
var
  Chosen: String;
begin
  if not RegQueryStringValue(HKCU, Choices + Ending + '\UserChoiceLatest\ProgId', 'ProgId', Chosen) then
    if not RegQueryStringValue(HKCU, Choices + Ending + '\UserChoice', 'ProgId', Chosen) then
      Chosen := Kind;
  Result := CompareText(Chosen, Kind) <> 0;
end;

function IsOtherChosen: Boolean;
var
  Sources: TStringList;
  I: Integer;
begin
  Result := WizardIsTaskSelected('openfiles') and (IsChosen('.md', '{#FileType}') or
    IsChosen('.markdown', '{#FileType}') or IsChosen('.txt', '{#TextType}'));
  if Result or not WizardIsTaskSelected('opensources') then
    exit;
  Sources := SourceEndings;
  for I := 0 to Sources.Count - 1 do
    Result := Result or IsChosen(Sources[I], '{#SourceType}');
  Sources.Free;
end;
