//! The font of menus, buttons and all other parts of the windows.
use std::collections::HashSet;

use windows::Win32::Foundation::LPARAM;
use windows::Win32::Graphics::Gdi::*;

pub const DEFAULT: &str = "Segoe UI";
/// In pixels, at 96 dots per inch.
const SIZE: i32 = 12;
/// How high a line may be, in percent of the size. Fonts for formulas, for example, have lines that are far too high.
const HIGHEST: i32 = 170;

fn make(name: &str, dpi: i32) -> HFONT {
    let mut look = LOGFONTW {
        lfHeight: -SIZE * dpi / 96,
        lfQuality: CLEARTYPE_QUALITY,
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    // The last one stays zero.
    let room = look.lfFaceName.len() - 1;
    for (slot, unit) in look.lfFaceName[..room].iter_mut().zip(name.encode_utf16()) {
        *slot = unit;
    }
    unsafe { CreateFontIndirectW(&look) }
}

fn fits(metrics: &TEXTMETRICW) -> bool {
    let size = metrics.tmHeight - metrics.tmInternalLeading;
    metrics.tmCharSet != SYMBOL_CHARSET.0 && metrics.tmHeight * 100 <= size * HIGHEST
}

/// Whether Windows really has this font, and not another one in its place, and it can be used.
fn is_good(font: HFONT, name: &str) -> bool {
    let (mut face, mut metrics) = ([0u16; 64], TEXTMETRICW::default());
    unsafe {
        let dc = CreateCompatibleDC(None);
        let before = SelectObject(dc, font.into());
        // The length has the zero at the end.
        let len = GetTextFaceW(dc, Some(&mut face)).max(1) as usize - 1;
        let is_measured = GetTextMetricsW(dc, &mut metrics).as_bool();
        SelectObject(dc, before);
        let _ = DeleteDC(dc);
        is_measured && fits(&metrics) && String::from_utf16_lossy(&face[..len]).to_lowercase() == name.to_lowercase()
    }
}

/// The font with this name, or the usual one if there is no name or it is of no use.
pub fn create(name: &str, dpi: i32) -> HFONT {
    if !name.is_empty() {
        let font = make(name, dpi);
        if is_good(font, name) {
            return font;
        }
        let _ = unsafe { DeleteObject(font.into()) };
    }
    make(DEFAULT, dpi)
}

/// Those of the installed fonts that can be used.
pub fn families(installed: &[String]) -> Vec<String> {
    let mut known: HashSet<String> = HashSet::new();
    let any = LOGFONTW { lfCharSet: DEFAULT_CHARSET, ..Default::default() };
    unsafe {
        let dc = CreateCompatibleDC(None);
        EnumFontFamiliesExW(dc, &any, Some(found), LPARAM((&raw mut known) as isize), 0);
        let _ = DeleteDC(dc);
    }
    installed.iter().filter(|name| known.contains(&name.to_lowercase())).cloned().collect()
}

/// Windows calls this for each font, more than once if it is for more scripts.
unsafe extern "system" fn found(look: *const LOGFONTW, metrics: *const TEXTMETRICW, _: u32, known: LPARAM) -> i32 {
    let (look, metrics, known) = unsafe { (&*look, &*metrics, &mut *(known.0 as *mut HashSet<String>)) };
    if fits(metrics) {
        let len = look.lfFaceName.iter().position(|unit| *unit == 0).unwrap_or(look.lfFaceName.len());
        known.insert(String::from_utf16_lossy(&look.lfFaceName[..len]).to_lowercase());
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(font: HFONT) -> String {
        unsafe {
            let mut look = LOGFONTW::default();
            GetObjectW(font.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut look).cast()));
            let _ = DeleteObject(font.into());
            String::from_utf16_lossy(&look.lfFaceName).split('\0').next().unwrap_or_default().to_string()
        }
    }

    #[test]
    fn a_font_that_does_not_fit_is_not_used() {
        assert_eq!(face(create("", 96)), DEFAULT);
        assert_eq!(face(create("Verdana", 144)), "Verdana");
        for name in ["No Such Font", "Cambria Math", "Wingdings", "A name that is longer than Windows allows"] {
            assert_eq!(face(create(name, 96)), DEFAULT, "{name}");
        }
    }

    #[test]
    fn only_fonts_that_fit_are_offered() {
        let names = ["Cambria Math", "Consolas", "No Such Font", "Segoe UI", "Verdana", "Wingdings"];
        assert_eq!(families(&names.map(String::from)), ["Consolas", "Segoe UI", "Verdana"]);
    }
}
