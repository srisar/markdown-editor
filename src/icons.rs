//! The icons, from Tabler Icons. After adding one here, run `vendor/tabler/subset.py`.
use windows::Win32::Foundation::E_NOINTERFACE;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::AddFontMemResourceEx;
use windows::core::{Interface, PCWSTR, Result, w};

/// Only what is named here is in it.
static FONT: &[u8] = include_bytes!("../vendor/tabler/icons.ttf");
pub const NAME: PCWSTR = w!("Markdown Editor Icons");

macro_rules! icons {
    ($($name:ident = $icon:literal;)*) => {
        $(pub const $name: &str = $icon;)*
        #[cfg(test)]
        const ALL: &[(&str, &str)] = &[$((stringify!($name), $icon)),*];
    };
}

icons! {
    NEW = "\u{EAA4}";
    OPEN = "\u{EAAD}";
    SAVE = "\u{EB62}";
    UNDO = "\u{EB77}";
    REDO = "\u{EB78}";
    FIND = "\u{EB1C}";
    REPLACE = "\u{EBC7}";
    EDITOR = "\u{EB04}";
    SPLIT = "\u{F6D5}";
    PREVIEW = "\u{EA9A}";
    BOLD = "\u{EB7B}";
    ITALIC = "\u{EB93}";
    STRIKE = "\u{EB9E}";
    CODE = "\u{EBCC}";
    BULLETS = "\u{EB6B}";
    NUMBERS = "\u{EF11}";
    TASKS = "\u{EB6A}";
    QUOTE = "\u{EFBE}";
    ALERT = "\u{EAC5}";
    CODE_BLOCK = "\u{EA77}";
    LINK = "\u{EADE}";
    PICTURE = "\u{EB0A}";
    TABLE = "\u{EBA1}";
    FOOTNOTE = "\u{EBA0}";
    RULE = "\u{EAF2}";
    MORE = "\u{EA95}";
    DOWN = "\u{EA5F}";
    UP = "\u{EA62}";
    RIGHT = "\u{EA61}";
    CHECK = "\u{EA5E}";
    CLOSE = "\u{EB55}";
    ALIGN_LEFT = "\u{EA09}";
    ALIGN_CENTRE = "\u{EA07}";
    ALIGN_RIGHT = "\u{EA0A}";
    DELETE = "\u{EB41}";
    COPY = "\u{EA7A}";
}

/// Makes the font known to GDI in this program. Windows takes it out when the program ends.
pub fn load() {
    let count = 0u32;
    unsafe { AddFontMemResourceEx(FONT.as_ptr().cast(), FONT.len() as u32, None, &count) };
}

/// The font for DirectWrite, which doesn't see what GDI has loaded.
pub fn collection(dwrite: &IDWriteFactory) -> Result<IDWriteFontCollection> {
    // Since Windows 10 version 1703.
    let dwrite: IDWriteFactory5 = dwrite.cast()?;
    unsafe {
        let loader = dwrite.CreateInMemoryFontFileLoader()?;
        dwrite.RegisterFontFileLoader(&loader)?;
        let file = loader.CreateInMemoryFontFileReference(&dwrite, FONT.as_ptr().cast(), FONT.len() as u32, None)?;
        let fonts = dwrite.CreateFontSetBuilder()?;
        fonts.AddFontFile(&file)?;
        let collection = dwrite.CreateFontCollectionFromFontSet(&fonts.CreateFontSet()?)?;
        if collection.GetFontFamilyCount() == 0 {
            return Err(E_NOINTERFACE.into());
        }
        collection.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_in_the_font() {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let fonts = collection(&dwrite).unwrap();
            let (mut index, mut found) = (0, Default::default());
            fonts.FindFamilyName(NAME, &mut index, &mut found).unwrap();
            assert!(found.as_bool(), "the font has another name");
            let font = fonts.GetFontFamily(index).unwrap().GetFont(0).unwrap();
            for (name, icon) in ALL {
                let there = font.HasCharacter(icon.chars().next().unwrap() as u32).unwrap();
                assert!(there.as_bool(), "{name} is missing: run vendor/tabler/subset.py");
            }
        }
    }
}
