//! Opening files with this program from the rest of Windows. Only the user can choose that, on a page of
//! Windows' own settings. A program can say which files it opens, and show that page.
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{MB_ICONWARNING, MessageBoxW, SW_SHOWNORMAL};
use windows::core::{Error, HSTRING, PWSTR, Result, w};

use mdcore::languages::LANGUAGES;

/// The files that aren't source code. The program is offered for these and for `source_endings`.
pub const ENDINGS: [&str; 3] = [".md", ".markdown", ".txt"];

/// Source files that Windows runs, or that open in a browser or as something else than a text. The program isn't
/// registered for them at all: one button on the page of Windows' settings gives a program all files that are listed
/// there, and with just an entry under "Open with", Windows asks at a double click instead of running a script. The
/// right-click menu and "Choose another app" have the program for every file.
const KEPT: [&str; 27] = [
    ".bat", ".cmd", ".ps1", ".reg", ".inf", ".py", ".pyw", ".pl", ".rb", ".lua", ".sh", ".bash", ".vbs", ".html",
    ".htm", ".xhtml", ".svg", ".rss", ".atom", ".kml", ".gpx", ".mts", ".ipynb", ".csproj", ".vbproj", ".fsproj",
    ".vcxproj",
];

const APP: &str = "Stryk";
const EXE: &str = "stryk.exe";
// From the program's old name. Windows keeps the user's choice under these, so another name would undo it.
const MARKDOWN: &str = "MarkdownEditor.Document";
const TEXT: &str = "MarkdownEditor.Text";
const SOURCE: &str = "Stryk.Source";
const CAPABILITIES: &str = r"Software\Stryk\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";
/// Says that the user doesn't want the entry in the right-click menu, so that a setup doesn't bring it back.
const MENU_SWITCH: &str = "RightClickMenu";

/// The endings of all languages. To Windows, a name such as `.editorconfig` is one too.
fn source_endings() -> impl Iterator<Item = String> {
    LANGUAGES.iter().flat_map(|language| {
        let names = language.names.iter().filter(|name| name.starts_with('.')).map(|name| name.to_string());
        language.ends.iter().map(|end| format!(".{end}")).chain(names)
    })
}

/// What the registry has to say for the program at `exe`: keys, names and values.
fn entries(exe: &Path) -> Vec<(String, String, String)> {
    let exe = exe.display();
    let mut entries = vec![
        (REGISTERED.to_string(), APP, CAPABILITIES.to_string()),
        (CAPABILITIES.to_string(), "ApplicationName", APP.to_string()),
        (CAPABILITIES.to_string(), "ApplicationDescription", "Edits markdown, text and source code".to_string()),
        (CAPABILITIES.to_string(), "ApplicationIcon", format!("{exe},0")),
    ];
    for (kind, name) in [(MARKDOWN, "Markdown document"), (TEXT, "Text document"), (SOURCE, "Source code")] {
        let key = format!(r"Software\Classes\{kind}");
        entries.extend([
            (key.clone(), "", name.to_string()),
            (key.clone(), "FriendlyTypeName", name.to_string()),
            (format!(r"{key}\DefaultIcon"), "", format!("{exe},0")),
            (format!(r"{key}\shell\open"), "FriendlyAppName", APP.to_string()),
            (format!(r"{key}\shell\open\command"), "", format!("\"{exe}\" \"%1\"")),
        ]);
    }
    // With this, "Choose another app" has the program for every file.
    let key = format!(r"Software\Classes\Applications\{EXE}");
    entries.push((key.clone(), "FriendlyAppName", APP.to_string()));
    entries.push((format!(r"{key}\shell\open\command"), "", format!("\"{exe}\" \"%1\"")));
    // Without this, `cscript` doesn't run a `.js` file that is opened by the program.
    entries.push((format!(r"Software\Classes\{SOURCE}\ScriptEngine"), "", "JScript".to_string()));
    let mut entries: Vec<_> = entries.into_iter().map(|(key, name, value)| (key, name.to_string(), value)).collect();
    let kinds = ENDINGS.map(|ending| (ending.to_string(), if ending == ".txt" { TEXT } else { MARKDOWN }));
    for (ending, kind) in kinds.into_iter().chain(source_endings().map(|ending| (ending, SOURCE))) {
        if !KEPT.contains(&ending.as_str()) {
            entries.push((format!(r"Software\Classes\{ending}\OpenWithProgids"), kind.to_string(), String::new()));
            entries.push((format!(r"{CAPABILITIES}\FileAssociations"), ending, kind.to_string()));
        }
    }
    entries
}

/// The entries in the right-click menus of every file and folder. `base` is "Software", or another place for tests.
fn menu_keys(base: &str) -> [String; 2] {
    ["*", "Directory"].map(|kind| format!(r"{base}\Classes\{kind}\shell\{APP}"))
}

fn menu_entries(base: &str, exe: &Path) -> Vec<(String, &'static str, String)> {
    let exe = exe.display();
    let entries = |key: String| {
        [
            (key.clone(), "", format!("Open with {APP}")),
            (key.clone(), "Icon", format!("{exe},0")),
            // Or a double click on a folder, or on a file that no program opens, could open it here.
            (key.clone(), "NeverDefault", String::new()),
            (format!(r"{key}\command"), "", format!("\"{exe}\" \"%1\"")),
        ]
    };
    menu_keys(base).into_iter().flat_map(entries).collect()
}

fn is_in_menu(base: &str) -> bool {
    menu_keys(base).iter().all(|key| {
        let command = read(&format!(r"{key}\command"), "");
        command.as_deref().and_then(program).is_some_and(|exe| exe.is_file())
    })
}

fn write_menu(base: &str, exe: &Path, on: bool) -> Result<()> {
    let switch = format!(r"{base}\{APP}");
    if on {
        for (key, name, value) in menu_entries(base, exe) {
            write(&key, name, &value)?;
        }
        return remove(unsafe {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(switch), &HSTRING::from(MENU_SWITCH))
        });
    }
    write(&switch, MENU_SWITCH, "off")?;
    for key in menu_keys(base) {
        remove(unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)) })?;
    }
    Ok(())
}

/// What wasn't there doesn't have to be removed.
fn remove(result: WIN32_ERROR) -> Result<()> {
    if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok() }
}

/// Whether the right-click menus of files and folders in Windows have "Open with Stryk".
pub fn in_menu() -> bool {
    is_in_menu("Software")
}

pub fn set_in_menu(on: bool) -> Result<()> {
    write_menu("Software", &installed()?, on)?;
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

/// Writes text into the registry of the current user.
fn write(key: &str, name: &str, value: &str) -> Result<()> {
    let units: Vec<u16> = value.encode_utf16().chain([0]).collect();
    let (data, size) = (units.as_ptr().cast(), size_of_val(units.as_slice()) as u32);
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, Some(data), size) }.ok()
}

/// Reads text from the registry of the current user.
fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let (mut units, mut size) = ([0u16; 1024], 2048);
    let to = Some(units.as_mut_ptr().cast());
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut size)) }.ok().ok()?;
    let end = units.iter().position(|unit| *unit == 0)?;
    Some(String::from_utf16_lossy(&units[..end]))
}

/// Takes away what offered the program under its old name.
fn remove_old_name() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(REGISTERED), w!("Markdown Editor"));
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, w!(r"Software\MarkdownEditor"));
    }
}

/// The program in a command such as `"C:\a.exe" "%1"`.
fn program(command: &str) -> Option<PathBuf> {
    Some(PathBuf::from(command.strip_prefix('"')?.split_once('"')?.0))
}

/// The program that opens files. Another copy that is there already stays the one, such as an installed one. One with
/// the old name doesn't.
fn installed() -> Result<PathBuf> {
    let command = read(&format!(r"Software\Classes\{MARKDOWN}\shell\open\command"), "");
    match command.as_deref().and_then(program).filter(|exe| exe.ends_with(EXE) && exe.is_file()) {
        Some(exe) => Ok(exe),
        None => std::env::current_exe().map_err(Error::from),
    }
}

/// Tells Windows which files the program opens, and shows the page where the user can choose it for them.
pub fn choose(owner: HWND) -> Result<()> {
    for (key, name, value) in entries(&installed()?) {
        write(&key, &name, &value)?;
    }
    for ending in KEPT {
        // Versions before 0.77.1 wrote these.
        let places = [
            (format!(r"{CAPABILITIES}\FileAssociations"), ending),
            (format!(r"Software\Classes\{ending}\OpenWithProgids"), SOURCE),
        ];
        for (key, name) in places {
            let (key, name) = (HSTRING::from(key), HSTRING::from(name));
            remove(unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name) })?;
        }
    }
    remove_old_name();
    unsafe {
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        // Older versions of Windows show the page for all programs.
        let page = w!("ms-settings:defaultapps?registeredAppUser=Stryk");
        let result = ShellExecuteW(Some(owner), w!("open"), page, None, None, SW_SHOWNORMAL);
        // Anything up to 32 is an error.
        if result.0 as usize > 32 { Ok(()) } else { Err(Error::from_thread()) }
    }
}

/// The same, with a message if that doesn't work.
pub fn choose_or_tell(owner: HWND) {
    if let Err(error) = choose(owner) {
        let text = HSTRING::from(format!("Can't show the settings of Windows: {error}"));
        unsafe { MessageBoxW(Some(owner), &text, w!("Stryk"), MB_ICONWARNING) };
    }
}

/// The name of the program that opens files with this ending now, if there is one.
pub fn current(ending: &str) -> Option<String> {
    let ask = |what: ASSOCSTR| {
        let (mut units, mut len) = ([0u16; 512], 512);
        let text = PWSTR(units.as_mut_ptr());
        // Without a program, this would be the window that asks for one.
        let flags = ASSOCF_NOTRUNCATE | ASSOCF_INIT_IGNOREUNKNOWN;
        unsafe { AssocQueryStringW(flags, what, &HSTRING::from(ending), None, Some(text), &mut len) }.ok().ok()?;
        let end = units.iter().position(|unit| *unit == 0)?;
        Some(String::from_utf16_lossy(&units[..end])).filter(|text| !text.is_empty())
    };
    ask(ASSOCSTR_FRIENDLYAPPNAME)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ending_leads_to_the_program() {
        let entries = entries(Path::new(r"C:\My apps\stryk.exe"));
        let find = |key: &str, name: &str| {
            let found: Vec<_> = entries.iter().filter(|entry| entry.0 == key && entry.1 == name).collect();
            assert_eq!(found.len(), 1, "{key} {name}");
            found[0].2.clone()
        };
        let capabilities = find(REGISTERED, APP);
        for ending in ENDINGS.into_iter().chain([".rs", ".js", ".editorconfig"]) {
            let kind = find(&format!(r"{capabilities}\FileAssociations"), ending);
            assert_eq!(find(&format!(r"Software\Classes\{ending}\OpenWithProgids"), &kind), "");
            let command = find(&format!(r"Software\Classes\{kind}\shell\open\command"), "");
            assert_eq!(command, r#""C:\My apps\stryk.exe" "%1""#);
        }
    }

    #[test]
    fn what_windows_runs_is_left_alone() {
        for (key, name, _) in entries(Path::new("stryk.exe")) {
            let is_kept = |ending: &&str| name == **ending || key.contains(&format!(r"\{ending}\"));
            assert!(!KEPT.iter().any(|ending| is_kept(&ending)), "{key} | {name}");
        }
    }

    #[test]
    fn the_installer_writes_the_same() {
        let script = include_str!("../installer/stryk.iss");
        let quoted = |text: &str| text.replace('"', "\"\"");
        let exe = Path::new(r"{app}\{#AppExe}");
        // The source files are in a loop there.
        let listed = |name: &str| -> Vec<&str> {
            let start = format!("#define {name} \"");
            let line = script.lines().find_map(|line| line.strip_prefix(&start)).unwrap();
            line.trim_end_matches('"').split(' ').collect()
        };
        let sources: Vec<String> = source_endings().collect();
        assert_eq!(listed("Sources"), sources, "write this there: {}", sources.join(" "));
        assert_eq!(listed("Kept"), KEPT);
        assert!(KEPT.iter().all(|ending| sources.iter().any(|source| source == ending)));
        // Those are taken out of the list again.
        let skipped = "#if Pos(\" \" + Ending + \" \", \" \" + Kept + \" \") == 0";
        assert!(script.lines().any(|line| line.trim() == skipped));
        let menu = menu_entries("Software", exe).into_iter().map(|(key, name, value)| (key, name.to_string(), value));
        for (key, name, value) in entries(exe).into_iter().chain(menu) {
            let source = sources.iter().find(|ending| **ending == name || key.contains(&format!(r"\{ending}\")));
            let (key, name) = match source {
                Some(ending) => {
                    (key.replace(&format!(r"\{ending}\"), r"\{#Ending}\"), name.replace(ending, "{#Ending}"))
                }
                None => (key, name),
            };
            let line = script.lines().find(|line| {
                let line = line.replace("{#FileType}", MARKDOWN).replace("{#TextType}", TEXT);
                let line = line.replace("{#SourceType}", SOURCE);
                let line = line.replace("{#Capabilities}", CAPABILITIES).replace("{#AppName}", APP);
                let line = line.replace(r"Applications\{#AppExe}", &format!(r"Applications\{EXE}"));
                let has_name = if name.is_empty() {
                    !line.contains("ValueName:")
                } else {
                    line.contains(&format!("ValueName: \"{name}\";"))
                };
                has_name
                    && line.contains(&format!("Subkey: \"{key}\";"))
                    && line.contains(&format!("ValueData: \"{}\"", quoted(&value)))
            });
            assert!(line.is_some(), "{key} | {name} | {value}");
        }
        // With a tick, the setup makes the program the one that opens these files.
        for ending in ENDINGS {
            let kind = if ending == ".txt" { "{#TextType}" } else { "{#FileType}" };
            assert!(script.contains(&format!("SetOpener('{ending}', '{kind}', 'openfiles');")), "{ending}");
        }
    }

    #[test]
    fn what_is_written_can_be_read() {
        let key = format!(r"Software\Stryk test {}", std::process::id());
        write(&key, "Name", "Größe").unwrap();
        assert_eq!((read(&key, "Name").as_deref(), read(&key, "Other")), (Some("Größe"), None));
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&key)) }.ok().unwrap();
        assert_eq!(read(&key, "Name"), None);
    }

    #[test]
    fn the_right_click_menu_can_be_switched() {
        // In a place of its own, as the menu of this computer is the user's.
        let base = format!(r"Software\Stryk test menu {}", std::process::id());
        let exe = std::env::current_exe().unwrap();
        assert!(!is_in_menu(&base));
        write_menu(&base, &exe, true).unwrap();
        assert!(is_in_menu(&base));
        let keys = ["*", "Directory"].map(|kind| format!(r"{base}\Classes\{kind}\shell\Stryk"));
        for key in &keys {
            assert_eq!(read(key, "").as_deref(), Some("Open with Stryk"));
            assert_eq!(read(&format!(r"{key}\command"), ""), Some(format!("\"{}\" \"%1\"", exe.display())));
            // Without this, a double click on a folder, or on a file that no program opens, could open it here.
            assert_eq!(read(key, "NeverDefault").as_deref(), Some(""));
        }
        assert_eq!(read(&format!(r"{base}\Stryk"), "RightClickMenu"), None);

        // The next setup has to know that it isn't wanted.
        write_menu(&base, &exe, false).unwrap();
        assert!(!is_in_menu(&base));
        assert_eq!(keys.map(|key| read(&key, "")), [None, None]);
        assert_eq!(read(&format!(r"{base}\Stryk"), "RightClickMenu").as_deref(), Some("off"));
        // Twice does no harm.
        write_menu(&base, &exe, false).unwrap();
        write_menu(&base, &exe, true).unwrap();
        assert_eq!(read(&format!(r"{base}\Stryk"), "RightClickMenu"), None);

        // The entry of a program that is gone does nothing.
        write_menu(&base, Path::new(r"C:\gone\stryk.exe"), true).unwrap();
        assert!(!is_in_menu(&base));
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&base)) }.ok().unwrap();
    }

    #[test]
    fn the_program_is_found_in_its_command() {
        let exe = Path::new(r"C:\My apps\stryk.exe");
        let entries = entries(exe);
        let command = entries.iter().find(|entry| entry.0.ends_with("command")).unwrap();
        assert_eq!(program(&command.2).as_deref(), Some(exe));
        assert_eq!(program("notepad.exe %1"), None);
    }
}
