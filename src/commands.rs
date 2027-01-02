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
pub const APPEARANCE_MENU: u16 = 59;
pub const PRINT: u16 = 60;
/// Tools for any text, all of them for lines of the source but `DATE`.
pub const GO_TO: u16 = 61;
pub const UPPER: u16 = 62;
pub const LOWER: u16 = 63;
pub const SORT: u16 = 64;
pub const SORT_BACK: u16 = 65;
pub const UNIQUE: u16 = 66;
pub const NO_EMPTY: u16 = 67;
pub const TRIM: u16 = 68;
pub const DATE: u16 = 69;
pub const NEXT_CHANGE: u16 = 320;
pub const PREVIOUS_CHANGE: u16 = 321;
/// Use Git in this folder.
pub const TRUST_GIT: u16 = 322;
/// The page of the panel with all files that changed.
pub const SHOW_CHANGES: u16 = 323;
/// The branches to go to.
pub const BRANCHES: u16 = 324;
/// Suggests words that go on from the one at the caret.
pub const SUGGEST: u16 = 325;
/// Selects the text in the quotation marks around the caret.
pub const SELECT_QUOTED: u16 = 326;
/// The menu of the light bulb, and what only that has. The first place of a word can be where it is defined.
pub const BULB: u16 = 327;
pub const WORD_FIRST: u16 = 328;
pub const WORD_FIND: u16 = 329;
pub const WORD_REPLACE: u16 = 330;
pub const COPY_QUOTED: u16 = 331;
pub const OPEN_LINK: u16 = 332;
pub const COPY_LINK: u16 = 333;
/// Shows or hides spaces, tabs and line ends.
pub const SPACES: u16 = 70;
/// Shows or hides the lines at the indentation of code.
pub const INDENT_LINES: u16 = 335;
/// The page of the panel with what was put aside.
pub const ASIDES: u16 = 336;
/// What the document is shown as.
pub const PLAIN: u16 = 71;
pub const MARKDOWN: u16 = 72;
/// The parts of the status bar that have a menu.
pub const MODE_MENU: u16 = 73;
pub const EOL_MENU: u16 = 74;
pub const ENCODING_MENU: u16 = 75;
/// `ENCODING + index` into the encodings.
pub const ENCODING: u16 = 76;
/// For documents that are code.
pub const COMMENT: u16 = 81;
/// Goes to the other bracket.
pub const PARTNER: u16 = 82;
pub const FOLD: u16 = 83;
pub const UNFOLD: u16 = 84;
pub const FOLD_ALL: u16 = 85;
pub const UNFOLD_ALL: u16 = 86;
/// Shows or hides the small picture of the text.
pub const MINIMAP: u16 = 87;
/// For the tabs. The last ones are about the tab that was clicked.
pub const TAB_NEXT: u16 = 88;
pub const TAB_PREVIOUS: u16 = 89;
pub const TAB_CLOSE: u16 = 90;
pub const TAB_CLOSE_OTHERS: u16 = 91;
pub const TAB_CLOSE_ALL: u16 = 92;
pub const TAB_COPY_PATH: u16 = 93;
pub const TAB_FOLDER: u16 = 94;
pub const NEW_WINDOW: u16 = 95;
/// For the panel with the files of a folder. Those with `TREE` are about the selected row.
pub const EXPLORER: u16 = 96;
pub const OPEN_FOLDER: u16 = 97;
pub const CLOSE_FOLDER: u16 = 98;
pub const CLOSE_FOLDERS: u16 = 99;
pub const TREE_OPEN: u16 = 164;
pub const EXPLORER_SIDE: u16 = 165;
pub const EXPLORER_SETTINGS: u16 = 166;
pub const TREE_NEW_FILE: u16 = 167;
pub const TREE_NEW_FOLDER: u16 = 168;
pub const TREE_RENAME: u16 = 169;
pub const TREE_DELETE: u16 = 198;
pub const FIND_FILE: u16 = 199;
pub const NEW: u16 = 100;
pub const OPEN: u16 = 101;
pub const SAVE: u16 = 102;
pub const SAVE_AS: u16 = 103;
pub const EXIT: u16 = 104;
pub const SETTINGS: u16 = 105;
pub const HELP: u16 = 106;
pub const UPDATES: u16 = 107;
pub const ABOUT: u16 = 108;
/// Shows what a new user sees once.
pub const TOUR: u16 = 139;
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
/// Looks for a text in all files of the folder, and goes through what was found.
pub const SEARCH_FILES: u16 = 126;
/// The same, with the row to replace it.
pub const REPLACE_FILES: u16 = 334;
pub const RESULT_NEXT: u16 = 127;
pub const RESULT_PREVIOUS: u16 = 128;
/// How wide the panel at the bottom is.
pub const PANEL_FULL_WIDTH: u16 = 129;
pub const PANEL_TEXT_WIDTH: u16 = 109;
/// Whether the search in all files leaves out what a `.gitignore` does.
pub const SEARCH_IGNORED: u16 = 138;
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
pub const MATTE: u16 = 161;
pub const GLOSSY: u16 = 162;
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
/// Hides the button that was clicked with the right button, and opens the window to choose all of them in.
pub const HIDE_BUTTON: u16 = 337;
pub const CHOOSE_BUTTONS: u16 = 338;
/// Brings back the text as it was when the file was opened.
pub const REVERT: u16 = 339;
/// Shows the names of groups in the toolbar, or not.
pub const GROUP_NAMES: u16 = 340;
/// Whether the window stays in front of those of other programs.
pub const ON_TOP: u16 = 49;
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
/// `RECENT_FOLDER + index`.
pub const RECENT_FOLDER: u16 = 220;
/// `TAB + index`, only in the list of tabs.
pub const TAB: u16 = 300;

/// Whether a command writes in the document. Its shortcut does nothing while the keyboard is somewhere else.
pub fn writes(command: u16) -> bool {
    matches!(command, MOVE_UP | MOVE_DOWN | BOLD..=IMAGE | NUMBERS..=TABLE_SIZE | UPPER..=DATE | COMMENT | SUGGEST)
        || (HEADING..=HEADING + 6).contains(&command)
}

/// Whether a command is about markdown or the preview, so that it does nothing in plain text and code.
pub fn formats(command: u16) -> bool {
    matches!(command, BOLD..=IMAGE | NUMBERS..=TABLE_SIZE | VIEW_EDITOR..=VIEW_PREVIEW)
        || matches!(command, ALERT..ROW_ABOVE | HEADING_MENU..=ALERT_MENU)
        || (HEADING..=HEADING + 6).contains(&command)
}

/// Whether a command does something with a document, and so nothing while none is open.
pub fn needs_text(command: u16) -> bool {
    writes(command)
        || formats(command)
        || matches!(command, REVERT | SAVE | SAVE_AS | PRINT | TAB_CLOSE | GO_TO..=DATE | PLAIN..=UNFOLD_ALL)
        || matches!(command, UNDO..=EOL_LF | REPLACE_ONE..=FIND_CLOSE | FIND_CASE | FIND_WORD | ROW_ABOVE..=CODE_COPY)
}

/// Whether a command can be for a text box, such as the one for the name of a file.
pub fn is_for_boxes(command: u16) -> bool {
    matches!(command, CUT | COPY | PASTE | DELETE | SELECT_ALL)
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
        (a, VK_A, APPEARANCE_MENU),
        (c, VK_P, PRINT), (c, VK_G, GO_TO), (c | s, VK_U, UPPER), (c, VK_U, LOWER), (ACCEL_VIRT_FLAGS(0), VK_F5, DATE),
        (a, VK_F5, NEXT_CHANGE), (a | s, VK_F5, PREVIOUS_CHANGE),
        (a, VK_H, HELP_MENU), (ACCEL_VIRT_FLAGS(0), VK_F1, HELP),
        (c, VK_OEM_2, COMMENT), (c, VK_DIVIDE, COMMENT), (c, VK_M, PARTNER),
        (c, VK_SPACE, SUGGEST), (c, VK_OEM_7, SELECT_QUOTED), (c, VK_OEM_PERIOD, BULB),
        (c | s, VK_OEM_4, FOLD), (c | s, VK_OEM_6, UNFOLD),
        (a, VK_UP, MOVE_UP), (a, VK_DOWN, MOVE_DOWN),
        (c, VK_OEM_PLUS, ZOOM_IN), (c, VK_ADD, ZOOM_IN), (c, VK_OEM_MINUS, ZOOM_OUT), (c, VK_SUBTRACT, ZOOM_OUT),
        (c, VK_0, ZOOM_RESET),
        (c, VK_TAB, TAB_NEXT), (c | s, VK_TAB, TAB_PREVIOUS), (c, VK_NEXT, TAB_NEXT), (c, VK_PRIOR, TAB_PREVIOUS),
        (c, VK_W, TAB_CLOSE), (c, VK_F4, TAB_CLOSE),
        (c | s, VK_B, EXPLORER), (c | s, VK_O, OPEN_FOLDER), (c | s, VK_P, FIND_FILE),
        (c | s, VK_F, SEARCH_FILES), (c | s, VK_H, REPLACE_FILES), (c | s, VK_G, SHOW_CHANGES),
        (ACCEL_VIRT_FLAGS(0), VK_F4, RESULT_NEXT), (s, VK_F4, RESULT_PREVIOUS),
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
