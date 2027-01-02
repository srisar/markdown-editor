//! The icons, from Tabler Icons. After adding one here, run `vendor/tabler/subset.py`.
use windows::Win32::Foundation::{COLORREF, E_NOINTERFACE, RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::LoadIconWithScaleDown;
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::core::{Interface, PCWSTR, Result, w};

use mdcore::languages::Kind;

use crate::commands as cmd;

/// Only what is named here is in it.
static FONT: &[u8] = include_bytes!("../vendor/tabler/icons.ttf");
pub const NAME: PCWSTR = w!("Stryk Icons");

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
    REVERT = "\u{F9EC}";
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
    SAVE_AS = "\u{EDE9}";
    HISTORY = "\u{EBEA}";
    SETTINGS = "\u{EB20}";
    HELP = "\u{F91D}";
    UPDATES = "\u{EB13}";
    EXIT = "\u{EF4D}";
    CUT = "\u{EA86}";
    PASTE = "\u{EA6F}";
    SELECT_ALL = "\u{F9F7}";
    SELECT_TEXT = "\u{EE6D}";
    OPEN_LINK = "\u{EA99}";
    TO_TOP = "\u{EC8B}";
    DUPLICATE = "\u{FDAE}";
    ARROW_UP = "\u{EA25}";
    ARROW_DOWN = "\u{EA16}";
    ARROW_LEFT = "\u{EA19}";
    ARROW_RIGHT = "\u{EA1F}";
    LINE_ENDS = "\u{EA7C}";
    HEADING = "\u{EE9B}";
    TEXT_STYLE = "\u{EBC5}";
    TOOLBAR = "\u{EAD7}";
    WRAP = "\u{EBDD}";
    LINE_NUMBERS = "\u{EABC}";
    INDENT_LINES = "\u{FAFA}";
    ZOOM_IN = "\u{EB56}";
    ZOOM_OUT = "\u{EB57}";
    ZOOM_RESET = "\u{F295}";
    SYSTEM = "\u{EA89}";
    LIGHT = "\u{EB30}";
    DARK = "\u{EAF8}";
    GLOSSY = "\u{F6D7}";
    MATTE = "\u{F59A}";
    GROUP_NAMES = "\u{F4A4}";
    SWATCHES = "\u{EB61}";
    COLOURS = "\u{EB01}";
    NOTE = "\u{F635}";
    TIP = "\u{EA51}";
    IMPORTANT = "\u{EC9B}";
    WARNING = "\u{EA06}";
    CAUTION = "\u{ECC6}";
    ROW_ABOVE = "\u{EED1}";
    ROW_BELOW = "\u{EED0}";
    COLUMN_BEFORE = "\u{EE44}";
    COLUMN_AFTER = "\u{EE45}";
    ROW_DELETE = "\u{FAFE}";
    COLUMN_DELETE = "\u{FAF4}";
    TIDY = "\u{EBCB}";
    LANGUAGE = "\u{EBBE}";
    GO_TO = "\u{EA7D}";
    TEXT_TOOLS = "\u{EEA5}";
    UPPER = "\u{EEA4}";
    LOWER = "\u{EEA2}";
    SORT = "\u{EF18}";
    SORT_BACK = "\u{EF1A}";
    UNIQUE = "\u{F0D8}";
    NO_EMPTY = "\u{ED56}";
    TRIM = "\u{EBE5}";
    DATE = "\u{EE21}";
    SPACES = "\u{F5F6}";
    MARKDOWN = "\u{EC41}";
    PLAIN = "\u{EAA2}";
    PRINT = "\u{EB0E}";
    FILES = "\u{EDEF}";
    KEYBOARD = "\u{EBD6}";
    INDENT = "\u{EB92}";
    WINDOW = "\u{EFE6}";
    MOUSE = "\u{EAF9}";
    COMMENT = "\u{F588}";
    PARTNER = "\u{EBCD}";
    FOLDING = "\u{FAFA}";
    FOLD = "\u{EE42}";
    UNFOLD = "\u{EE43}";
    FOLD_ALL = "\u{EA29}";
    UNFOLD_ALL = "\u{EA28}";
    MINIMAP = "\u{EAD9}";
    PLUS = "\u{EB0B}";
    NEW_WINDOW = "\u{EFD7}";
    FOLDER = "\u{F918}";
    FOLDER_OPEN = "\u{FAF7}";
    EXPLORER = "\u{EADA}";
    PIN = "\u{EC9C}";
    BRANCH = "\u{EAB2}";
    FILE_CODE = "\u{EBD0}";
    CSS = "\u{ED6B}";
    HTML = "\u{ED6C}";
    JAVASCRIPT = "\u{EF0C}";
    PYTHON = "\u{ED01}";
    TYPESCRIPT = "\u{F5F1}";
    OTHER_SIDE = "\u{EB31}";
    NEW_FILE = "\u{EAA0}";
    NEW_FOLDER = "\u{EAAB}";
    CLOSE_FOLDER = "\u{EAAC}";
    SEARCH_FILES = "\u{EEA9}";
    CHANGES = "\u{ECF1}";
    ASIDE = "\u{EA0B}";
    POWERSHELL = "\u{F5ED}";
    C = "\u{F465}";
    C_SHARP = "\u{F003}";
    CPP = "\u{F5FE}";
    MAKE = "\u{EF91}";
    SASS = "\u{EDD4}";
    DART = "\u{F466}";
    DOCKER = "\u{EDCA}";
    SHADER = "\u{FA97}";
    GOLANG = "\u{F78D}";
    GROOVY = "\u{F469}";
    HASKELL = "\u{F541}";
    CONFIG = "\u{F029}";
    JAVA = "\u{EF0E}";
    JSON = "\u{F61A}";
    JULIA = "\u{F46C}";
    KOTLIN = "\u{ED6D}";
    LATEX = "\u{F4E0}";
    LUA = "\u{F46E}";
    NIM = "\u{ED12}";
    OBJECTIVE_C = "\u{F471}";
    LETTER_P = "\u{F472}";
    PHP = "\u{EF72}";
    LETTER_R = "\u{F474}";
    RUBY = "\u{EB65}";
    RUST = "\u{FA53}";
    SCALA = "\u{F475}";
    DATABASE = "\u{EA88}";
    SVELTE = "\u{F0DF}";
    SWIFT = "\u{FA55}";
    VISUAL_BASIC = "\u{F4B3}";
    VUE = "\u{F0E0}";
    ZIG = "\u{EA38}";
    TERMINAL = "\u{EBEF}";
}

/// The icon of a kind of document.
pub fn of_kind(kind: Kind) -> &'static str {
    let language = match kind {
        Kind::Markdown => return MARKDOWN,
        Kind::Plain => return PLAIN,
        Kind::Code(language) => language.name,
    };
    match language {
        "Batch" | "Shell" => TERMINAL,
        "C" => C,
        "C#" => C_SHARP,
        "C++" => CPP,
        "CMake" | "Makefile" => MAKE,
        "CSS" | "Less" => CSS,
        "Dart" => DART,
        "Diff" => CHANGES,
        "Dockerfile" => DOCKER,
        "GLSL" | "HLSL" => SHADER,
        "Go" => GOLANG,
        "Groovy" => GROOVY,
        "Haskell" => HASKELL,
        "HTML" => HTML,
        "INI" | "TOML" | "YAML" => CONFIG,
        "Java" => JAVA,
        "JavaScript" => JAVASCRIPT,
        "JSON" => JSON,
        "Julia" => JULIA,
        "Kotlin" => KOTLIN,
        "LaTeX" => LATEX,
        "Lua" => LUA,
        "Nim" => NIM,
        "Objective-C" => OBJECTIVE_C,
        "Pascal" | "Perl" => LETTER_P,
        "PHP" => PHP,
        "PowerShell" => POWERSHELL,
        "Python" => PYTHON,
        "R" => LETTER_R,
        "Ruby" => RUBY,
        "Rust" => RUST,
        "Scala" => SCALA,
        "SCSS" => SASS,
        "SQL" => DATABASE,
        "Svelte" => SVELTE,
        "Swift" => SWIFT,
        "TypeScript" => TYPESCRIPT,
        "Visual Basic" => VISUAL_BASIC,
        "Vue" => VUE,
        "Zig" => ZIG,
        // Such as XML.
        _ => FILE_CODE,
    }
}

/// The icon of a command in a menu.
pub fn of(command: u16) -> Option<&'static str> {
    Some(match command {
        cmd::NEW => NEW,
        cmd::NEW_WINDOW => NEW_WINDOW,
        cmd::OPEN => OPEN,
        cmd::SAVE => SAVE,
        cmd::SAVE_AS => SAVE_AS,
        cmd::SETTINGS => SETTINGS,
        cmd::EXIT => EXIT,
        cmd::TAB_CLOSE => CLOSE,
        cmd::TAB_COPY_PATH => COPY,
        cmd::TAB_FOLDER => FOLDER,
        cmd::HELP => HELP,
        cmd::UPDATES => UPDATES,
        cmd::ABOUT => NOTE,
        cmd::TOUR => TIP,
        cmd::UNDO => UNDO,
        cmd::REDO => REDO,
        cmd::REVERT => REVERT,
        cmd::CUT => CUT,
        cmd::COPY | cmd::TABLE_COPY | cmd::CODE_COPY => COPY,
        cmd::PASTE => PASTE,
        cmd::DELETE | cmd::TABLE_DELETE => DELETE,
        cmd::SELECT_ALL => SELECT_ALL,
        cmd::SELECT_QUOTED => SELECT_TEXT,
        cmd::COPY_QUOTED | cmd::COPY_LINK => COPY,
        cmd::OPEN_LINK => OPEN_LINK,
        cmd::WORD_FIRST => TO_TOP,
        cmd::WORD_FIND => FIND,
        cmd::WORD_REPLACE => REPLACE,
        cmd::BULB => TIP,
        cmd::DUPLICATE => DUPLICATE,
        cmd::MOVE_UP => ARROW_UP,
        cmd::MOVE_DOWN => ARROW_DOWN,
        cmd::COLUMN_LEFT => ARROW_LEFT,
        cmd::COLUMN_RIGHT => ARROW_RIGHT,
        cmd::FIND | cmd::FIND_FILE => FIND,
        cmd::SEARCH_FILES => SEARCH_FILES,
        cmd::FIND_NEXT => DOWN,
        cmd::FIND_PREVIOUS => UP,
        cmd::REPLACE | cmd::REPLACE_FILES => REPLACE,
        cmd::BOLD => BOLD,
        cmd::ITALIC => ITALIC,
        cmd::STRIKE => STRIKE,
        cmd::CODE => CODE,
        cmd::LINK => LINK,
        cmd::IMAGE => PICTURE,
        cmd::BULLETS => BULLETS,
        cmd::NUMBERS => NUMBERS,
        cmd::TASKS => TASKS,
        cmd::QUOTE => QUOTE,
        cmd::CODE_BLOCK => CODE_BLOCK,
        cmd::TABLE | cmd::TABLE_SIZE => TABLE,
        cmd::RULE => RULE,
        cmd::FOOTNOTE => FOOTNOTE,
        cmd::VIEW_EDITOR => EDITOR,
        cmd::VIEW_SPLIT => SPLIT,
        cmd::VIEW_PREVIEW => PREVIEW,
        cmd::TOOLBAR => TOOLBAR,
        cmd::HIDE_BUTTON => CLOSE,
        cmd::CHOOSE_BUTTONS => SETTINGS,
        cmd::WRAP => WRAP,
        cmd::LINE_NUMBERS => LINE_NUMBERS,
        cmd::INDENT_LINES => INDENT_LINES,
        cmd::ZOOM_IN => ZOOM_IN,
        cmd::ZOOM_OUT => ZOOM_OUT,
        cmd::ZOOM_RESET => ZOOM_RESET,
        cmd::THEME_SYSTEM => SYSTEM,
        cmd::THEME_LIGHT => LIGHT,
        cmd::THEME_DARK => DARK,
        cmd::GLOSSY => GLOSSY,
        cmd::MATTE => MATTE,
        cmd::GROUP_NAMES => GROUP_NAMES,
        cmd::COLOURED_ICONS => SWATCHES,
        cmd::ROW_ABOVE => ROW_ABOVE,
        cmd::ROW_BELOW => ROW_BELOW,
        cmd::ROW_DELETE => ROW_DELETE,
        cmd::COLUMN_BEFORE => COLUMN_BEFORE,
        cmd::COLUMN_AFTER => COLUMN_AFTER,
        cmd::COLUMN_DELETE => COLUMN_DELETE,
        cmd::TABLE_TIDY => TIDY,
        cmd::CODE_LANGUAGE | cmd::MODE_MENU => LANGUAGE,
        cmd::PRINT => PRINT,
        cmd::GO_TO => GO_TO,
        cmd::COMMENT => COMMENT,
        cmd::PARTNER => PARTNER,
        cmd::FOLD => FOLD,
        cmd::UNFOLD => UNFOLD,
        cmd::FOLD_ALL => FOLD_ALL,
        cmd::UNFOLD_ALL => UNFOLD_ALL,
        cmd::UPPER => UPPER,
        cmd::LOWER => LOWER,
        cmd::SORT => SORT,
        cmd::SORT_BACK => SORT_BACK,
        cmd::UNIQUE => UNIQUE,
        cmd::NO_EMPTY => NO_EMPTY,
        cmd::TRIM => TRIM,
        cmd::DATE => DATE,
        cmd::SPACES => SPACES,
        cmd::MINIMAP => MINIMAP,
        cmd::EXPLORER => EXPLORER,
        cmd::ON_TOP => PIN,
        cmd::OPEN_FOLDER => FOLDER_OPEN,
        cmd::CLOSE_FOLDER => CLOSE_FOLDER,
        cmd::CLOSE_FOLDERS => FOLD_ALL,
        cmd::TREE_OPEN => OPEN,
        cmd::TREE_NEW_FILE => NEW_FILE,
        cmd::TREE_NEW_FOLDER => NEW_FOLDER,
        cmd::TREE_RENAME => EDITOR,
        cmd::TREE_DELETE => DELETE,
        cmd::EXPLORER_SIDE => OTHER_SIDE,
        cmd::EXPLORER_SETTINGS => SETTINGS,
        cmd::MARKDOWN => MARKDOWN,
        cmd::PLAIN => PLAIN,
        // In the order of the kinds of alerts.
        cmd::ALERT.. if command < cmd::ALERT + 5 => {
            [NOTE, TIP, IMPORTANT, WARNING, CAUTION][(command - cmd::ALERT) as usize]
        }
        _ => return None,
    })
}

/// The colour of an icon in the toolbar and in menus. The others have the colour of text.
pub fn colour(icon: &str, dark: bool) -> Option<u32> {
    let [on_light, on_dark] = match icon {
        OPEN | ALERT | PASTE | LIGHT | GLOSSY | WARNING => [0xA86A00, 0xF2C14E],
        SAVE | SAVE_AS | UNDO | REDO | REVERT | LINK | HISTORY | HEADING | TEXT_STYLE | NOTE => [0x0A55B8, 0x6CAEFF],
        CHANGES | ASIDE => [0xA86A00, 0xF2C14E],
        COMMENT => [0x1C7430, 0x7FD08A],
        PARTNER | FOLDING => [0x6A37C2, 0xC3A2FF],
        GO_TO | SORT | SORT_BACK => [0x0B6E63, 0x5CCFB4],
        TEXT_TOOLS | UPPER | LOWER | MARKDOWN | PRINT => [0x0A55B8, 0x6CAEFF],
        DATE | KEYBOARD => [0x1C7430, 0x7FD08A],
        FILES | FOLDER | FOLDER_OPEN | NEW_FOLDER | CLOSE_FOLDER | JAVASCRIPT => [0xA86A00, 0xF2C14E],
        CSS | PYTHON | TYPESCRIPT | POWERSHELL | C | CPP | DOCKER | LUA | VISUAL_BASIC => [0x0A55B8, 0x6CAEFF],
        LETTER_P | LETTER_R => [0x0A55B8, 0x6CAEFF],
        HTML | RUST | SVELTE | SWIFT | JAVA => [0xB3421B, 0xFF9D7A],
        FILE_CODE | C_SHARP | PHP | KOTLIN | HASKELL | JULIA | SHADER => [0x6A37C2, 0xC3A2FF],
        JSON | NIM | ZIG | MAKE => [0xA86A00, 0xF2C14E],
        TERMINAL | VUE => [0x1C7430, 0x7FD08A],
        GOLANG | DART | DATABASE | LATEX | CONFIG | GROOVY | OBJECTIVE_C => [0x0B6E63, 0x5CCFB4],
        RUBY | SCALA | SASS => [0xB3261E, 0xFF8A80],
        INDENT => [0x0B6E63, 0x5CCFB4],
        WINDOW | MOUSE => [0x6A37C2, 0xC3A2FF],
        FIND | REPLACE | SEARCH_FILES | TABLE | ZOOM_IN | ZOOM_OUT | ZOOM_RESET => [0x0B6E63, 0x5CCFB4],
        ROW_ABOVE | ROW_BELOW | COLUMN_BEFORE | COLUMN_AFTER => [0x0B6E63, 0x5CCFB4],
        OPEN_LINK => [0x0A55B8, 0x6CAEFF],
        TO_TOP => [0x6A37C2, 0xC3A2FF],
        UPDATES | BULLETS | NUMBERS | TASKS | PICTURE | TIP => [0x1C7430, 0x7FD08A],
        HELP | QUOTE | CODE_BLOCK | FOOTNOTE | DARK | COLOURS | SWATCHES | IMPORTANT => [0x6A37C2, 0xC3A2FF],
        EDITOR => [0xB3421B, 0xFF9D7A],
        UNIQUE | NO_EMPTY | TRIM | DELETE | EXIT | CAUTION | ROW_DELETE | COLUMN_DELETE => [0xB3261E, 0xFF8A80],
        _ => return None,
    };
    Some(if dark { on_dark } else { on_light })
}

/// The size of the small icons, at 96 dots per inch.
pub const SMALL: i32 = 14;

/// The font for icons of this many pixels.
pub fn font(size: i32) -> HFONT {
    let mut font = LOGFONTW {
        lfHeight: -size,
        // Icons have thin lines in every direction, which ClearType only makes smooth sideways.
        lfQuality: ANTIALIASED_QUALITY,
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    unsafe {
        for (slot, unit) in font.lfFaceName.iter_mut().zip(NAME.as_wide()) {
            *slot = *unit;
        }
        CreateFontIndirectW(&font)
    }
}

/// An icon as a square picture: the red, green, blue and opacity of each pixel, row by row from the top.
pub fn image(icon: &str, size: i32, colour: u32) -> Vec<u8> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            // Below zero: from the top down.
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut shades = vec![0u32; (size * size) as usize];
    unsafe {
        let dc = CreateCompatibleDC(None);
        let mut pixels = std::ptr::null_mut();
        if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) {
            let font = font(size);
            let before = [SelectObject(dc, bitmap.into()), SelectObject(dc, font.into())];
            // White on black: how bright it is says how much of a pixel is covered.
            SetTextColor(dc, COLORREF(0xFF_FFFF));
            SetBkMode(dc, TRANSPARENT);
            let mut text: Vec<u16> = icon.encode_utf16().collect();
            let mut area = RECT { left: 0, top: 0, right: size, bottom: size };
            DrawTextW(dc, &mut text, &mut area, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP | DT_NOPREFIX);
            let _ = GdiFlush();
            let count = shades.len();
            shades.copy_from_slice(std::slice::from_raw_parts(pixels.cast(), count));
            for object in before {
                SelectObject(dc, object);
            }
            let _ = DeleteObject(font.into());
            let _ = DeleteObject(bitmap.into());
        }
        let _ = DeleteDC(dc);
    }
    let [_, red, green, blue] = colour.to_be_bytes();
    shades.into_iter().flat_map(|shade| [red, green, blue, shade as u8]).collect()
}

/// The program's own icon, made smooth in sizes that its file doesn't have.
pub fn program(size: i32) -> Result<HICON> {
    unsafe {
        let module = GetModuleHandleW(None)?;
        // The number that `build.rs` gives it.
        LoadIconWithScaleDown(Some(module.into()), PCWSTR(1 as *const u16), size, size)
    }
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
    fn an_icon_becomes_a_picture_with_smooth_edges() {
        load();
        let size = 21;
        let picture = image(DOWN, size, 0x123456);
        assert_eq!(picture.len(), (size * size * 4) as usize);
        assert!(picture.chunks(4).all(|pixel| pixel[..3] == [0x12, 0x34, 0x56]));
        let covered = |rows: std::ops::Range<i32>| {
            let part = &picture[(rows.start * size * 4) as usize..(rows.end * size * 4) as usize];
            part.chunks(4).map(|pixel| pixel[3] as u32).sum::<u32>()
        };
        // It is a small arrow in the middle.
        assert!(covered(8..15) > 1000 && covered(0..5) == 0 && covered(17..21) == 0);
        assert!(picture.chunks(4).any(|pixel| (30..220).contains(&pixel[3])));
    }

    #[test]
    fn every_language_has_an_icon_with_a_colour() {
        for language in mdcore::languages::LANGUAGES {
            let icon = of_kind(Kind::Code(language));
            assert!(colour(icon, true).is_some() && colour(icon, false).is_some(), "{}", language.name);
            // Those without an icon of their own have the one for any code.
            assert_eq!(icon == FILE_CODE, ["Protobuf", "XML"].contains(&language.name), "{}", language.name);
        }
        assert_eq!([Kind::Markdown, Kind::Plain].map(of_kind), [MARKDOWN, PLAIN]);
    }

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
