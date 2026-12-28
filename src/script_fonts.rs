//! The fonts that the user chose for other languages, in the editor, in the preview and on paper.
use std::ffi::c_void;
use std::sync::RwLock;

use mdcore::scripts::{SCRIPTS, find, runs};
use mdcore::settings::Settings;
use windows::Win32::Graphics::DirectWrite::*;
use windows::core::{HSTRING, Interface, Result, w};

/// The least room above and below a line of the editor, in pixels.
const LINE_ROOM: i32 = 2;

#[derive(Clone, Default, PartialEq)]
pub struct ScriptFonts {
    /// Places in `SCRIPTS`.
    scripts: Vec<usize>,
    /// The font for each of them.
    names: Vec<HSTRING>,
}

/// What the editor uses. Scintilla asks for it whenever it measures or draws text.
static EDITOR: RwLock<ScriptFonts> = RwLock::new(ScriptFonts { scripts: Vec::new(), names: Vec::new() });

unsafe extern "C" {
    /// Added to Scintilla for this program, see `vendor/README.md`.
    fn Scintilla_SetLayoutHook(hook: extern "C" fn(*mut c_void, *const u16, u32));
}

impl ScriptFonts {
    pub fn new(settings: &Settings) -> ScriptFonts {
        let known = settings.script_fonts.iter().filter_map(|(key, name)| Some((find(key)?, HSTRING::from(name))));
        let (scripts, names) = known.unzip();
        ScriptFonts { scripts, names }
    }

    /// How much room the lines of the editor need above and below, for text in this font and of this size in
    /// pixels: `LINE_ROOM`, or more if letters of the chosen fonts would be cut off otherwise.
    pub fn line_room(&self, font: &str, size: f32) -> [i32; 2] {
        let mut room = [LINE_ROOM; 2];
        if self.scripts.is_empty() {
            return room;
        }
        let Ok([above, below]) = reach("X", &HSTRING::from(font), size).map(|reach| reach.line) else { return room };
        for (script, name) in self.scripts.iter().zip(&self.names) {
            let Ok(Reach { ink, .. }) = reach(&SCRIPTS[*script].tall_letters(), name, size) else { continue };
            for (room, (ink, line)) in room.iter_mut().zip([(ink[0], above), (ink[1], below)]) {
                // Scintilla rounds the height of a line up as well.
                *room = (*room).max((ink.ceil() - line.ceil()) as i32 + 1);
            }
        }
        room
    }

    /// Gives each piece of the text in one of the languages its font. If a font lacks a letter, Windows
    /// finds another one, as usual.
    pub fn apply(&self, layout: &IDWriteTextLayout, text: &[u16]) {
        for (run, index) in runs(text, &self.scripts) {
            let range = DWRITE_TEXT_RANGE { startPosition: run.start as u32, length: run.len() as u32 };
            unsafe {
                let _ = layout.SetFontFamilyName(&self.names[index], range);
            }
        }
    }
}

/// How far a line of text goes above and below its baseline.
struct Reach {
    /// What the font asks for.
    line: [f32; 2],
    /// What is really drawn. Some fonts ask for far more, and some for less.
    ink: [f32; 2],
}

fn reach(text: &str, font: &HSTRING, size: f32) -> Result<Reach> {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut lines = [DWRITE_LINE_METRICS::default()];
    unsafe {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let (weight, style) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
        let format = dwrite.CreateTextFormat(font, None, weight, style, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let layout = dwrite.CreateTextLayout(&units, &format, 0.0, 0.0)?;
        layout.GetLineMetrics(Some(&mut lines), &mut 0)?;
        let [DWRITE_LINE_METRICS { baseline, height, .. }] = lines;
        // Both are measured from a box without a height, at the top of the line.
        let ink = layout.GetOverhangMetrics()?;
        Ok(Reach { line: [baseline, height - baseline], ink: [baseline + ink.top, ink.bottom - baseline] })
    }
}

/// Changes the fonts of the editor, which has to be told to measure its text again.
pub fn set_editor(fonts: ScriptFonts) {
    *EDITOR.write().unwrap() = fonts;
    unsafe { Scintilla_SetLayoutHook(style_layout) };
}

extern "C" fn style_layout(layout: *mut c_void, text: *const u16, len: u32) {
    // Scintilla made both just before this, and keeps them until it returns.
    let layout = unsafe { IDWriteTextLayout::from_raw_borrowed(&layout) };
    if let (Some(layout), Ok(fonts)) = (layout, EDITOR.read())
        && len > 0
    {
        fonts.apply(layout, unsafe { std::slice::from_raw_parts(text, len as usize) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_have_room_for_what_is_drawn() {
        let room = |script_fonts: Vec<(String, String)>, size: f32| {
            ScriptFonts::new(&Settings { script_fonts, ..Settings::default() }).line_room("Consolas", size)
        };
        assert_eq!(room(vec![], 100.0), [LINE_ROOM; 2]);
        // Accents above capital letters, in a font that is higher than Consolas.
        let greek = || vec![("greek".to_string(), "Segoe UI".to_string())];
        let (large, small) = (room(greek(), 100.0), room(greek(), 10.0));
        assert!(large[0] >= LINE_ROOM && large[0] < 60 && large[1] < 60, "{large:?}");
        assert!(small[0] <= large[0] && small[1] <= large[1], "{small:?} {large:?}");
        let Reach { line, ink } = reach("X", &HSTRING::from("Consolas"), 100.0).unwrap();
        // The letter stands on its line.
        assert!(ink[0] > 50.0 && ink[0] < line[0] && ink[1].abs() < 2.0, "{ink:?} {line:?}");
    }

    #[test]
    fn only_text_in_the_language_gets_its_font() {
        let chosen = [("tamil", "Nirmala UI"), ("greek", "Georgia"), ("unknown", "X")];
        let script_fonts = chosen.map(|(key, name)| (key.to_string(), name.to_string())).to_vec();
        let fonts = ScriptFonts::new(&Settings { script_fonts, ..Settings::default() });
        let text: Vec<u16> = "ab தமிழ் Ωμ".encode_utf16().collect();
        let layout = unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let (weight, style) = (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STYLE_NORMAL);
            let stretch = DWRITE_FONT_STRETCH_NORMAL;
            let format = dwrite.CreateTextFormat(w!("Consolas"), None, weight, style, stretch, 12.0, w!("")).unwrap();
            dwrite.CreateTextLayout(&text, &format, 500.0, 100.0).unwrap()
        };
        style_layout(layout.as_raw(), text.as_ptr(), 0);
        fonts.apply(&layout, &text);
        let font_at = |at: u32| {
            let mut name = [0u16; 40];
            unsafe { layout.GetFontFamilyName(at, &mut name, None).unwrap() };
            String::from_utf16_lossy(&name).trim_end_matches('\0').to_string()
        };
        assert_eq!([0, 2, 3, 7, 8, 9, 10].map(font_at), [
            "Consolas", "Consolas", "Nirmala UI", "Nirmala UI", "Consolas", "Georgia", "Georgia",
        ]);
    }
}
