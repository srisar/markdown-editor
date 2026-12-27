//! The window about the program.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result};

use crate::dialog::{Content, Dialog, FIELD};
use crate::menu::Look;
use crate::updates::VERSION;

const WIDTH: i32 = 420;
const HEIGHT: i32 = 230;
const PAD: i32 = 24;
const ICON: i32 = 64;
const LEFT: i32 = PAD + ICON + 20;
const BUTTON: i32 = 96;

struct About {
    icon: HICON,
    name: HFONT,
}

pub fn show(owner: HWND, look: Look) -> Result<()> {
    let dialog = Dialog::new(owner, look, "About Markdown Editor", WIDTH, HEIGHT)?;
    let mut font = LOGFONTW::default();
    let size = dialog.look.scale(ICON);
    let about = unsafe {
        GetObjectW(dialog.look.text.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut font).cast()));
        (font.lfHeight, font.lfWeight) = (font.lfHeight * 8 / 5, FW_SEMIBOLD.0 as i32);
        let module = GetModuleHandleW(None)?;
        // The number that `build.rs` gives it.
        let icon = LoadImageW(Some(module.into()), PCWSTR(1 as *const u16), IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
        About { icon: icon.map(|icon| HICON(icon.0)).unwrap_or_default(), name: CreateFontIndirectW(&font) }
    };
    let lines = [
        (58, format!("Version {VERSION}")),
        (90, "A fast markdown editor for Windows.".to_string()),
        (122, "Made with Scintilla, by Neil Hodgson, and Tabler Icons,".to_string()),
        (144, "by Paweł Kuna. Their licences are beside the program.".to_string()),
    ];
    // Until the dialog is gone, these still have to be there.
    let shown = lines.iter().try_for_each(|(top, text)| {
        dialog.label(text, LEFT, *top - 4, WIDTH - LEFT - 8).map(|_| ())
    });
    let button = dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - BUTTON, HEIGHT - 18 - FIELD, BUTTON);
    if let (Ok(()), Ok(button)) = (&shown, &button) {
        dialog.run(&about, *button);
    }
    drop(dialog);
    unsafe {
        let _ = DestroyIcon(about.icon);
        let _ = DeleteObject(about.name.into());
    }
    shown.and(button.map(|_| ()))
}

impl Content for About {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let scale = |size| dialog.look.scale(size);
        unsafe {
            let _ = DrawIconEx(dc, scale(PAD), scale(PAD), self.icon, scale(ICON), scale(ICON), 0, None, DI_NORMAL);
        }
        let area = RECT { left: scale(LEFT), top: scale(PAD - 4), right: scale(WIDTH - 8), bottom: scale(PAD + 30) };
        dialog.write(dc, "Markdown Editor", area, self.name, dialog.look.theme.text, DT_LEFT);
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, _: u32) {
        if id == IDCANCEL.0 {
            dialog.close();
        }
    }
}
