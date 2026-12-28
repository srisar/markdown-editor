//! The window about the program.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

use crate::dialog::{Content, Dialog, FIELD};
use crate::icons;
use crate::menu::Look;
use crate::updates::VERSION;

const WIDTH: i32 = 420;
const HEIGHT: i32 = 250;
const PAD: i32 = 24;
const ICON: i32 = 64;
const LEFT: i32 = PAD + ICON + 20;
const BUTTON: i32 = 96;

const WEBSITE: i32 = 10;
const SOURCE: i32 = 11;

struct About {
    icon: HICON,
    name: HFONT,
}

pub fn show(owner: HWND, look: Look) -> Result<()> {
    let dialog = Dialog::new(owner, look, "About Stryk", WIDTH, HEIGHT)?;
    let mut font = LOGFONTW::default();
    let size = dialog.look.scale(ICON);
    let about = unsafe {
        GetObjectW(dialog.look.text.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut font).cast()));
        (font.lfHeight, font.lfWeight) = (font.lfHeight * 8 / 5, FW_SEMIBOLD.0 as i32);
        About { icon: icons::program(size).unwrap_or_default(), name: CreateFontIndirectW(&font) }
    };
    let lines = [
        (58, format!("Version {VERSION}")),
        (90, "Instant editing. Zero friction.".to_string()),
        (122, "Built by Gravitide from Sri Lanka with love.".to_string()),
        (154, "Uses Scintilla, Lexilla and Tabler Icons.".to_string()),
    ];
    // Until the dialog is gone, these still have to be there.
    let shown = lines.iter().try_for_each(|(top, text)| {
        dialog.label(text, LEFT, *top - 4, WIDTH - LEFT - 8).map(|_| ())
    });
    let top = HEIGHT - 18 - FIELD;
    let shown = shown
        .and_then(|()| dialog.button(WEBSITE, "gravitide.dev", PAD, top, 120))
        .and_then(|_| dialog.button(SOURCE, "Source code", PAD + 128, top, 110));
    let button = dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - BUTTON, top, BUTTON);
    if let (Ok(_), Ok(button)) = (&shown, &button) {
        dialog.run(&about, *button);
    }
    drop(dialog);
    unsafe {
        let _ = DestroyIcon(about.icon);
        let _ = DeleteObject(about.name.into());
    }
    shown.and(button).map(|_| ())
}

impl Content for About {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let scale = |size| dialog.look.scale(size);
        unsafe {
            let _ = DrawIconEx(dc, scale(PAD), scale(PAD), self.icon, scale(ICON), scale(ICON), 0, None, DI_NORMAL);
        }
        let area = RECT { left: scale(LEFT), top: scale(PAD - 4), right: scale(WIDTH - 8), bottom: scale(PAD + 30) };
        dialog.write(dc, "Stryk", area, self.name, dialog.look.theme.text, DT_LEFT);
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        let page = match id {
            WEBSITE => w!("https://gravitide.dev"),
            SOURCE => w!("https://github.com/srisar/markdown-editor"),
            _ if id == IDCANCEL.0 => return dialog.close(),
            _ => return,
        };
        unsafe { ShellExecuteW(Some(dialog.window()), w!("open"), page, None, None, SW_SHOWNORMAL) };
    }
}
