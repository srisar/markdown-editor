//! The toolbar: which buttons it has, where they go, drawing them, and the tip with a button's name.
use std::cell::{Cell, Ref, RefCell};

use mdcore::settings::View;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PWSTR, w};

use crate::commands as cmd;
use crate::find_bar::{self, Places, Shown};
use crate::icons;
use crate::menu::Look;
use crate::theme::bgr;

/// Sizes at 96 dots per inch: the height of each row, and what is around and between buttons.
const ROWS: [i32; 2] = [40, 38];
const MARGIN: i32 = 6;
const GAP: i32 = 2;
/// Room for the line between two groups.
const LINE: i32 = 9;
const ICON: i32 = 34;
const ARROW: i32 = 12;
const LIST: i32 = 112;

pub const HEADINGS: [&str; 7] =
    ["Normal text", "Heading 1", "Heading 2", "Heading 3", "Heading 4", "Heading 5", "Heading 6"];

/// What the buttons depend on.
#[derive(Clone, Copy, PartialEq)]
pub struct State {
    pub view: View,
    /// The heading level of the line with the caret, 0 for normal text.
    pub heading: usize,
    /// Whether text can be changed.
    pub typing: bool,
    /// Whether the caret is in a table or in code of the preview.
    pub in_table: bool,
    pub in_code: bool,
    pub undo: bool,
    pub redo: bool,
    /// Whether the second row is shown.
    pub second: bool,
    /// The bar for Find and Replace: its options, and whether anything was found.
    pub find: Shown,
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
    active: bool,
    /// Whether a line is before it.
    pub starts: bool,
    area: RECT,
}

impl Button {
    /// For a menu: the name, and the shortcut after a tab.
    pub fn label(&self) -> String {
        if self.keys.is_empty() { self.name.to_string() } else { format!("{}\t{}", self.name, self.keys) }
    }

    fn tip(&self) -> String {
        if self.keys.is_empty() { self.name.to_string() } else { format!("{} ({})", self.name, self.keys) }
    }
}

fn button(command: u16, face: Face, name: &'static str, keys: &'static str, enabled: bool) -> Button {
    Button { command, face, name, keys, enabled, active: false, starts: false, area: RECT::default() }
}

fn join(groups: Vec<Vec<Button>>) -> Vec<Button> {
    let mut all = Vec::new();
    for group in groups {
        let start = all.len();
        all.extend(group);
        if start > 0 && start < all.len() {
            all[start].starts = true;
        }
    }
    all
}

/// The left side of the first row.
fn window_buttons(state: &State) -> Vec<Button> {
    use Face::*;
    join(vec![
        vec![
            button(cmd::FILE_MENU, Text("File"), "File menu", "Alt+F", true),
            button(cmd::EDIT_MENU, Text("Edit"), "Edit menu", "Alt+E", true),
            button(cmd::VIEW_MENU, Text("View"), "View menu", "Alt+V", true),
        ],
        vec![
            button(cmd::NEW, Icon(icons::NEW), "New", "Ctrl+N", true),
            button(cmd::OPEN, Icon(icons::OPEN), "Open…", "Ctrl+O", true),
            button(cmd::SAVE, Icon(icons::SAVE), "Save", "Ctrl+S", true),
        ],
        vec![
            button(cmd::UNDO, Icon(icons::UNDO), "Undo", "Ctrl+Z", state.undo),
            button(cmd::REDO, Icon(icons::REDO), "Redo", "Ctrl+Y", state.redo),
        ],
        vec![
            Button {
                active: state.find == Shown::Find,
                ..button(cmd::FIND, Icon(icons::FIND), "Find…", "Ctrl+F", true)
            },
            Button {
                active: state.find == Shown::Replace,
                ..button(cmd::REPLACE, Icon(icons::REPLACE), "Replace…", "Ctrl+H", true)
            },
        ],
    ])
}

/// The right side of the first row.
fn view_buttons(state: &State) -> Vec<Button> {
    let view = |command, icon, name, keys, view| Button {
        active: state.view == view,
        ..button(command, Face::Icon(icon), name, keys, true)
    };
    vec![
        view(cmd::VIEW_EDITOR, icons::EDITOR, "Editor only", "Ctrl+Shift+1", View::Editor),
        view(cmd::VIEW_SPLIT, icons::SPLIT, "Editor and preview", "Ctrl+Shift+2", View::Split),
        view(cmd::VIEW_PREVIEW, icons::PREVIEW, "Preview only", "Ctrl+Shift+3", View::Preview),
    ]
}

/// The second row.
fn text_buttons(state: &State) -> Vec<Button> {
    use Face::*;
    // Nothing is text in code, and a cell can't have whole paragraphs.
    let any = state.typing;
    let text = any && !state.in_code;
    let paragraphs = text && !state.in_table;
    join(vec![
        vec![
            button(cmd::HEADING_MENU, List(HEADINGS[state.heading.min(6)]), "Heading", "Ctrl+1 to Ctrl+6", paragraphs),
            button(cmd::BOLD, Icon(icons::BOLD), "Bold", "Ctrl+B", text),
            button(cmd::ITALIC, Icon(icons::ITALIC), "Italic", "Ctrl+I", text),
            button(cmd::STRIKE, Icon(icons::STRIKE), "Strikethrough", "Ctrl+Shift+X", text),
            button(cmd::CODE, Icon(icons::CODE), "Inline code", "Ctrl+E", text),
        ],
        vec![
            button(cmd::BULLETS, Icon(icons::BULLETS), "Bulleted list", "Ctrl+Shift+8", paragraphs),
            button(cmd::NUMBERS, Icon(icons::NUMBERS), "Numbered list", "Ctrl+Shift+7", paragraphs),
            button(cmd::TASKS, Icon(icons::TASKS), "Task list", "Ctrl+Shift+T", paragraphs),
        ],
        vec![
            button(cmd::QUOTE, Icon(icons::QUOTE), "Quote", "Ctrl+Shift+9", paragraphs),
            button(cmd::ALERT_MENU, Opens(icons::ALERT), "Alert", "", paragraphs),
            button(cmd::CODE_BLOCK, Icon(icons::CODE_BLOCK), "Code block", "Ctrl+Shift+E", any && !state.in_table),
        ],
        vec![
            button(cmd::LINK, Icon(icons::LINK), "Link…", "Ctrl+K", text),
            button(cmd::IMAGE, Icon(icons::PICTURE), "Picture…", "Ctrl+Shift+I", text),
            button(cmd::TABLE_SIZE, Opens(icons::TABLE), "Table…", "", any),
            button(cmd::FOOTNOTE, Icon(icons::FOOTNOTE), "Footnote", "", paragraphs),
            button(cmd::RULE, Icon(icons::RULE), "Horizontal line", "", any && !state.in_table),
        ],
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
    /// The middle of the room between two groups.
    lines: Vec<i32>,
    /// The left edge of the button for the others, if there are any.
    more: Option<i32>,
}

/// Places buttons, given as their widths and whether a line is before them, from `left` to `right`.
fn fit(buttons: &[(i32, bool)], left: i32, right: i32, gap: i32, line: i32, more: i32) -> Fit {
    let place = |right: i32| {
        let mut fit = Fit::default();
        let mut end = left;
        for (index, (width, starts)) in buttons.iter().enumerate() {
            let line = if *starts { line } else { 0 };
            let at = if index == 0 { left } else { end + gap + line };
            if at + width > right {
                break;
            }
            if *starts {
                fit.lines.push((end + at) / 2);
            }
            fit.places.push(at);
            end = at + width;
        }
        (fit, end)
    };
    let (all, _) = place(right);
    if all.places.len() == buttons.len() {
        return all;
    }
    let (mut some, end) = place(right - gap - more);
    some.more = Some(if some.places.is_empty() { left } else { end + gap });
    some
}

pub struct Toolbar {
    owner: HWND,
    tip: HWND,
    state: Cell<State>,
    hot: Cell<Option<u16>>,
    /// The buttons in view.
    shown: RefCell<Vec<Button>>,
    /// Those that didn't fit, for each row.
    hidden: RefCell<[Vec<Button>; 2]>,
}

impl Toolbar {
    pub fn new(owner: HWND, state: State) -> Toolbar {
        let tip = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                None,
                WS_POPUP | WINDOW_STYLE(TTS_NOPREFIX | TTS_ALWAYSTIP),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                Some(owner),
                None,
                None,
                None,
            )
        };
        Toolbar {
            owner,
            // The buttons work without tips too.
            tip: tip.unwrap_or_default(),
            state: Cell::new(state),
            hot: Cell::new(None),
            shown: RefCell::default(),
            hidden: RefCell::default(),
        }
    }

    /// Returns true if the toolbar has to be drawn again.
    pub fn set_state(&self, state: State) -> bool {
        self.state.replace(state) != state
    }

    /// The heading level that the toolbar shows.
    pub fn heading(&self) -> usize {
        self.state.get().heading
    }

    /// The height of the rows with buttons.
    fn rows_height(&self, look: &Look) -> i32 {
        look.scale(ROWS[0]) + if self.state.get().second { look.scale(ROWS[1]) } else { 0 }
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
        unsafe {
            let name = if look.theme.dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
            let _ = SetWindowTheme(self.tip, name, None);
            SendMessageW(self.tip, WM_SETFONT, Some(WPARAM(look.text.0 as usize)), Some(LPARAM(0)));
            // Without a largest width, Windows leaves out the shortcut in some tips.
            SendMessageW(self.tip, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(look.scale(400) as isize)));
        }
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
        let mut info = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            ..Default::default()
        };
        let send = |message, info: &TTTOOLINFOW| unsafe {
            SendMessageW(self.tip, message, None, Some(LPARAM(std::ptr::from_ref(info) as isize)));
        };
        if let Some(before) = before {
            info.uId = before as usize;
            send(TTM_DELTOOLW, &info);
        }
        let shown = self.shown.borrow();
        if let Some(button) = shown.iter().find(|button| Some(button.command) == command) {
            let text = HSTRING::from(button.tip());
            info.uId = button.command as usize;
            info.rect = button.area;
            info.lpszText = PWSTR(text.as_ptr().cast_mut());
            send(TTM_ADDTOOLW, &info);
        }
        true
    }

    /// Puts the buttons in their places for a window of this width. Returns the middles of the lines between groups.
    fn arrange(&self, width: i32, look: &Look) -> Vec<POINT> {
        let state = self.state.get();
        let margin = look.scale(MARGIN);
        let measure = |button: &Button| match button.face {
            Face::Text(text) => look.text_width(text) + look.scale(22),
            Face::List(_) => look.scale(LIST),
            Face::Opens(_) => look.scale(ICON + ARROW),
            _ => look.scale(ICON),
        };
        let area = |row: usize, left: i32, width: i32| {
            let (top, pad) = if row == 0 { (0, margin) } else { (look.scale(ROWS[0]), margin - look.scale(1)) };
            RECT { left, top: top + pad, right: left + width, bottom: top + look.scale(ROWS[row]) - pad }
        };
        let (mut shown, mut lines) = (Vec::new(), Vec::new());
        let gap = look.scale(GAP);
        let mut right = view_buttons(&state);
        let mut start = width - margin + gap - right.iter().map(|button| measure(button) + gap).sum::<i32>();
        let ends = [start - look.scale(LINE), width - margin];
        for button in &mut right {
            button.area = area(0, start, measure(button));
            start = button.area.right + gap;
        }
        let rows = [window_buttons(&state), if state.second { text_buttons(&state) } else { Vec::new() }];
        let hidden =
            [(0, cmd::MORE_MENU), (1, cmd::MORE_INSERT_MENU)].into_iter().zip(rows).map(|((row, more), mut all)| {
                let sizes: Vec<(i32, bool)> = all.iter().map(|button| (measure(button), button.starts)).collect();
                let fit = fit(&sizes, margin, ends[row], gap, look.scale(LINE), look.scale(ICON));
                let middle = if row == 0 { 0 } else { look.scale(ROWS[0]) } + look.scale(ROWS[row]) / 2;
                lines.extend(fit.lines.iter().map(|x| POINT { x: *x, y: middle }));
                let rest = all.split_off(fit.places.len());
                for ((mut button, left), (width, _)) in all.into_iter().zip(fit.places).zip(sizes) {
                    button.area = area(row, left, width);
                    shown.push(button);
                }
                if let Some(left) = fit.more {
                    let mut button = button(more, Face::Icon(icons::MORE), "More", "", true);
                    button.area = area(row, left, look.scale(ICON));
                    shown.push(button);
                }
                rest
            });
        let hidden: Vec<Vec<Button>> = hidden.collect();
        shown.extend(right);
        if let Some(places) = self.find_places(width, look) {
            let buttons = find_buttons(&state).into_iter().zip(places.buttons);
            shown.extend(buttons.map(|(button, area)| Button { area, ..button }));
            lines.extend(places.lines);
        }
        self.hidden.replace(hidden.try_into().unwrap_or_default());
        self.shown.replace(shown);
        lines
    }

    pub fn draw(&self, dc: HDC, width: i32, look: &Look) {
        let theme = look.theme;
        let pixel = look.scale(1).max(1);
        let fill = |area: RECT, colour: u32| unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
        };
        let lines = self.arrange(width, look);
        let bottom = self.height(width, look);
        fill(RECT { left: 0, top: 0, right: width, bottom }, theme.bar);
        for bottom in [self.rows_height(look), bottom] {
            fill(RECT { left: 0, top: bottom - pixel, right: width, bottom }, theme.border);
        }
        for POINT { x, y } in lines {
            let half = look.scale(9);
            fill(RECT { left: x, top: y - half, right: x + pixel, bottom: y + half }, theme.border);
        }
        for button in self.shown.borrow().iter() {
            let is_hot = self.hot.get() == Some(button.command) && button.enabled;
            if let Face::Framed(_) = button.face {
                look.frame(dc, button.area, if is_hot { theme.hover } else { theme.bar }, theme.border);
            } else if is_hot || button.active {
                rounded(dc, button.area, if button.active { theme.pressed } else { theme.hover }, look.scale(8));
            }
            let colour = if button.enabled { theme.text } else { theme.faint };
            draw_face(dc, button, colour, look);
        }
    }
}

fn rounded(dc: HDC, area: RECT, colour: u32, round: i32) {
    unsafe {
        let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
        let (old, pen) = (SelectObject(dc, brush.into()), SelectObject(dc, GetStockObject(NULL_PEN)));
        let _ = RoundRect(dc, area.left, area.top, area.right + 1, area.bottom + 1, round, round);
        SelectObject(dc, old);
        SelectObject(dc, pen);
        let _ = DeleteObject(brush.into());
    }
}

fn draw_face(dc: HDC, button: &Button, colour: u32, look: &Look) {
    let write = |text: &str, mut area: RECT, colour: u32, font: HFONT, align| unsafe {
        let mut units: Vec<u16> = text.encode_utf16().collect();
        SelectObject(dc, font.into());
        SetTextColor(dc, COLORREF(bgr(colour) as u32));
        DrawTextW(dc, &mut units, &mut area, align | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_NOCLIP);
    };
    let area = button.area;
    let arrow = if button.enabled { look.theme.muted } else { colour };
    match button.face {
        Face::Text(text) | Face::Framed(text) => write(text, area, colour, look.text, DT_CENTER),
        Face::Letters(text, line) => {
            write(text, area, colour, look.text, DT_CENTER);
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
            write(text, inside, colour, look.text, DT_LEFT);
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
        let all = Fit { places: vec![5, 37, 78], lines: vec![72], more: None };
        assert_eq!(fit(&THREE, 5, 118, 2, 9, 30), all);
        assert_eq!(fit(&THREE, 5, 900, 2, 9, 30), all);
        assert_eq!(fit(&[], 5, 900, 2, 9, 30), Fit::default());
    }

    #[test]
    fn the_others_go_behind_a_button_that_fits_too() {
        assert_eq!(fit(&THREE, 5, 117, 2, 9, 30), Fit { places: vec![5, 37], lines: vec![], more: Some(69) });
        assert_eq!(fit(&THREE, 5, 98, 2, 9, 30), Fit { places: vec![5], lines: vec![], more: Some(37) });
        assert_eq!(fit(&THREE, 5, 20, 2, 9, 30), Fit { places: vec![], lines: vec![], more: Some(5) });
    }

    fn state() -> State {
        State {
            view: View::Split,
            heading: 0,
            typing: true,
            in_table: false,
            in_code: false,
            undo: false,
            redo: false,
            second: true,
            find: Shown::Replace,
            case: false,
            word: false,
            found: true,
        }
    }

    fn enabled(state: State) -> Vec<u16> {
        text_buttons(&state).iter().filter(|button| button.enabled).map(|button| button.command).collect()
    }

    #[test]
    fn what_does_nothing_is_grey() {
        assert_eq!(enabled(state()).len(), 16);
        assert_eq!(enabled(State { typing: false, ..state() }), []);
        assert_eq!(enabled(State { in_code: true, ..state() }), [cmd::CODE_BLOCK, cmd::TABLE_SIZE, cmd::RULE]);
        assert_eq!(
            enabled(State { in_table: true, ..state() }),
            [cmd::BOLD, cmd::ITALIC, cmd::STRIKE, cmd::CODE, cmd::LINK, cmd::IMAGE, cmd::TABLE_SIZE],
        );
    }

    #[test]
    fn every_command_has_one_button() {
        let all = [window_buttons(&state()), view_buttons(&state()), text_buttons(&state()), find_buttons(&state())];
        let mut commands: Vec<u16> = all.iter().flatten().map(|button| button.command).collect();
        let count = commands.len();
        commands.sort_unstable();
        commands.dedup();
        assert_eq!(commands.len(), count);
    }
}
