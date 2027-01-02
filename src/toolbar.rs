//! The toolbar: which buttons it has, where they go, drawing them, and the tip with a button's name.
use std::cell::{Cell, Ref, RefCell};

use mdcore::languages::{Kind, LANGUAGES, Language};
use mdcore::settings::{Design, View};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;

use crate::canvas::{Canvas, Round, inside};
use crate::commands as cmd;
use crate::gloss;
use crate::find_bar::{self, Places, Shown};
use crate::icons;
use crate::menu::Look;
use crate::theme::{Theme, bgr};
use crate::tip::Tip;
use crate::toolbar_buttons::{self, Hidden};

/// Sizes at 96 dots per inch.
struct Sizes {
    rows: [i32; 2],
    /// From the top of a row to its buttons, and how high those are.
    top: i32,
    button: i32,
    icon: i32,
    /// Between the buttons of a group, and what comes to that between two groups.
    gap: i32,
    between: i32,
    margin: i32,
    /// How far the box of a group goes around its buttons.
    around: i32,
    round: i32,
}

const MATTE: Sizes = Sizes {
    rows: [38; 2], top: 7, button: 24, icon: 32,
    gap: 3, between: 10, margin: 9, around: 3, round: 5,
};
const GLOSSY: Sizes = Sizes {
    rows: [39; 2], top: 6, button: 26, icon: 34,
    gap: 0, between: 10, margin: 7, around: 1, round: 6,
};
/// The height of a group's name. Only those in the second row can be shown, which is so much higher then.
const NAME: i32 = 14;
const ARROW: i32 = 12;
const LIST: i32 = 112;

/// The colours of a toolbar. Several shades go from top to bottom.
struct Skin {
    rows: [[u32; 2]; 2],
    /// The two lines between rows.
    line: [u32; 2],
    /// The box of a group, its border, and the bright line inside or below that.
    group: &'static [u32],
    border: u32,
    shine: u32,
    /// Between two buttons that touch.
    divider: u32,
    name: [u32; 2],
    /// A button under the mouse: the colour and how much of it there is, or `None` for clear glass.
    hover: Option<(u32, u32)>,
    disabled: u32,
}

const MATTE_DARK: Skin = Skin {
    rows: [[0x363B42, 0x2B2F35]; 2],
    line: [0x15171A, 0x4A5059],
    group: &[0x30343A],
    border: 0x191C1F,
    shine: 0x474D55,
    divider: 0x30343A,
    name: [0x24272B, 0xAEB7C2],
    hover: None,
    disabled: 0x737C87,
};
const MATTE_LIGHT: Skin = Skin {
    rows: [[0xFBFCFE, 0xE3E9F1]; 2],
    line: [0xB9C4D2, 0xFFFFFF],
    group: &[0xF4F7FB],
    border: 0xBBC6D4,
    shine: 0xFFFFFF,
    divider: 0xF4F7FB,
    name: [0xD9E3F0, 0x3E5371],
    hover: None,
    disabled: 0x9AA2AC,
};
const GLOSSY_DARK: Skin = Skin {
    rows: [[0x3B4046, 0x2D3136], [0x31353A, 0x25282C]],
    line: [0x141618, 0x484E56],
    group: &gloss::DARK.raised,
    border: 0x14161A,
    shine: 0x4A5058,
    divider: 0x22262B,
    name: [0x202327, 0xAEB7C2],
    hover: Some((0xFFFFFF, 28)),
    disabled: 0x7F8893,
};
const GLOSSY_LIGHT: Skin = Skin {
    rows: [[0xF4F5F7, 0xDADEE4], [0xEDEFF3, 0xD5D9E0]],
    line: [0xA9B0BA, 0xFFFFFF],
    group: &gloss::LIGHT.raised,
    border: 0x9DA5B0,
    shine: 0xFFFFFF,
    divider: 0xC6CCD5,
    name: [0xD3D8DF, 0x3D4650],
    hover: Some((0x000000, 22)),
    disabled: 0x9AA2AC,
};

pub const HEADINGS: [&str; 7] =
    ["Normal text", "Heading 1", "Heading 2", "Heading 3", "Heading 4", "Heading 5", "Heading 6"];

/// What the buttons depend on.
#[derive(Clone, Copy, PartialEq)]
pub struct State {
    pub view: View,
    /// The heading level of the line with the caret, 0 for normal text.
    pub heading: usize,
    /// Whether a document is open, and whether its text can be changed.
    pub has_text: bool,
    pub typing: bool,
    /// Whether the caret is in a table or in code of the preview.
    pub in_table: bool,
    pub in_code: bool,
    pub undo: bool,
    pub redo: bool,
    /// Whether the second row is shown.
    pub second: bool,
    /// What the document is. Only markdown has other views.
    pub kind: Kind,
    /// Whether its language has comments that can be made of lines.
    pub comments: bool,
    /// What is switched on in the editor.
    pub wrap: bool,
    pub numbers: bool,
    pub spaces: bool,
    pub map: bool,
    /// Whether the files of a folder are shown, or `None` where they can't be.
    pub explorer: Option<bool>,
    pub design: Design,
    pub group_names: bool,
    /// Whether icons have colours.
    pub coloured: bool,
    /// The buttons that somebody doesn't want to see.
    pub hidden: Hidden,
    /// Whether the window stays in front of those of other programs.
    pub on_top: bool,
    /// Whether the small window for a line is open.
    pub asks_line: bool,
    /// The bar for Find and Replace: its options, and whether anything was found.
    pub find: Shown,
    /// Whether the panel with the search in all files is open.
    pub searches: bool,
    pub case: bool,
    pub word: bool,
    pub found: bool,
}

/// What a button shows.
#[derive(Clone, Copy)]
enum Face {
    Text(&'static str),
    Icon(&'static str),
    /// An icon with an arrow, for a button that opens something.
    Opens(&'static str),
    /// Text with an arrow, in a fixed width because the text changes.
    List(&'static str),
    /// Letters instead of an icon, with a line under them or not.
    Letters(&'static str, bool),
    /// Text in a frame.
    Framed(&'static str),
}

pub struct Button {
    pub command: u16,
    face: Face,
    pub name: &'static str,
    keys: &'static str,
    pub enabled: bool,
    pub active: bool,
    /// Whether a group starts with it that isn't the first of its row.
    pub starts: bool,
    /// The name of its group. Buttons without one have no box around them.
    group: &'static str,
    area: RECT,
}

impl Button {
    fn icon_colour(&self, dark: bool) -> Option<u32> {
        match self.face {
            Face::Icon(icon) | Face::Opens(icon) => icons::colour(icon, dark),
            _ => None,
        }
    }

    /// For a menu: the name, and the shortcut after a tab.
    pub fn label(&self) -> String {
        if self.keys.is_empty() { self.name.to_string() } else { format!("{}\t{}", self.name, self.keys) }
    }

    /// The name without the dots of those that ask for something.
    pub fn plain_name(&self) -> &'static str {
        self.name.trim_end_matches('…')
    }

    fn tip(&self) -> String {
        if self.command == cmd::REVERT {
            return "Revert to the text as it was when you opened the file".to_string();
        }
        if self.keys.is_empty() { self.name.to_string() } else { format!("{} ({})", self.name, self.keys) }
    }
}

fn button(command: u16, face: Face, name: &'static str, keys: &'static str, enabled: bool) -> Button {
    Button { command, face, name, keys, enabled, active: false, starts: false, group: "", area: RECT::default() }
}

/// A button that can be hidden.
pub struct Choice {
    pub command: u16,
    pub icon: &'static str,
    pub name: &'static str,
    /// The name of its group.
    pub group: &'static str,
}

impl Choice {
    /// Menus can't be hidden.
    fn of(button: Button) -> Option<Choice> {
        let icon = match button.face {
            Face::Icon(icon) | Face::Opens(icon) => icon,
            Face::List(_) => icons::HEADING,
            _ => return None,
        };
        Some(Choice { command: button.command, icon, name: button.plain_name(), group: button.group })
    }
}

type Group = (&'static str, Vec<Button>);

/// The buttons of some groups in a row, without the hidden ones.
fn join(hidden: Hidden, groups: Vec<Group>) -> Vec<Button> {
    let mut all = Vec::new();
    for (name, buttons) in groups {
        let start = all.len();
        let buttons = buttons.into_iter().filter(|button| !hidden.has(button.command));
        all.extend(buttons.map(|button| Button { group: name, ..button }));
        if start > 0 && start < all.len() {
            all[start].starts = true;
        }
    }
    all
}

fn menus() -> Group {
    let menu = |command, text, name, keys| button(command, Face::Text(text), name, keys, true);
    let menus = vec![
        menu(cmd::FILE_MENU, "File", "File menu", "Alt+F"),
        menu(cmd::EDIT_MENU, "Edit", "Edit menu", "Alt+E"),
        menu(cmd::VIEW_MENU, "View", "View menu", "Alt+V"),
        menu(cmd::APPEARANCE_MENU, "Appearance", "Appearance menu", "Alt+A"),
        menu(cmd::HELP_MENU, "Help", "Help menu", "Alt+H"),
    ];
    ("", menus)
}

/// The left side of the first row. In a narrow window, the clipboard is what goes behind the button for more first.
fn window_buttons(state: &State, is_narrow: bool) -> Vec<Group> {
    use Face::*;
    let clipboard = ("Clipboard", vec![
        button(cmd::CUT, Icon(icons::CUT), "Cut", "Ctrl+X", state.typing),
        button(cmd::COPY, Icon(icons::COPY), "Copy", "Ctrl+C", true),
        button(cmd::PASTE, Icon(icons::PASTE), "Paste", "Ctrl+V", state.typing),
    ]);
    let mut groups = vec![
        menus(),
        ("File", vec![
            button(cmd::NEW, Icon(icons::NEW), "New", "Ctrl+N", true),
            button(cmd::OPEN, Icon(icons::OPEN), "Open…", "Ctrl+O", true),
            button(cmd::SAVE, Icon(icons::SAVE), "Save", "Ctrl+S", true),
        ]),
        ("History", vec![
            button(cmd::UNDO, Icon(icons::UNDO), "Undo", "Ctrl+Z", state.undo),
            button(cmd::REDO, Icon(icons::REDO), "Redo", "Ctrl+Y", state.redo),
            button(cmd::REVERT, Icon(icons::REVERT), "Revert", "", state.undo),
        ]),
        ("Search", vec![
            Button {
                active: state.find == Shown::Find,
                ..button(cmd::FIND, Icon(icons::FIND), "Find…", "Ctrl+F", true)
            },
            Button {
                active: state.find == Shown::Replace,
                ..button(cmd::REPLACE, Icon(icons::REPLACE), "Replace…", "Ctrl+H", true)
            },
            Button {
                active: state.searches,
                // The guide has neither.
                enabled: state.explorer.is_some(),
                ..button(cmd::SEARCH_FILES, Icon(icons::SEARCH_FILES), "Find in files…", "Ctrl+Shift+F", true)
            },
        ]),
    ];
    let place = if is_narrow { groups.len() } else { groups.len() - 1 };
    groups.insert(place, clipboard);
    groups
}

/// The right side of the first row.
fn right_buttons(state: &State) -> Vec<Button> {
    let view = |command, icon, name, keys, view| Button {
        active: state.view == view,
        ..button(command, Face::Icon(icon), name, keys, true)
    };
    let mut groups = Vec::new();
    if state.kind == Kind::Markdown {
        groups.push(("View", vec![
            view(cmd::VIEW_EDITOR, icons::EDITOR, "Editor only", "Ctrl+Shift+1", View::Editor),
            view(cmd::VIEW_SPLIT, icons::SPLIT, "Editor and preview", "Ctrl+Shift+2", View::Split),
            view(cmd::VIEW_PREVIEW, icons::PREVIEW, "Preview only", "Ctrl+Shift+3", View::Preview),
        ]));
    }
    let files = Button {
        active: state.explorer == Some(true),
        ..button(cmd::EXPLORER, Face::Icon(icons::EXPLORER), "Explorer", "Ctrl+Shift+B", state.explorer.is_some())
    };
    let on_top = Button {
        active: state.on_top,
        ..button(cmd::ON_TOP, Face::Icon(icons::PIN), "Always on top", "", true)
    };
    groups.push(("Tools", vec![files, on_top]));
    join(state.hidden, groups)
}

/// The second row, which is as high for every kind of document, so that what is below it stays in its place. Only if
/// all buttons of a kind are hidden, it has none.
fn second_row(state: &State) -> Vec<Button> {
    match state.kind {
        _ if !state.second => Vec::new(),
        Kind::Markdown => text_buttons(state),
        Kind::Plain => plain_buttons(state),
        Kind::Code(language) => code_buttons(state, language),
    }
}

fn go_to_group(state: &State) -> Group {
    let name = if state.kind == Kind::Plain { "Go to line…" } else { "Go to…" };
    let button = button(cmd::GO_TO, Face::Icon(icons::GO_TO), name, "Ctrl+G", true);
    ("Go to", vec![Button { active: state.asks_line, ..button }])
}

/// What code and plain text have at the end of the row.
fn editor_groups(state: &State) -> [Group; 2] {
    let switch = |command, icon, name, keys, active| Button {
        active,
        ..button(command, Face::Icon(icon), name, keys, true)
    };
    [
        go_to_group(state),
        ("Show", vec![
            switch(cmd::WRAP, icons::WRAP, "Wrap long lines", "Alt+Z", state.wrap),
            switch(cmd::LINE_NUMBERS, icons::LINE_NUMBERS, "Line numbers", "", state.numbers),
            switch(cmd::SPACES, icons::SPACES, "Spaces and line ends", "", state.spaces),
            switch(cmd::MINIMAP, icons::MINIMAP, "Minimap", "", state.map),
        ]),
    ]
}

fn move_buttons(state: &State) -> [Button; 2] {
    [
        button(cmd::MOVE_UP, Face::Icon(icons::ARROW_UP), "Move line up", "Alt+Up", state.typing),
        button(cmd::MOVE_DOWN, Face::Icon(icons::ARROW_DOWN), "Move line down", "Alt+Down", state.typing),
    ]
}

fn code_buttons(state: &State, language: &'static Language) -> Vec<Button> {
    use Face::*;
    let (typing, folds) = (state.typing, language.folds());
    let mut lines = vec![
        button(cmd::COMMENT, Icon(icons::COMMENT), "Comment lines", "Ctrl+/", typing && state.comments),
        button(cmd::DUPLICATE, Icon(icons::DUPLICATE), "Duplicate", "Ctrl+D", typing),
    ];
    lines.extend(move_buttons(state));
    let mut groups = vec![
        ("Lines", lines),
        ("Blocks", vec![
            button(cmd::FOLD, Icon(icons::FOLD), "Collapse block", "Ctrl+Shift+[", folds),
            button(cmd::UNFOLD, Icon(icons::UNFOLD), "Expand block", "Ctrl+Shift+]", folds),
            button(cmd::FOLD_ALL, Icon(icons::FOLD_ALL), "Collapse all blocks", "", folds),
            button(cmd::UNFOLD_ALL, Icon(icons::UNFOLD_ALL), "Expand all blocks", "", folds),
            button(cmd::PARTNER, Icon(icons::PARTNER), "Go to matching bracket", "Ctrl+M", true),
        ]),
    ];
    groups.extend(editor_groups(state));
    join(state.hidden, groups)
}

fn plain_buttons(state: &State) -> Vec<Button> {
    let tool = |command, icon, name, keys| button(command, Face::Icon(icon), name, keys, state.typing);
    let mut lines = vec![
        tool(cmd::SORT, icons::SORT, "Sort lines, A to Z", ""),
        tool(cmd::UNIQUE, icons::UNIQUE, "Remove duplicate lines", ""),
        tool(cmd::NO_EMPTY, icons::NO_EMPTY, "Remove empty lines", ""),
        tool(cmd::TRIM, icons::TRIM, "Remove spaces at the ends of lines", ""),
    ];
    lines.extend(move_buttons(state));
    let mut groups = vec![
        ("Lines", lines),
        ("Text", vec![
            tool(cmd::UPPER, icons::UPPER, "UPPER CASE", "Ctrl+Shift+U"),
            tool(cmd::LOWER, icons::LOWER, "lower case", "Ctrl+U"),
            tool(cmd::DATE, icons::DATE, "Date and time", "F5"),
        ]),
    ];
    groups.extend(editor_groups(state));
    join(state.hidden, groups)
}

/// The second row of markdown.
fn text_buttons(state: &State) -> Vec<Button> {
    use Face::*;
    // Nothing is text in code, and a cell can't have whole paragraphs.
    let any = state.typing;
    let text = any && !state.in_code;
    let paragraphs = text && !state.in_table;
    join(state.hidden, vec![
        ("Style", vec![
            button(cmd::HEADING_MENU, List(HEADINGS[state.heading.min(6)]), "Heading", "Ctrl+1 to Ctrl+6", paragraphs),
        ]),
        ("Text", vec![
            button(cmd::BOLD, Icon(icons::BOLD), "Bold", "Ctrl+B", text),
            button(cmd::ITALIC, Icon(icons::ITALIC), "Italic", "Ctrl+I", text),
            button(cmd::STRIKE, Icon(icons::STRIKE), "Strikethrough", "Ctrl+Shift+X", text),
            button(cmd::CODE, Icon(icons::CODE), "Inline code", "Ctrl+E", text),
        ]),
        ("Lists", vec![
            button(cmd::BULLETS, Icon(icons::BULLETS), "Bulleted list", "Ctrl+Shift+8", paragraphs),
            button(cmd::NUMBERS, Icon(icons::NUMBERS), "Numbered list", "Ctrl+Shift+7", paragraphs),
            button(cmd::TASKS, Icon(icons::TASKS), "Task list", "Ctrl+Shift+T", paragraphs),
        ]),
        ("Blocks", vec![
            button(cmd::QUOTE, Icon(icons::QUOTE), "Quote", "Ctrl+Shift+9", paragraphs),
            button(cmd::ALERT_MENU, Opens(icons::ALERT), "Alert", "", paragraphs),
            button(cmd::CODE_BLOCK, Icon(icons::CODE_BLOCK), "Code block", "Ctrl+Shift+E", any && !state.in_table),
        ]),
        ("Insert", vec![
            button(cmd::LINK, Icon(icons::LINK), "Link…", "Ctrl+K", text),
            button(cmd::IMAGE, Icon(icons::PICTURE), "Picture…", "Ctrl+Shift+I", text),
            button(cmd::TABLE_SIZE, Opens(icons::TABLE), "Table…", "", any),
            button(cmd::FOOTNOTE, Icon(icons::FOOTNOTE), "Footnote", "", paragraphs),
            button(cmd::RULE, Icon(icons::RULE), "Horizontal line", "", any && !state.in_table),
        ]),
        go_to_group(state),
    ])
}

/// The bar for Find and Replace, in the order of `Places::buttons`.
fn find_buttons(state: &State) -> Vec<Button> {
    use Face::*;
    let option = |active, button| Button { active, ..button };
    let mut buttons = vec![
        button(cmd::FIND_PREVIOUS, Icon(icons::UP), "Previous match", "Shift+F3", state.found),
        button(cmd::FIND_NEXT, Icon(icons::DOWN), "Next match", "F3", state.found),
        option(state.case, button(cmd::FIND_CASE, Letters("Aa", false), "Match case", "Alt+C", true)),
        option(state.word, button(cmd::FIND_WORD, Letters("ab", true), "Whole word", "Alt+W", true)),
        button(cmd::FIND_CLOSE, Icon(icons::CLOSE), "Close", "Esc", true),
        button(cmd::REPLACE_ONE, Framed("Replace"), "Replace this match", "Enter", state.found),
        button(cmd::REPLACE_ALL, Framed("Replace all"), "Replace all matches", "Ctrl+Alt+Enter", state.found),
    ];
    match state.find {
        Shown::Closed => buttons.clear(),
        Shown::Find => buttons.truncate(5),
        Shown::Replace => {}
    }
    buttons
}

/// Where buttons go in a row.
#[derive(Debug, Default, PartialEq)]
struct Fit {
    /// The left edge of each button that fits.
    places: Vec<i32>,
    /// The left edge of the button for the others, if there are any. It is a group of its own.
    more: Option<i32>,
}

/// Places buttons, given as their widths and whether they start a group, from `left` to `right`.
fn fit(buttons: &[(i32, bool)], left: i32, right: i32, gap: i32, between: i32, more: i32) -> Fit {
    let place = |right: i32| {
        let mut places = Vec::new();
        let mut end = left;
        for (index, (width, starts)) in buttons.iter().enumerate() {
            let between = if *starts { between } else { 0 };
            let at = if index == 0 { left } else { end + gap + between };
            if at + width > right {
                break;
            }
            places.push(at);
            end = at + width;
        }
        (places, end)
    };
    let (places, _) = place(right);
    if places.len() == buttons.len() {
        return Fit { places, more: None };
    }
    let (places, end) = place(right - gap - between - more);
    let more = if places.is_empty() { left } else { end + gap + between };
    Fit { places, more: Some(more) }
}

/// The name and the area of each group: that of its buttons together.
fn groups(buttons: &[Button]) -> Vec<(&'static str, RECT)> {
    let mut groups: Vec<(&str, RECT)> = Vec::new();
    for Button { group, area, .. } in buttons.iter().filter(|button| !button.group.is_empty()) {
        match groups.last_mut() {
            Some((name, all)) if name == group && all.top == area.top => all.right = area.right,
            _ => groups.push((group, *area)),
        }
    }
    groups
}

pub struct Toolbar {
    tip: Tip,
    state: Cell<State>,
    hot: Cell<Option<u16>>,
    /// The buttons in view.
    shown: RefCell<Vec<Button>>,
    /// Those that didn't fit, for each row.
    hidden: RefCell<[Vec<Button>; 2]>,
    /// Whether the second row is shown and has buttons.
    has_second: Cell<bool>,
}

impl Toolbar {
    pub fn new(owner: HWND, state: State) -> Toolbar {
        Toolbar {
            tip: Tip::new(owner),
            state: Cell::new(state),
            hot: Cell::new(None),
            shown: RefCell::default(),
            hidden: RefCell::default(),
            has_second: Cell::new(!second_row(&state).is_empty()),
        }
    }

    /// Returns true if the toolbar has to be drawn again.
    pub fn set_state(&self, state: State) -> bool {
        let is_new = self.state.replace(state) != state;
        if is_new {
            self.has_second.set(!second_row(&state).is_empty());
        }
        is_new
    }

    pub fn has_second(&self) -> bool {
        self.has_second.get()
    }

    /// Whether the second row has buttons for this kind of file, if it is shown.
    pub fn has_tools(&self) -> bool {
        !second_row(&State { second: true, ..self.state.get() }).is_empty()
    }

    /// All buttons that can be hidden: those for every file, and what markdown, code and plain text have besides.
    pub fn choices(&self) -> [Vec<Choice>; 4] {
        let state = State { second: true, hidden: Hidden::default(), ..self.state.get() };
        let choices = |buttons: Vec<Button>| buttons.into_iter().filter_map(Choice::of).collect();
        let plain = State { kind: Kind::Plain, ..state };
        let first = [join(state.hidden, window_buttons(&plain, false)), right_buttons(&plain)];
        let others = [Kind::Markdown, Kind::Code(&LANGUAGES[0]), Kind::Plain].map(|kind| {
            let state = State { kind, ..state };
            // Markdown has some in the first row too.
            let all = right_buttons(&state).into_iter().filter(|button| button.group == "View");
            choices(all.chain(second_row(&state)).collect())
        });
        let [markdown, code, plain] = others;
        [choices(first.into_iter().flatten().collect()), markdown, code, plain]
    }

    /// Whether the second row is at this height.
    pub fn is_second(&self, y: i32, look: &Look) -> bool {
        self.has_second() && y >= look.scale(self.sizes().rows[0])
    }

    /// The name of a button in view that can be hidden.
    pub fn name_of(&self, command: u16) -> Option<&'static str> {
        let shown = self.shown.borrow();
        let button = shown.iter().find(|button| button.command == command && toolbar_buttons::name(command).is_some())?;
        Some(button.plain_name())
    }

    /// The heading level that the toolbar shows.
    pub fn heading(&self) -> usize {
        self.state.get().heading
    }

    fn sizes(&self) -> &'static Sizes {
        match self.state.get().design {
            Design::Matte => &MATTE,
            Design::Glossy => &GLOSSY,
        }
    }

    fn skin(&self, theme: &Theme) -> &'static Skin {
        match (self.state.get().design, theme.dark) {
            (Design::Matte, true) => &MATTE_DARK,
            (Design::Matte, false) => &MATTE_LIGHT,
            (Design::Glossy, true) => &GLOSSY_DARK,
            (Design::Glossy, false) => &GLOSSY_LIGHT,
        }
    }

    fn has_names(&self, row: usize) -> bool {
        row == 1 && self.state.get().group_names
    }

    fn row_height(&self, row: usize, look: &Look) -> i32 {
        look.scale(self.sizes().rows[row]) + if self.has_names(row) { look.scale(NAME) } else { 0 }
    }

    /// The height of the rows with menus and buttons.
    pub fn rows_height(&self, look: &Look) -> i32 {
        (0..1 + self.has_second() as usize).map(|row| self.row_height(row, look)).sum()
    }

    /// The height of everything above the text in a window that is `width` wide, with the bar for Find
    /// and Replace.
    pub fn height(&self, width: i32, look: &Look) -> i32 {
        self.rows_height(look) + self.find_places(width, look).map_or(0, |places| places.height)
    }

    /// Where the parts of the bar for Find and Replace go, if it is open.
    pub fn find_places(&self, width: i32, look: &Look) -> Option<Places> {
        let shown = self.state.get().find;
        if shown == Shown::Closed {
            return None;
        }
        let words = ["Replace", "Replace all"].map(|text| look.text_width(text) + look.scale(22));
        Some(find_bar::places(width, self.rows_height(look), shown, words, |size| look.scale(size)))
    }

    /// The font and colours have changed.
    pub fn set_look(&self, look: &Look) {
        self.tip.set_look(look);
    }

    pub fn button_at(&self, x: i32, y: i32) -> Option<u16> {
        let inside = |area: &RECT| x >= area.left && x < area.right && y >= area.top && y < area.bottom;
        self.shown.borrow().iter().find(|button| inside(&button.area)).map(|button| button.command)
    }

    /// What a click there does.
    pub fn command_at(&self, x: i32, y: i32) -> Option<u16> {
        let command = self.button_at(x, y)?;
        self.shown.borrow().iter().any(|button| button.command == command && button.enabled).then_some(command)
    }

    /// Whether a button is lit.
    pub fn is_active(&self, command: u16) -> bool {
        self.shown.borrow().iter().any(|button| button.command == command && button.active)
    }

    /// Where to open what belongs to a button: at the button, or at the one for the rest of its row.
    pub fn place_of(&self, command: u16) -> Option<RECT> {
        let shown = self.shown.borrow();
        let find = |command| shown.iter().find(|button| button.command == command).map(|button| button.area);
        find(command).or_else(|| {
            let hidden = self.hidden.borrow();
            let row = hidden.iter().position(|row| row.iter().any(|button| button.command == command))?;
            find([cmd::MORE_MENU, cmd::MORE_INSERT_MENU][row])
        })
    }

    /// The buttons that are behind one of the two for more.
    pub fn hidden(&self, more: u16) -> Ref<'_, Vec<Button>> {
        Ref::map(self.hidden.borrow(), |rows| &rows[(more == cmd::MORE_INSERT_MENU) as usize])
    }

    /// Notes which button is under the mouse. Returns true if the toolbar has to be drawn again.
    pub fn set_hot(&self, command: Option<u16>) -> bool {
        let before = self.hot.replace(command);
        if before == command {
            return false;
        }
        let shown = self.shown.borrow();
        match shown.iter().find(|button| Some(button.command) == command) {
            Some(button) => self.tip.show(button.command as usize, button.area, &button.tip()),
            None => self.tip.hide(),
        }
        true
    }

    /// Puts the buttons in their places for a window of this width.
    fn arrange(&self, width: i32, look: &Look) {
        let state = self.state.get();
        let sizes = self.sizes();
        let (margin, gap, between) = (look.scale(sizes.margin), look.scale(sizes.gap), look.scale(sizes.between));
        let measure = |button: &Button| match button.face {
            Face::Text(text) => look.text_width(text) + look.scale(22),
            Face::List(_) => look.scale(LIST),
            Face::Opens(_) => look.scale(sizes.icon + ARROW),
            _ => look.scale(sizes.icon),
        };
        let area = |row: usize, left: i32, width: i32| {
            let top = if row == 0 { 0 } else { look.scale(sizes.rows[0]) } + look.scale(sizes.top);
            RECT { left, top, right: left + width, bottom: top + look.scale(sizes.button) }
        };
        let mut shown = Vec::new();
        let mut right = right_buttons(&state);
        let before = |button: &Button| gap + if button.starts { between } else { 0 };
        let mut start = width - margin + gap - right.iter().map(|button| before(button) + measure(button)).sum::<i32>();
        let ends = [start - gap - between, width - margin];
        // Where a button would touch the one before it.
        start -= gap;
        for button in &mut right {
            button.area = area(0, start + before(button), measure(button));
            start = button.area.right;
        }
        let place = |row: usize, buttons: &[Button]| {
            let widths: Vec<(i32, bool)> = buttons.iter().map(|button| (measure(button), button.starts)).collect();
            (fit(&widths, margin, ends[row], gap, between, look.scale(sizes.icon)), widths)
        };
        let mut first = join(state.hidden, window_buttons(&state, false));
        if place(0, &first).0.more.is_some() {
            first = join(state.hidden, window_buttons(&state, true));
        }
        let rows = [first, second_row(&state)];
        let hidden =
            [(0, cmd::MORE_MENU), (1, cmd::MORE_INSERT_MENU)].into_iter().zip(rows).map(|((row, more), mut all)| {
                let (mut fit, widths) = place(row, &all);
                // The clipboard goes there as a whole.
                let clipboard = all.iter().position(|button| button.group == "Clipboard");
                if let Some(start) = clipboard.filter(|_| fit.more.is_some())
                    && let Some(left) = fit.places.get(start).copied()
                {
                    fit.more = Some(left);
                    fit.places.truncate(start);
                }
                let rest = all.split_off(fit.places.len());
                for ((mut button, left), (width, _)) in all.into_iter().zip(fit.places).zip(widths) {
                    button.area = area(row, left, width);
                    shown.push(button);
                }
                if let Some(left) = fit.more {
                    let area = area(row, left, look.scale(sizes.icon));
                    let more = button(more, Face::Icon(icons::MORE), "More", "", true);
                    shown.push(Button { group: "More", area, ..more });
                }
                rest
            });
        let hidden: Vec<Vec<Button>> = hidden.collect();
        shown.extend(right);
        if let Some(places) = self.find_places(width, look) {
            let buttons = find_buttons(&state).into_iter().zip(places.buttons);
            shown.extend(buttons.map(|(button, area)| Button { area, ..button }));
        }
        let mut hidden = hidden;
        if !state.has_text {
            let all = shown.iter_mut().chain(hidden.iter_mut().flatten());
            for button in all.filter(|button| cmd::needs_text(button.command)) {
                (button.enabled, button.active) = (false, false);
            }
        }
        self.hidden.replace(hidden.try_into().unwrap_or_default());
        self.shown.replace(shown);
    }

    /// Everything but the text and icons. Also returns the names of groups, with the places for them.
    fn paint(&self, width: i32, look: &Look) -> (Canvas, Vec<(&'static str, RECT)>) {
        let (theme, state) = (look.theme(), self.state.get());
        let (sizes, skin) = (self.sizes(), self.skin(theme));
        let pixel = look.scale(1).max(1);
        let rows_bottom = self.rows_height(look);
        let bottom = self.height(width, look);
        let mut canvas = Canvas::new(width, bottom);
        let across = |top, bottom| RECT { left: 0, top, right: width, bottom };

        let mut top = 0;
        for (row, shades) in skin.rows.iter().enumerate().take(1 + self.has_second() as usize) {
            let end = top + self.row_height(row, look);
            canvas.fill(across(top, end), shades);
            if top > 0 {
                canvas.fill(across(top, top + pixel), &skin.line[..1]);
                canvas.fill(across(top + pixel, top + 2 * pixel), &skin.line[1..]);
            }
            top = end;
        }
        canvas.fill(across(rows_bottom - pixel, rows_bottom), &skin.line[..1]);
        if let Some(places) = self.find_places(width, look) {
            canvas.fill(across(rows_bottom, bottom), &[theme.bar]);
            canvas.fill(across(bottom - pixel, bottom), &[theme.border]);
            for POINT { x, y } in places.lines {
                let half = look.scale(9);
                canvas.fill(RECT { left: x, top: y - half, right: x + pixel, bottom: y + half }, &[theme.border]);
            }
        }

        let shown = self.shown.borrow();
        let groups = groups(&shown);
        let round = look.scale(sizes.round);
        let mut names = Vec::new();
        for (name, area) in &groups {
            let has_name = self.has_names((area.top >= self.row_height(0, look)) as usize);
            let mut area = inside(*area, -look.scale(sizes.around).max(1));
            if has_name {
                area.bottom += look.scale(NAME);
            }
            match state.design {
                Design::Matte => {
                    canvas.framed(area, Round::all(round), pixel, skin.border, &[skin.shine]);
                    // The name is on a strip along the bottom.
                    let area = inside(area, 2 * pixel);
                    let round = Round::all(round - 2 * pixel);
                    if !has_name {
                        canvas.shape(area, round, skin.group, 256);
                        continue;
                    }
                    let name_top = area.bottom - look.scale(NAME);
                    canvas.shape(area, round, &skin.name[..1], 256);
                    canvas.shape(RECT { bottom: name_top, ..area }, round, skin.group, 256);
                    canvas.fill(RECT { top: (area.top + name_top) / 2, bottom: name_top, ..area }, skin.group);
                    names.push((*name, RECT { top: name_top, ..area }));
                }
                Design::Glossy => {
                    let below = RECT { top: area.top + pixel, bottom: area.bottom + pixel, ..area };
                    canvas.shape(below, Round::all(round), &[skin.shine], 256);
                    canvas.framed(area, Round::all(round), pixel, skin.border, skin.group);
                    if has_name {
                        // The buttons keep their shades, and the strip is the lower end of the box.
                        let area = inside(area, pixel);
                        let round = Round::all(round - pixel);
                        let name_top = area.bottom - look.scale(NAME);
                        let buttons = RECT { bottom: name_top, ..area };
                        canvas.shape(area, round, &skin.name[..1], 256);
                        canvas.shape(buttons, round, skin.group, 256);
                        // The buttons end in a straight line.
                        let middle = (area.top + name_top) / 2;
                        canvas.fill(RECT { top: middle, ..buttons }, &skin.group[skin.group.len() / 2..]);
                        canvas.fill(RECT { top: name_top, bottom: name_top + pixel, ..area }, &[skin.border]);
                        names.push((*name, RECT { top: name_top + pixel, ..area }));
                    }
                }
            }
        }

        for button in shown.iter() {
            let is_hot = self.hot.get() == Some(button.command) && button.enabled;
            let mut area = button.area;
            // Inside the box of a group, corners are less round, so that they run parallel to those of the box.
            let is_boxed = state.design == Design::Matte && !button.group.is_empty();
            let mut round = Round::all(look.scale(if is_boxed { 3 } else { 5 }));
            if let Face::Framed(_) = button.face {
                canvas.framed(area, round, pixel, skin.border, skin.group);
            }
            if state.design == Design::Glossy && !button.group.is_empty() {
                // It fills its part of the group, so only the ends of that are round.
                let is_in = |group: &&(&str, RECT)| group.0 == button.group && group.1.top == area.top;
                let all = groups.iter().find(is_in).map_or(area, |group| group.1);
                let (left, right) = (area.left == all.left, area.right == all.right);
                round = Round { radius: look.scale(sizes.round) - pixel, left, right };
                if !left {
                    canvas.fill(RECT { right: area.left + pixel, ..area }, &[skin.divider]);
                    area.left += pixel;
                }
            }
            if button.active {
                look.gloss().lay_glass(&mut canvas, area, round, false, false, look.dpi);
            } else if is_hot {
                match skin.hover {
                    Some((colour, amount)) => canvas.shape(area, round, &[colour], amount),
                    None => canvas.glass(area, round, pixel, &gloss::clear(theme, look.dpi)),
                }
            }
        }
        (canvas, names)
    }

    pub fn draw(&self, dc: HDC, width: i32, look: &Look) {
        self.arrange(width, look);
        let (canvas, names) = self.paint(width, look);
        let lit = look.gloss().on_glass;
        canvas.show(dc);
        let (theme, skin) = (look.theme(), self.skin(look.theme()));
        for (name, area) in names {
            if look.text_width(name) <= area.right - area.left {
                write(dc, name, area, skin.name[1], look.font(), DT_CENTER);
            }
        }
        for button in self.shown.borrow().iter() {
            let colour = if !button.enabled {
                skin.disabled
            } else if button.active {
                lit
            } else {
                button.icon_colour(theme.dark).filter(|_| self.state.get().coloured).unwrap_or(theme.text)
            };
            draw_face(dc, button, colour, look);
        }
    }
}

fn write(dc: HDC, text: &str, mut area: RECT, colour: u32, font: HFONT, align: DRAW_TEXT_FORMAT) {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        SelectObject(dc, font.into());
        SetTextColor(dc, COLORREF(bgr(colour) as u32));
        DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
    }
}

fn draw_face(dc: HDC, button: &Button, colour: u32, look: &Look) {
    let write = |text: &str, area, colour, font, align| write(dc, text, area, colour, font, align);
    let area = button.area;
    let arrow = if button.enabled { look.theme().muted } else { colour };
    match button.face {
        Face::Text(text) | Face::Framed(text) => write(text, area, colour, look.font(), DT_CENTER),
        Face::Letters(text, line) => {
            write(text, area, colour, look.font(), DT_CENTER);
            if line {
                let (middle, half) = ((area.left + area.right) / 2, look.text_width(text) / 2 + look.scale(1));
                let top = (area.top + area.bottom + look.text_height()) / 2 - look.scale(1);
                let line = RECT { left: middle - half, top, right: middle + half, bottom: top + look.scale(1).max(1) };
                unsafe {
                    let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                    FillRect(dc, &line, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
        }
        Face::Icon(icon) => write(icon, area, colour, look.icons, DT_CENTER),
        Face::Opens(icon) => {
            let middle = area.right - look.scale(ARROW);
            write(icon, RECT { right: middle, ..area }, colour, look.icons, DT_CENTER);
            write(icons::DOWN, RECT { right: area.right - look.scale(6), ..area }, arrow, look.small_icons, DT_RIGHT);
        }
        Face::List(text) => {
            let inside = RECT { left: area.left + look.scale(10), right: area.right - look.scale(8), ..area };
            write(text, inside, colour, look.font(), DT_LEFT);
            write(icons::DOWN, inside, arrow, look.small_icons, DT_RIGHT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const THREE: [(i32, bool); 3] = [(30, false), (30, false), (40, true)];

    #[test]
    fn buttons_that_fit_get_a_place() {
        let all = Fit { places: vec![5, 37, 78], more: None };
        assert_eq!(fit(&THREE, 5, 118, 2, 9, 30), all);
        assert_eq!(fit(&THREE, 5, 900, 2, 9, 30), all);
        assert_eq!(fit(&[], 5, 900, 2, 9, 30), Fit::default());
    }

    #[test]
    fn the_others_go_behind_a_button_that_fits_too() {
        assert_eq!(fit(&THREE, 5, 117, 2, 9, 30), Fit { places: vec![5, 37], more: Some(78) });
        assert_eq!(fit(&THREE, 5, 107, 2, 9, 30), Fit { places: vec![5], more: Some(46) });
        assert_eq!(fit(&THREE, 5, 20, 2, 9, 30), Fit { places: vec![], more: Some(5) });
    }

    #[test]
    fn a_group_is_as_wide_as_its_buttons_in_one_row() {
        let at = |group, left, top| Button {
            group,
            area: RECT { left, top, right: left + 10, bottom: top + 10 },
            ..button(1, Face::Text(""), "", "", true)
        };
        let buttons = [at("", 0, 0), at("File", 10, 0), at("File", 20, 0), at("More", 40, 0), at("More", 0, 30)];
        let found: Vec<_> = groups(&buttons).into_iter().map(|(name, area)| (name, area.left, area.right)).collect();
        assert_eq!(found, [("File", 10, 30), ("More", 40, 50), ("More", 0, 10)]);
    }

    fn state() -> State {
        State {
            view: View::Split,
            heading: 0,
            has_text: true, typing: true,
            in_table: false,
            in_code: false,
            undo: false,
            redo: false,
            second: true,
            kind: Kind::Markdown,
            comments: false,
            wrap: false,
            numbers: false,
            spaces: false,
            map: false,
            explorer: Some(false),
            design: Design::Glossy,
            group_names: false,
            coloured: true,
            hidden: Hidden::default(),
            on_top: false,
            asks_line: false,
            searches: false,
            find: Shown::Replace,
            case: false,
            word: false,
            found: true,
        }
    }

    #[test]
    fn a_button_under_the_mouse_stands_out_and_nothing_else_changes() {
        for (_, design) in Design::ALL {
            for theme in [&crate::theme::DARK, &crate::theme::LIGHT] {
                let toolbar = Toolbar::new(HWND::default(), State { design, ..state() });
                let look = look(theme);
                toolbar.arrange(1200, &look);
                let (before, _) = toolbar.paint(1200, &look);
                assert!(toolbar.set_hot(Some(cmd::BOLD)));
                let (after, _) = toolbar.paint(1200, &look);
                let area = toolbar.place_of(cmd::BOLD).unwrap();
                for y in 0..toolbar.height(1200, &look) {
                    for x in 0..1200 {
                        let is_in = (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
                        assert!(is_in || before.at(x, y) == after.at(x, y), "{x}, {y}");
                    }
                }
                let (x, y) = ((area.left + area.right) / 2, (area.top + area.bottom) / 2);
                let part = |canvas: &Canvas, shift: u32| canvas.at(x, y) >> shift & 0xFF;
                let differences = [16, 8, 0].map(|shift| part(&before, shift).abs_diff(part(&after, shift)));
                let difference = differences.into_iter().max().unwrap();
                assert!(difference >= 15, "{difference}");
            }
        }
    }

    fn enabled(state: State) -> Vec<u16> {
        text_buttons(&state).iter().filter(|button| button.enabled).map(|button| button.command).collect()
    }

    #[test]
    fn what_does_nothing_is_grey() {
        assert_eq!(enabled(state()).len(), 17);
        assert_eq!(enabled(State { typing: false, ..state() }), [cmd::GO_TO]);
        assert_eq!(
            enabled(State { in_code: true, ..state() }),
            [cmd::CODE_BLOCK, cmd::TABLE_SIZE, cmd::RULE, cmd::GO_TO],
        );
        assert_eq!(
            enabled(State { in_table: true, ..state() }),
            [cmd::BOLD, cmd::ITALIC, cmd::STRIKE, cmd::CODE, cmd::LINK, cmd::IMAGE, cmd::TABLE_SIZE, cmd::GO_TO],
        );
    }

    fn code(name: &str) -> State {
        State { kind: Kind::Code(mdcore::languages::named(name).unwrap()), comments: true, ..state() }
    }

    fn plain() -> State {
        State { kind: Kind::Plain, ..state() }
    }

    fn look(theme: &'static Theme) -> Look {
        let none = HFONT::default();
        let (design, coloured) = (Cell::new(Design::Matte), Cell::new(true));
        let (shown, colour) = (Cell::new(theme), Cell::new(mdcore::settings::Accent::Blue));
        Look { shown, text: Cell::new(none), icons: none, small_icons: none, dpi: 96, design, colour, coloured }
    }

    #[test]
    fn the_rows_are_as_high_for_every_kind_of_file() {
        let look = look(&crate::theme::DARK);
        for (_, design) in Design::ALL {
            for (second, group_names) in [(true, true), (true, false), (false, true)] {
                let all = |state| State { design, group_names, second, ..state };
                let height = |state| Toolbar::new(HWND::default(), all(state)).height(900, &look);
                assert_eq!(height(plain()), height(state()));
                assert_eq!(height(code("Rust")), height(state()));
            }
        }
    }

    #[test]
    fn every_design_can_show_the_names_of_groups() {
        for theme in [&crate::theme::DARK, &crate::theme::LIGHT] {
            let look = look(theme);
            for (_, design) in Design::ALL {
                let toolbar = |group_names, second| {
                    let toolbar = Toolbar::new(HWND::default(), State { design, group_names, second, ..state() });
                    toolbar.arrange(1200, &look);
                    toolbar
                };
                let (with, without) = (toolbar(true, true), toolbar(false, true));
                assert_eq!(with.rows_height(&look), without.rows_height(&look) + NAME);
                // Without the second row, nothing has a name.
                assert_eq!(toolbar(true, false).rows_height(&look), toolbar(false, false).rows_height(&look));
                assert!(toolbar(true, false).paint(1200, &look).1.is_empty());
                assert!(without.paint(1200, &look).1.is_empty());
                let (canvas, names) = with.paint(1200, &look);
                let found: Vec<_> = names.iter().map(|(name, _)| *name).collect();
                assert_eq!(found, ["Style", "Text", "Lists", "Blocks", "Insert", "Go to"]);
                // The buttons stay where they are, and the names are below them and can be read.
                let place = |toolbar: &Toolbar| toolbar.place_of(cmd::BOLD).unwrap();
                let (bold, text) = (place(&with), names[1].1);
                assert_eq!((bold.left, bold.top, bold.bottom), {
                    let other = place(&without);
                    (other.left, other.top, other.bottom)
                });
                assert!(text.top >= bold.bottom && text.bottom < with.rows_height(&look), "{bold:?} {text:?}");
                let behind = canvas.at((text.left + text.right) / 2, (text.top + text.bottom) / 2);
                assert!(crate::canvas::contrast(behind, with.skin(theme).name[1]) >= 4.5);
            }
        }
    }

    #[test]
    fn code_and_plain_text_have_their_own_tools() {
        let groups = |state: State| {
            let mut names: Vec<_> = second_row(&state).iter().map(|button| button.group).collect();
            names.dedup();
            names
        };
        assert_eq!(groups(state()), ["Style", "Text", "Lists", "Blocks", "Insert", "Go to"]);
        assert_eq!(groups(code("Rust")), ["Lines", "Blocks", "Go to", "Show"]);
        assert_eq!(groups(plain()), ["Lines", "Text", "Go to", "Show"]);
        assert!(second_row(&State { second: false, ..plain() }).is_empty());
    }

    #[test]
    fn what_code_does_not_have_is_grey() {
        let grey = |state: State| -> Vec<u16> {
            second_row(&state).iter().filter(|button| !button.enabled).map(|button| button.command).collect()
        };
        assert_eq!(grey(code("Rust")), []);
        assert_eq!(grey(State { comments: false, ..code("Rust") }), [cmd::COMMENT]);
        let flat = mdcore::languages::LANGUAGES.iter().find(|language| !language.folds()).unwrap();
        assert_eq!(grey(code(flat.name)), [cmd::FOLD, cmd::UNFOLD, cmd::FOLD_ALL, cmd::UNFOLD_ALL]);
        assert_eq!(grey(plain()), []);
    }

    #[test]
    fn blocks_of_code_collapse_alone_or_all_together() {
        let mut row = second_row(&code("Rust"));
        row.retain(|button| button.group == "Blocks");
        let blocks: Vec<u16> = row.iter().map(|button| button.command).collect();
        assert_eq!(blocks, [cmd::FOLD, cmd::UNFOLD, cmd::FOLD_ALL, cmd::UNFOLD_ALL, cmd::PARTNER]);
    }

    #[test]
    fn switches_that_are_on_are_lit() {
        let lit = |state: State| -> Vec<u16> {
            second_row(&state).iter().filter(|button| button.active).map(|button| button.command).collect()
        };
        for state in [code("Rust"), plain()] {
            assert_eq!(lit(state), []);
            assert_eq!(lit(State { wrap: true, spaces: true, ..state }), [cmd::WRAP, cmd::SPACES]);
            assert_eq!(lit(State { numbers: true, map: true, ..state }), [cmd::LINE_NUMBERS, cmd::MINIMAP]);
        }
    }

    #[test]
    fn the_clipboard_is_behind_undo_and_leaves_first() {
        let commands = |state: State, is_narrow| -> Vec<u16> {
            let row = join(state.hidden, window_buttons(&state, is_narrow));
            row.iter().skip(8).filter(|button| button.enabled).map(|button| button.command).collect()
        };
        let state = State { undo: true, redo: true, ..state() };
        let undo = [cmd::UNDO, cmd::REDO, cmd::REVERT];
        let search = [cmd::FIND, cmd::REPLACE, cmd::SEARCH_FILES];
        let clipboard = [cmd::CUT, cmd::COPY, cmd::PASTE];
        assert_eq!(commands(state, false), [&undo[..], &clipboard, &search].concat());
        assert_eq!(commands(state, true), [&undo[..], &search, &clipboard].concat());
        // What can only be read can be copied.
        assert_eq!(commands(State { typing: false, ..state }, false), [&undo[..], &[cmd::COPY], &search].concat());

        let look = look(&crate::theme::DARK);
        let toolbar = Toolbar::new(HWND::default(), state);
        let shown = |width| {
            toolbar.arrange(width, &look);
            let shown: Vec<u16> = toolbar.shown.borrow().iter().map(|button| button.command).collect();
            // All of the clipboard or nothing.
            assert_eq!(shown.contains(&cmd::CUT), shown.contains(&cmd::PASTE));
            [cmd::PASTE, cmd::REPLACE].map(|command| shown.contains(&command))
        };
        let widths = (400..1600).rev().step_by(10);
        let steps: Vec<[bool; 2]> = widths.map(shown).collect();
        assert_eq!((steps[0], steps[steps.len() - 1]), ([true; 2], [false; 2]));
        assert!(steps.contains(&[false, true]) && !steps.contains(&[true, false]));
    }

    #[test]
    fn go_to_is_lit_while_it_asks_where() {
        for asks_line in [false, true] {
            let toolbar = Toolbar::new(HWND::default(), State { kind: Kind::Plain, asks_line, ..state() });
            toolbar.arrange(1200, &look(&crate::theme::DARK));
            assert_eq!(toolbar.is_active(cmd::GO_TO), asks_line);
        }
    }

    #[test]
    fn the_pin_is_near_the_corner_and_lit_when_the_window_stays_on_top() {
        for state in [state(), code("Rust"), plain()] {
            for on_top in [false, true] {
                let row = right_buttons(&State { on_top, ..state });
                let last: Vec<u16> = row.iter().rev().take(2).map(|button| button.command).collect();
                assert_eq!(last, [cmd::ON_TOP, cmd::EXPLORER]);
                assert_eq!(row[row.len() - 1].active, on_top);
            }
        }
    }

    #[test]
    fn the_pin_stays_at_the_right_end() {
        let look = look(&crate::theme::DARK);
        let place = |state: State, width| {
            let toolbar = Toolbar::new(HWND::default(), state);
            toolbar.arrange(width, &look);
            toolbar.place_of(cmd::ON_TOP).unwrap()
        };
        for width in [1200, 500] {
            let area = place(state(), width);
            assert_eq!(area.right, width - GLOSSY.margin);
            assert_eq!(place(plain(), width), area);
            assert_eq!(place(State { second: false, ..code("Rust") }, width), area);
        }
        let toolbar = Toolbar::new(HWND::default(), state());
        toolbar.arrange(1200, &look);
        let (view, files) = (toolbar.place_of(cmd::VIEW_PREVIEW).unwrap(), toolbar.place_of(cmd::EXPLORER).unwrap());
        assert_eq!(files.left - view.right, GLOSSY.between + GLOSSY.gap);
        toolbar.set_state(plain());
        toolbar.arrange(1200, &look);
        assert!(toolbar.place_of(cmd::VIEW_PREVIEW).is_none());
    }

    fn without(state: State, commands: &[u16]) -> State {
        let names = commands.iter().map(|command| toolbar_buttons::name(*command).unwrap().to_string());
        State { hidden: Hidden::read(&names.collect::<Vec<_>>()), ..state }
    }

    fn arranged(state: State, width: i32) -> Toolbar {
        let toolbar = Toolbar::new(HWND::default(), state);
        toolbar.arrange(width, &look(&crate::theme::DARK));
        toolbar
    }

    #[test]
    fn hidden_buttons_and_empty_groups_take_no_room() {
        let all = arranged(state(), 1200);
        let place = |toolbar: &Toolbar, command| toolbar.place_of(command).map(|area| area.left);
        let some = arranged(without(state(), &[cmd::OPEN, cmd::BOLD]), 1200);
        assert_eq!((place(&some, cmd::OPEN), place(&some, cmd::BOLD)), (None, None));
        assert_eq!(place(&some, cmd::SAVE), place(&all, cmd::OPEN));
        assert_eq!(place(&some, cmd::ITALIC), place(&all, cmd::BOLD));
        let some = arranged(without(state(), &[cmd::NEW, cmd::OPEN, cmd::SAVE]), 1200);
        assert_eq!(place(&some, cmd::UNDO), place(&all, cmd::NEW));
        let shown = some.shown.borrow();
        assert!(groups(&shown).iter().all(|(name, _)| *name != "File"));
    }

    #[test]
    fn hidden_buttons_are_not_behind_the_one_for_more() {
        let behind = |toolbar: &Toolbar, command: u16| {
            [cmd::MORE_MENU, cmd::MORE_INSERT_MENU]
                .iter()
                .any(|more| toolbar.hidden(*more).iter().any(|button| button.command == command))
        };
        let all = arranged(state(), 560);
        assert!([cmd::CUT, cmd::COPY, cmd::RULE].iter().all(|command| behind(&all, *command)));
        let some = arranged(without(state(), &[cmd::CUT, cmd::RULE]), 560);
        assert_eq!([cmd::CUT, cmd::COPY, cmd::RULE].map(|command| behind(&some, command)), [false, true, false]);
        // What is left of the clipboard still goes there as a whole.
        let in_view = |toolbar: &Toolbar, command| toolbar.shown.borrow().iter().any(|shown| shown.command == command);
        let mut both = [false; 2];
        for width in 300..1000 {
            let some = arranged(without(state(), &[cmd::CUT]), width);
            let copy = in_view(&some, cmd::COPY);
            assert_eq!(copy, in_view(&some, cmd::PASTE), "{width}");
            both[copy as usize] = true;
        }
        assert_eq!(both, [true; 2]);
    }

    #[test]
    fn a_row_without_buttons_is_gone() {
        let look = look(&crate::theme::DARK);
        let row: Vec<u16> = second_row(&plain()).iter().map(|button| button.command).collect();
        let toolbar = arranged(without(plain(), &row), 1200);
        let one = Toolbar::new(HWND::default(), State { second: false, ..plain() });
        assert_eq!(toolbar.rows_height(&look), one.rows_height(&look));
        assert!(!toolbar.has_tools() && one.has_tools());
        // Markdown has others.
        toolbar.set_state(without(state(), &row));
        assert!(toolbar.has_tools() && toolbar.rows_height(&look) > one.rows_height(&look));
    }

    #[test]
    fn everything_but_the_menus_can_be_hidden() {
        for state in [state(), code("Rust"), plain()] {
            let names: Vec<String> = toolbar_buttons::all().map(String::from).collect();
            let toolbar = arranged(State { hidden: Hidden::read(&names), find: Shown::Closed, ..state }, 1200);
            let left: Vec<u16> = toolbar.shown.borrow().iter().map(|button| button.command).collect();
            assert_eq!(left, [cmd::FILE_MENU, cmd::EDIT_MENU, cmd::VIEW_MENU, cmd::APPEARANCE_MENU, cmd::HELP_MENU]);
        }
    }

    #[test]
    fn every_button_is_offered_once_for_its_kind_of_file() {
        for (state, index) in [(state(), 1), (code("Rust"), 2), (plain(), 3)] {
            let choices = Toolbar::new(HWND::default(), without(state, &[cmd::CUT])).choices();
            let commands = |of: &[Choice]| of.iter().map(|choice| choice.command).collect::<Vec<u16>>();
            let mut offered = [commands(&choices[0]), commands(&choices[index])].concat();
            let window = join(state.hidden, window_buttons(&state, false));
            let all = [window, right_buttons(&state), second_row(&state)];
            let mut all: Vec<u16> = all.iter().flatten().map(|button| button.command).collect();
            all.retain(|command| !(cmd::FILE_MENU..=cmd::VIEW_MENU).contains(command));
            all.retain(|command| ![cmd::HELP_MENU, cmd::APPEARANCE_MENU].contains(command));
            offered.sort_unstable();
            all.sort_unstable();
            assert_eq!(offered, all);
            assert!(choices.iter().flatten().all(|choice| !choice.icon.is_empty() && !choice.name.ends_with('…')));
            let mut groups: Vec<&str> = choices[index].iter().map(|choice| choice.group).collect();
            groups.dedup();
            let all: &[&str] = match index {
                1 => &["View", "Style", "Text", "Lists", "Blocks", "Insert", "Go to"],
                2 => &["Lines", "Blocks", "Go to", "Show"],
                _ => &["Lines", "Text", "Go to", "Show"],
            };
            assert_eq!(groups, all);
        }
    }

    #[test]
    fn every_command_has_one_button() {
        for state in [state(), code("Rust"), plain()] {
            let window = join(state.hidden, window_buttons(&state, false));
            let all = [window, right_buttons(&state), second_row(&state), find_buttons(&state)];
            let mut commands: Vec<u16> = all.iter().flatten().map(|button| button.command).collect();
            let count = commands.len();
            commands.sort_unstable();
            commands.dedup();
            assert_eq!(commands.len(), count);
        }
    }
}
