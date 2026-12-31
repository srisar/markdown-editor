//! The window about the program.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_FOCUS, ODS_NOFOCUSRECT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::canvas::{Canvas, mix};
use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::icons;
use crate::images::{self, Pixels};
use crate::menu::Look;
use crate::updates::{self, VERSION};

const WIDTH: i32 = 440;
const HEIGHT: i32 = 438;
const PAD: i32 = 28;
const ICON: i32 = 72;
/// Where the name starts, beside the icon.
const LEFT: i32 = PAD + ICON + 20;
const BUTTON: i32 = 96;
/// The height of a library, and where the text about it starts.
const ROW: i32 = 24;
const ABOUT_IT: i32 = PAD + 142;
const VERSIONS: i32 = 64;
/// Where the lines between the parts are.
const LINES: [i32; 3] = [118, 312, 356];

/// The logo of Gravitide, and how large it is shown.
static LOGO: &[u8] = include_bytes!("../assets/gravitide.png");
const LOGO_SIZE: [i32; 2] = [150, 40];

/// What Stryk is built with.
struct Library {
    name: &'static str,
    version: &'static str,
    about: &'static str,
    page: &'static str,
}

const LIBRARIES: [Library; 6] = [
    Library { name: "Scintilla", version: "5.7.0", about: "The text editor", page: "https://www.scintilla.org" },
    Library {
        name: "Lexilla",
        version: "5.6.0",
        about: "Colours for source code",
        page: "https://www.scintilla.org/Lexilla.html",
    },
    Library {
        name: "pulldown-cmark",
        version: "0.13.6",
        about: "Reads markdown",
        page: "https://github.com/pulldown-cmark/pulldown-cmark",
    },
    Library {
        name: "memchr",
        version: "2.8.4",
        about: "Fast search",
        page: "https://github.com/BurntSushi/memchr",
    },
    Library {
        name: "windows-rs",
        version: "0.101.0",
        about: "Talks to Windows",
        page: "https://github.com/microsoft/windows-rs",
    },
    Library { name: "Tabler Icons", version: "", about: "The icons", page: "https://tabler.io/icons" },
];

const LINKS: [(&str, &str); 3] = [
    ("Source code", "https://github.com/srisar/stryk"),
    ("Licences", "https://github.com/srisar/stryk/blob/main/THIRD-PARTY.txt"),
    ("Report a problem", "https://github.com/srisar/stryk/issues"),
];

const WEBSITE: i32 = 10;
const UPDATES: i32 = 11;
/// The numbers of the first library and the first link.
const LIBRARY: i32 = 20;
const LINK: i32 = 40;

struct About {
    icon: HICON,
    name: HFONT,
    logo: Option<Pixels>,
}

pub fn show(owner: HWND, look: Look) -> Result<()> {
    let dialog = Dialog::new(owner, look, "About Stryk", WIDTH, HEIGHT)?;
    let mut font = LOGFONTW::default();
    let scale = |size| dialog.look.scale(size);
    let about = unsafe {
        GetObjectW(dialog.look.font().into(), size_of::<LOGFONTW>() as i32, Some((&raw mut font).cast()));
        (font.lfHeight, font.lfWeight) = (font.lfHeight * 9 / 4, FW_SEMIBOLD.0 as i32);
        About {
            icon: icons::program(scale(ICON)).unwrap_or_default(),
            name: CreateFontIndirectW(&font),
            logo: images::decode_bytes(LOGO, scale(LOGO_SIZE[0]) as u32).ok(),
        }
    };
    // Until the dialog is gone, these still have to be there.
    let button = fill(&dialog);
    if let Ok(button) = button {
        dialog.run(&about, button);
    }
    drop(dialog);
    unsafe {
        let _ = DestroyIcon(about.icon);
        let _ = DeleteObject(about.name.into());
    }
    button.map(|_| ())
}

/// Puts everything in its place. Returns the button that has the keyboard first.
fn fill(dialog: &Dialog) -> Result<HWND> {
    dialog.label("Instant editing. Zero friction.", LEFT, 45, WIDTH - LEFT - 8)?;
    let (version, top) = (format!("Version {VERSION}"), 73);
    let width = dialog.width_of(&version);
    dialog.help(&version, LEFT, top, width, ROW)?;
    dialog.link(UPDATES, "Check for updates", LEFT + width + 16, top, ROW)?;

    dialog.heading("Built with", PAD, LINES[0] + 10, WIDTH - 2 * PAD, ROW)?;
    for (index, library) in (0..).zip(&LIBRARIES) {
        let top = LINES[0] + 38 + index * ROW;
        dialog.link(LIBRARY + index, library.name, PAD, top, ROW)?;
        dialog.help(library.about, ABOUT_IT, top, WIDTH - PAD - VERSIONS - ABOUT_IT, ROW)?;
        dialog.help_at_right(library.version, WIDTH - PAD - VERSIONS, top, VERSIONS, ROW)?;
    }

    let mut left = PAD;
    for (id, (text, _)) in (LINK..).zip(LINKS) {
        left += dialog.link(id, text, left, LINES[1] + 10, ROW)? + 24;
    }

    dialog.help("Made by", PAD, LINES[2] + 10, 200, 20)?;
    let top = LINES[2] + 32;
    dialog.sample(WEBSITE, "Gravitide, the website", [PAD, top, LOGO_SIZE[0], LOGO_SIZE[1]])?;
    dialog.button(IDCANCEL.0, "OK", WIDTH - PAD - BUTTON, top + (LOGO_SIZE[1] - FIELD) / 2, BUTTON)
}

impl Content for About {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (scale, theme) = (|size| dialog.look.scale(size), dialog.look.theme());
        unsafe {
            let _ = DrawIconEx(dc, scale(PAD), scale(24), self.icon, scale(ICON), scale(ICON), 0, None, DI_NORMAL);
        }
        let area = RECT { left: scale(LEFT), top: scale(8), right: scale(WIDTH - 8), bottom: scale(52) };
        dialog.write(dc, "Stryk", area, self.name, theme.text, DT_LEFT);
        for top in LINES.map(scale) {
            let line = RECT { left: scale(PAD), top, right: scale(WIDTH - PAD), bottom: top + scale(1).max(1) };
            dialog.fill(dc, line, theme.border);
        }
    }

    fn role(&self, id: i32) -> Role {
        match id {
            WEBSITE => Role::Own,
            UPDATES | LIBRARY.. => Role::Link,
            _ => Role::Main,
        }
    }

    /// The logo. Its small text is nearly white, which can't be read on a light background.
    fn draw_item(&self, dialog: &Dialog, item: &DRAWITEMSTRUCT) {
        let theme = dialog.look.theme();
        let Some(logo) = &self.logo else {
            return dialog.write(item.hDC, "Gravitide", item.rcItem, dialog.look.font(), theme.accent, DT_LEFT);
        };
        let mut canvas = Canvas::new(item.rcItem.right, item.rcItem.bottom);
        canvas.fill(item.rcItem, &[theme.editor]);
        let is_hot = dialog.is_hot(item.hwndItem);
        for (index, pixel) in logo.data.chunks_exact(4).enumerate() {
            let (colour, amount) = plain([pixel[0], pixel[1], pixel[2], pixel[3]]);
            let colour = if is_grey(colour) && !theme.dark { theme.muted } else { colour };
            let colour = if is_hot { mix(colour, theme.text, 72) } else { colour };
            let (x, y) = ((index as u32 % logo.width) as i32, (index as u32 / logo.width) as i32);
            canvas.tint(x, y, 1, 1, colour, amount);
        }
        if item.itemState.0 & (ODS_FOCUS.0 | ODS_NOFOCUSRECT.0) == ODS_FOCUS.0 {
            let below = RECT { top: item.rcItem.bottom - dialog.look.scale(1).max(1), ..item.rcItem };
            canvas.fill(below, &[theme.accent]);
        }
        canvas.show(item.hDC);
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        if code == BN_DOUBLECLICKED {
            // The first of the two clicks has done it.
            return;
        }
        let page = match id {
            UPDATES => {
                // If the window can't be shown, the menu Help tells why.
                let _ = updates::show(dialog.window(), dialog.look.clone());
                return;
            }
            WEBSITE => "https://gravitide.dev",
            LINK.. => LINKS[(id - LINK) as usize].1,
            LIBRARY.. => LIBRARIES[(id - LIBRARY) as usize].page,
            _ if id == IDCANCEL.0 || id == IDOK.0 => return dialog.close(),
            _ => return,
        };
        let page = HSTRING::from(page);
        unsafe { ShellExecuteW(Some(dialog.window()), w!("open"), &page, None, None, SW_SHOWNORMAL) };
    }
}

/// The colour of a pixel, without how much of it there is, from 0 to 256.
fn plain([blue, green, red, amount]: [u8; 4]) -> (u32, u32) {
    let whole = |part: u8| (part as u32 * 255 / (amount as u32).max(1)).min(255);
    (whole(red) << 16 | whole(green) << 8 | whole(blue), amount as u32 * 256 / 255)
}

fn is_grey(colour: u32) -> bool {
    let parts = [colour >> 16 & 0xFF, colour >> 8 & 0xFF, colour & 0xFF];
    parts.iter().max().zip(parts.iter().min()).is_some_and(|(most, least)| most - least < 64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_names_the_versions_that_are_used() {
        let crates = include_str!("../Cargo.lock").replace('\r', "");
        let vendored = [include_str!("../vendor/scintilla/version.txt"), include_str!("../vendor/lexilla/version.txt")];
        for (library, number) in LIBRARIES.iter().zip(vendored) {
            assert_eq!(library.version.replace('.', ""), number.trim(), "{}", library.name);
        }
        for library in &LIBRARIES[2..5] {
            let name = library.name.trim_end_matches("-rs");
            let entry = format!("name = \"{name}\"\nversion = \"{}\"\n", library.version);
            assert!(crates.contains(&entry), "{name} has another version");
        }
    }

    #[test]
    fn the_letters_of_the_logo_keep_their_colour() {
        // Half of it, as it comes from the decoder.
        assert_eq!(plain([0x2D, 0x23, 0x7F, 0x80]), (0xFD4559, 128));
        assert_eq!(plain([0; 4]), (0, 0));
        assert!(!is_grey(0xFD4559) && is_grey(0xEEEEEE) && is_grey(0));
    }
}
