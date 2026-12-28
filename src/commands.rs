//! Command numbers and keyboard shortcuts.
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::Result;

pub const FILE_MENU: u16 = 50;
pub const EDIT_MENU: u16 = 51;
pub const VIEW_MENU: u16 = 52;
pub const HEADING_MENU: u16 = 53;
pub const INSERT_MENU: u16 = 54;
pub const ALERT_MENU: u16 = 55;
/// The buttons that don't fit in each row of the toolbar.
pub const MORE_MENU: u16 = 56;
pub const MORE_INSERT_MENU: u16 = 57;
pub const HELP_MENU: u16 = 58;
pub const NEW: u16 = 100;
pub const OPEN: u16 = 101;
pub const SAVE: u16 = 102;
pub const SAVE_AS: u16 = 103;
pub const EXIT: u16 = 104;
pub const SETTINGS: u16 = 105;
pub const HELP: u16 = 106;
pub const UPDATES: u16 = 107;
pub const ABOUT: u16 = 108;
pub const UNDO: u16 = 110;
pub const REDO: u16 = 111;
pub const CUT: u16 = 112;
pub const COPY: u16 = 113;
pub const PASTE: u16 = 114;
pub const SELECT_ALL: u16 = 115;
pub const FIND: u16 = 116;
pub const FIND_NEXT: u16 = 117;
pub const FIND_PREVIOUS: u16 = 118;
pub const REPLACE: u16 = 119;
pub const DELETE: u16 = 120;
pub const MOVE_UP: u16 = 121;
pub const MOVE_DOWN: u16 = 122;
pub const DUPLICATE: u16 = 123;
pub const EOL_CRLF: u16 = 124;
pub const EOL_LF: u16 = 125;
pub const BOLD: u16 = 130;
pub const ITALIC: u16 = 131;
pub const STRIKE: u16 = 132;
pub const CODE: u16 = 133;
pub const LINK: u16 = 134;
pub const BULLETS: u16 = 135;
pub const QUOTE: u16 = 136;
pub const IMAGE: u16 = 137;
/// `HEADING + level`, where 0 is normal text.
pub const HEADING: u16 = 140;
pub const VIEW_EDITOR: u16 = 150;
pub const VIEW_SPLIT: u16 = 151;
pub const VIEW_PREVIEW: u16 = 152;
pub const WRAP: u16 = 153;
pub const LINE_NUMBERS: u16 = 154;
pub const ZOOM_IN: u16 = 155;
pub const ZOOM_OUT: u16 = 156;
pub const ZOOM_RESET: u16 = 157;
pub const THEME_SYSTEM: u16 = 158;
pub const THEME_LIGHT: u16 = 159;
pub const THEME_DARK: u16 = 160;
pub const TOOLBAR_GROUPS: u16 = 161;
pub const TOOLBAR_GLOSSY: u16 = 162;
pub const COLOURED_ICONS: u16 = 163;
pub const NUMBERS: u16 = 170;
pub const TASKS: u16 = 171;
pub const CODE_BLOCK: u16 = 172;
pub const TABLE: u16 = 173;
pub const RULE: u16 = 174;
pub const FOOTNOTE: u16 = 175;
/// Asks for the size of a table, and then does `TABLE`.
pub const TABLE_SIZE: u16 = 176;
/// Shows or hides the second row of the toolbar.
pub const TOOLBAR: u16 = 177;
/// Buttons of the bar for Find and Replace.
pub const FIND_CASE: u16 = 178;
pub const FIND_WORD: u16 = 179;
pub const REPLACE_ONE: u16 = 147;
pub const REPLACE_ALL: u16 = 148;
pub const FIND_CLOSE: u16 = 149;
/// `ALERT + index` into the kinds of alerts.
pub const ALERT: u16 = 180;
/// Changes to the table with the caret. Moving a row up or down is `MOVE_UP` and `MOVE_DOWN`.
pub const ROW_ABOVE: u16 = 185;
pub const ROW_BELOW: u16 = 186;
pub const ROW_DELETE: u16 = 187;
pub const COLUMN_BEFORE: u16 = 188;
pub const COLUMN_AFTER: u16 = 189;
pub const COLUMN_LEFT: u16 = 190;
pub const COLUMN_RIGHT: u16 = 191;
pub const COLUMN_DELETE: u16 = 192;
pub const TABLE_COPY: u16 = 193;
pub const TABLE_TIDY: u16 = 194;
pub const TABLE_DELETE: u16 = 195;
pub const CODE_LANGUAGE: u16 = 196;
pub const CODE_COPY: u16 = 197;
/// `RECENT + index`.
pub const RECENT: u16 = 200;

/// Whether a command changes how the program looks or works from then on.
pub fn is_choice(command: u16) -> bool {
    matches!(command, SETTINGS | THEME_SYSTEM..=COLOURED_ICONS | TOOLBAR)
}

/// Whether a command writes in the document. Its shortcut does nothing while the keyboard is somewhere else.
pub fn writes(command: u16) -> bool {
    matches!(command, MOVE_UP | MOVE_DOWN | BOLD..=IMAGE | NUMBERS..=TABLE_SIZE)
        || (HEADING..=HEADING + 6).contains(&command)
}

/// All shortcuts, or only those that leave the text as it is.
pub fn accelerators(writing: bool) -> Result<HACCEL> {
    let (c, s, a) = (FCONTROL, FSHIFT, FALT);
    let mut table = vec![
        (c, VK_N, NEW), (c, VK_O, OPEN), (c, VK_S, SAVE), (c | s, VK_S, SAVE_AS), (c, VK_OEM_COMMA, SETTINGS),
        (c, VK_F, FIND), (c, VK_H, REPLACE), (ACCEL_VIRT_FLAGS(0), VK_F3, FIND_NEXT), (s, VK_F3, FIND_PREVIOUS),
        (c, VK_B, BOLD), (c, VK_I, ITALIC), (c, VK_E, CODE), (c, VK_K, LINK), (c | s, VK_I, IMAGE), (c | s, VK_X, STRIKE),
        (c | s, VK_7, NUMBERS), (c | s, VK_T, TASKS), (c | s, VK_E, CODE_BLOCK), (c | s, VK_8, BULLETS), (c | s, VK_9, QUOTE),
        (c | s, VK_1, VIEW_EDITOR), (c | s, VK_2, VIEW_SPLIT), (c | s, VK_3, VIEW_PREVIEW),
        (a, VK_Z, WRAP), (a, VK_F, FILE_MENU), (a, VK_E, EDIT_MENU), (a, VK_I, INSERT_MENU), (a, VK_V, VIEW_MENU),
        (a, VK_H, HELP_MENU), (ACCEL_VIRT_FLAGS(0), VK_F1, HELP),
        (a, VK_UP, MOVE_UP), (a, VK_DOWN, MOVE_DOWN),
        (c, VK_OEM_PLUS, ZOOM_IN), (c, VK_ADD, ZOOM_IN), (c, VK_OEM_MINUS, ZOOM_OUT), (c, VK_SUBTRACT, ZOOM_OUT),
        (c, VK_0, ZOOM_RESET),
    ];
    for level in 1..=6 {
        table.push((c, VIRTUAL_KEY(VK_0.0 + level), HEADING + level));
    }
    let table: Vec<ACCEL> = table
        .into_iter()
        .filter(|(_, _, command)| writing || !writes(*command))
        .map(|(modifiers, key, cmd)| ACCEL { fVirt: FVIRTKEY | modifiers, key: key.0, cmd })
        .collect();
    unsafe { CreateAcceleratorTableW(&table) }
}
