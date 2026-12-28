//! Opening files with this program from the rest of Windows. Only the user can choose that, on a page of
//! Windows' own settings. A program can say which files it opens, and show that page.
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{Error, HSTRING, PWSTR, Result, w};

/// The files this program is offered for, as in `installer/stryk.iss`.
pub const ENDINGS: [&str; 3] = [".md", ".markdown", ".txt"];

const APP: &str = "Stryk";
const EXE: &str = "stryk.exe";
// From the program's old name. Windows keeps the user's choice under these, so another name would undo it.
const MARKDOWN: &str = "MarkdownEditor.Document";
const TEXT: &str = "MarkdownEditor.Text";
const CAPABILITIES: &str = r"Software\Stryk\Capabilities";
const REGISTERED: &str = r"Software\RegisteredApplications";

/// What the registry has to say for the program at `exe`: keys, names and values.
fn entries(exe: &Path) -> Vec<(String, &'static str, String)> {
    let exe = exe.display();
    let mut entries = vec![
        (REGISTERED.to_string(), APP, CAPABILITIES.to_string()),
        (CAPABILITIES.to_string(), "ApplicationName", APP.to_string()),
        (CAPABILITIES.to_string(), "ApplicationDescription", "Edits markdown, text and source code".to_string()),
        (CAPABILITIES.to_string(), "ApplicationIcon", format!("{exe},0")),
    ];
    for (kind, name) in [(MARKDOWN, "Markdown document"), (TEXT, "Text document")] {
        let key = format!(r"Software\Classes\{kind}");
        entries.extend([
            (key.clone(), "", name.to_string()),
            (key.clone(), "FriendlyTypeName", name.to_string()),
            (format!(r"{key}\DefaultIcon"), "", format!("{exe},0")),
            (format!(r"{key}\shell\open"), "FriendlyAppName", APP.to_string()),
            (format!(r"{key}\shell\open\command"), "", format!("\"{exe}\" \"%1\"")),
        ]);
    }
    for ending in ENDINGS {
        let kind = if ending == ".txt" { TEXT } else { MARKDOWN };
        entries.push((format!(r"{CAPABILITIES}\FileAssociations"), ending, kind.to_string()));
        entries.push((format!(r"Software\Classes\{ending}\OpenWithProgids"), kind, String::new()));
    }
    entries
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

/// Tells Windows which files the program opens, and shows the page where the user can choose it for them.
pub fn choose(owner: HWND) -> Result<()> {
    // Another copy that is there already stays the one, such as an installed one. One with the old name doesn't.
    let command = read(&format!(r"Software\Classes\{MARKDOWN}\shell\open\command"), "");
    let exe = match command.as_deref().and_then(program).filter(|exe| exe.ends_with(EXE) && exe.is_file()) {
        Some(exe) => exe,
        None => std::env::current_exe().map_err(Error::from)?,
    };
    for (key, name, value) in entries(&exe) {
        write(&key, name, &value)?;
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
        for ending in ENDINGS {
            let kind = find(&format!(r"{capabilities}\FileAssociations"), ending);
            assert_eq!(find(&format!(r"Software\Classes\{ending}\OpenWithProgids"), &kind), "");
            let command = find(&format!(r"Software\Classes\{kind}\shell\open\command"), "");
            assert_eq!(command, r#""C:\My apps\stryk.exe" "%1""#);
        }
    }

    #[test]
    fn the_installer_writes_the_same() {
        let script = include_str!("../installer/stryk.iss");
        let quoted = |text: &str| text.replace('"', "\"\"");
        for (key, name, value) in entries(Path::new(r"{app}\{#AppExe}")) {
            let line = script.lines().find(|line| {
                let line = line.replace("{#FileType}", MARKDOWN).replace("{#TextType}", TEXT);
                let line = line.replace("{#Capabilities}", CAPABILITIES).replace("{#AppName}", APP);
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
    fn the_program_is_found_in_its_command() {
        let exe = Path::new(r"C:\My apps\stryk.exe");
        let entries = entries(exe);
        let command = entries.iter().find(|entry| entry.0.ends_with("command")).unwrap();
        assert_eq!(program(&command.2).as_deref(), Some(exe));
        assert_eq!(program("notepad.exe %1"), None);
    }
}
