//! Colours, as 0xRRGGBB.
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::core::w;

pub struct Theme {
    pub dark: bool,
    pub editor: u32,
    pub page: u32,
    /// Beside the page, where the preview is wider than that.
    pub desk: u32,
    /// The edges of the page.
    pub edge: u32,
    pub bar: u32,
    pub hover: u32,
    pub pressed: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub faint: u32,
    pub heading: u32,
    pub accent: u32,
    pub selection: u32,
    pub code: u32,
    /// Behind highlighted text.
    pub mark: u32,
    /// What was searched for: lines around or below it, and what is behind it.
    pub found: [u32; 2],
    /// Behind the one of them that is selected.
    pub current: u32,
    /// Text on these two.
    pub on_found: u32,
    pub keyword: u32,
    pub string: u32,
    pub number: u32,
    pub comment: u32,
    /// The rest is only for source code in the editor.
    pub types: u32,
    pub names: u32,
    pub special: u32,
    pub bad: u32,
    /// What changed since the last commit: other, new and deleted.
    pub changes: [u32; 3],
    /// Note, tip, important, warning, caution.
    pub alerts: [u32; 5],
}

const ON_LIGHT: Theme = Theme {
    dark: false,
    editor: 0xFFFFFF,
    page: 0xFFFFFF,
    desk: 0xE9ECF1,
    edge: 0xD3D8E0,
    bar: 0xF6F7F9,
    hover: 0xE7E9ED,
    pressed: 0xDCE6F5,
    border: 0xD9DDE3,
    text: 0x1F2328,
    muted: 0x59636E,
    faint: 0x9AA2AC,
    heading: 0x0B3D91,
    accent: 0x0A60CC,
    selection: 0xBBD7FB,
    code: 0xF3F5F7,
    mark: 0xFFEE9E,
    found: [0xC98500, 0xFFD24D],
    current: 0xFF9632,
    on_found: 0x1F2328,
    keyword: 0xB3261E,
    string: 0x0A5C36,
    number: 0x0550AE,
    comment: 0x6A737D,
    types: 0x8A4600,
    names: 0x7A3E9D,
    special: 0x006D77,
    bad: 0xC2185B,
    changes: [0x9A6700, 0x1A7F37, 0xCF222E],
    alerts: [0x0969DA, 0x1A7F37, 0x8250DF, 0x9A6700, 0xD1242F],
};

pub static LIGHT: Theme = ON_LIGHT;

/// For plain text on paper, which has no boxes.
pub static PAPER: Theme = Theme { code: 0xFFFFFF, ..ON_LIGHT };

pub static DARK: Theme = Theme {
    dark: true,
    editor: 0x1C1E21,
    page: 0x1C1E21,
    desk: 0x131416,
    edge: 0x2C3036,
    bar: 0x25282C,
    hover: 0x34383E,
    pressed: 0x2B4263,
    border: 0x3A3F46,
    text: 0xDDE1E6,
    muted: 0x9BA4AF,
    faint: 0x6D7681,
    heading: 0x8AB8FF,
    accent: 0x6CAEFF,
    selection: 0x2F4F7A,
    code: 0x282B30,
    mark: 0x5E4D14,
    found: [0xF2B705; 2],
    current: 0xFF8A1F,
    on_found: 0x1C1E21,
    keyword: 0xFF8F85,
    string: 0x8FD6A8,
    number: 0x8CC4FF,
    comment: 0x8B949E,
    types: 0xE5B567,
    names: 0xC9A5F7,
    special: 0x6FC7CF,
    bad: 0xFF7EB6,
    changes: [0xE2B34A, 0x7BC47F, 0xF0857D],
    alerts: [0x4493F8, 0x3FB950, 0xAB7DF8, 0xD29922, 0xF85149],
};

pub fn of(choice: mdcore::settings::Theme) -> &'static Theme {
    use mdcore::settings::Theme as Choice;
    let dark = match choice {
        Choice::System => system_is_dark(),
        Choice::Light => false,
        Choice::Dark => true,
    };
    if dark { &DARK } else { &LIGHT }
}

/// Windows and Scintilla store colours as 0xBBGGRR.
pub fn bgr(colour: u32) -> isize {
    ((colour & 0xFF) << 16 | (colour & 0xFF00) | colour >> 16) as isize
}

fn system_is_dark() -> bool {
    let mut light = 1u32;
    let mut size = 4u32;
    unsafe {
        let _ = RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&raw mut light as _),
            Some(&mut size),
        );
    }
    light == 0
}
