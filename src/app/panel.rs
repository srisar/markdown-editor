//! The panel below the text. It has two pages, the search in all files and the files that changed since the last commit.
//! Each has a button in the status bar, as they have nothing to do with each other. What was put aside is on a third
//! page, which the second one leads to.
use mdcore::settings::CHANGES_WIDTH;

use super::aside::Asides;
use super::changes::look_of;
use super::explorer::{hover, track_leaving, write};
use super::review::{REACH, Review};
use super::replacing::{Replace, focus_box};
use super::searching::Search;
use super::tab_bar::{Skin, draw_row};
use super::*;
use crate::canvas::{Canvas, Round, mix, text_on};
use crate::gloss::{EDGE, ROUND, field_border};
use crate::tip::Tip;

/// Sizes at 96 dots per inch: the least height of the panel, what is left for the text, and how much of the upper edge
/// can be dragged.
const LEAST: i32 = 90;
const TEXT: i32 = 90;
const GRIP: i32 = 4;
/// In the row at the top: before its first part, between two parts, the box to write in, and a button.
const PAD: i32 = 12;
const GAP: i32 = 10;
const FIELD: i32 = 320;
const LEAST_FIELD: i32 = 110;
/// The box gives up some of its width for the number of matches, but not below the second of these.
const COUNT: i32 = 170;
const SHORT_FIELD: i32 = 170;
const FIELD_HEIGHT: i32 = 26;
const BUTTON: i32 = 28;
const BUTTON_HEIGHT: i32 = 24;
/// The arrow that shows the row to replace something, that row, and the line at the bottom that says what was done.
const ARROW: i32 = 20;
const REPLACE_ROW: i32 = 32;
const TOLD: i32 = 32;
/// On both sides of what a button says.
const BUTTON_PAD: i32 = 14;
/// A narrower panel doesn't have the name of the page.
const WIDE: i32 = 460;
/// Of the buttons in the status bar that open the panel: before the icon, for the icon, and after the name.
const OPENER_PAD: i32 = 10;
const OPENER_ICON: i32 = 24;
/// In a narrower window, they have no names.
const WIDE_WINDOW: i32 = 560;
/// The line at the top of a button while its page is open.
const OPEN_LINE: i32 = 2;

const NAME: &str = "Search";
const CHANGES: &str = "Changes";
/// Around what a button in the row at the top says.
const WORD_PAD: i32 = 9;
const OPEN_FILE: &str = "Open file";
const REPLACE: &str = "Replace";
const UNDO: &str = "Undo";
const ASIDE: &str = "Put aside";
const BRING: &str = "Bring back";
const DELETE: &str = "Delete";
/// The icon in a button with words.
const WORD_ICON: i32 = 20;
/// A number in a round field, and the room around it.
const BADGE: i32 = 18;
const BADGE_PAD: i32 = 12;
/// The row above the texts, with the file that they are from.
const FILE_ROW: i32 = 34;
/// With less room than this for the texts and that row, the file is in the row at the top.
const LOW_ROOM: i32 = 140;
/// The name of a file gets this before there is anything else than the arrows, and two names get it twice.
const LEAST_NAME: i32 = 90;
/// What the file needs in the row at the top, to be beside the list and not above it.
const LEAST_FILE: i32 = 200;
/// What happened to the file is in a small frame.
const STATE_PAD: i32 = 10;
const STATE_HEIGHT: i32 = 18;
/// The line at the left of the strip.
const STRIP_EDGE: i32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Page {
    #[default]
    Search,
    Changes,
    /// What was put aside.
    Aside,
}

/// What can be clicked in the row at the top.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Previous,
    Next,
    Open,
    Commit,
    Case,
    Word,
    More,
    Close,
    /// Shows or hides the row to replace something.
    Arrow,
    /// The button in that row.
    Replace,
    /// The line at the bottom, the button in it, and its cross.
    Told,
    Undo,
    Forget,
    /// In the strip: its button, and its cross.
    Strip,
    CloseStrip,
    /// The button that leads to what was put aside, and on that page the one back, and the two below the list.
    Asides,
    Back,
    Bring,
    Delete,
    /// The edge between the list of files and their texts.
    Divider,
    /// The edge towards the text, for the height.
    Edge,
}

pub(super) struct Panel {
    pub hwnd: HWND,
    pub search: Search,
    pub replace: Replace,
    pub review: Review,
    pub aside: Asides,
    /// How high the strip was when everything got its place.
    pub strip: Cell<i32>,
    pub page: Cell<Page>,
    tip: Tip,
    /// For the button in the status bar, which is in the main window.
    opener_tip: Tip,
    /// Whether it is wanted. There can be no room for it.
    is_shown: Cell<bool>,
    /// How high it is once it is there.
    height: Cell<i32>,
    hot: Cell<Option<Part>>,
    pressed: Cell<Option<Part>>,
    /// How far from the edge the mouse took it.
    grip: Cell<i32>,
    /// What had the keyboard when another window came to the front.
    had_focus: Cell<Option<HWND>>,
}

impl Panel {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<Panel> {
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: w!("StrykPanel"),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("StrykPanel"), w!(""), WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            Ok(Panel {
                hwnd,
                search: Search::new(hwnd, instance)?,
                replace: Replace::new(hwnd, instance)?,
                review: Review::new(hwnd, instance)?,
                aside: Asides::new(hwnd, instance)?,
                strip: Cell::default(),
                page: Cell::default(),
                tip: Tip::new(hwnd),
                opener_tip: Tip::new(parent),
                is_shown: Cell::default(),
                height: Cell::default(),
                hot: Cell::default(),
                pressed: Cell::default(),
                grip: Cell::default(),
                had_focus: Cell::default(),
            })
        }
    }

    pub fn set_look(&self, look: &menu::Look, code_font: &str) {
        self.tip.set_look(look);
        self.opener_tip.set_look(look);
        self.search.set_look(look, code_font);
        unsafe {
            let font = WPARAM(look.font().0 as usize);
            SendMessageW(self.replace.edit, WM_SETFONT, Some(font), Some(LPARAM(1)));
        }
        self.review.set_look(look, code_font);
        self.aside.set_look(look);
        self.redraw();
    }

    pub fn redraw(&self) {
        self.redraw_top();
        self.search.list.redraw();
        self.review.redraw();
        self.aside.list.redraw();
    }

    pub fn redraw_top(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Whether the keyboard works in the panel when it is in this window.
    pub fn is_part(&self, window: HWND) -> bool {
        let review = [self.review.list.hwnd, self.review.edit, self.hwnd, self.replace.edit];
        [self.search.edit, self.search.list.hwnd, self.aside.list.hwnd].contains(&window) || review.contains(&window)
    }

    pub fn has_focus(&self) -> bool {
        self.is_part(unsafe { GetFocus() })
    }

    pub fn remember_focus(&self) {
        self.had_focus.set(Some(unsafe { GetFocus() }).filter(|window| self.is_part(*window)));
    }

    /// Gives the keyboard back to what had it. Returns false if that isn't in the panel.
    pub fn restore_focus(&self) -> bool {
        let back = self.had_focus.take().filter(|window| unsafe { IsWindowVisible(*window) }.as_bool());
        if let Some(window) = back {
            let _ = unsafe { SetFocus(Some(window)) };
        }
        back.is_some()
    }

    /// With the part that can't be seen while it slides.
    fn size(&self) -> (i32, i32) {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        (client.right, self.height.get())
    }
}

/// The command that opens a page.
fn opener_of(page: Page) -> u16 {
    match page {
        Page::Search => cmd::SEARCH_FILES,
        Page::Changes | Page::Aside => cmd::SHOW_CHANGES,
    }
}

/// Where everything in the row at the top goes.
#[derive(Debug, PartialEq)]
struct Places {
    /// For the name of the page.
    name: Option<RECT>,
    arrow: RECT,
    field: RECT,
    case: RECT,
    word: RECT,
    /// For how many matches there are.
    count: RECT,
    more: RECT,
    close: RECT,
}

/// `name` is the width of the name, and `room` where the parts can be in the height.
fn places(width: i32, name: i32, room: std::ops::Range<i32>, scale: impl Fn(i32) -> i32) -> Places {
    let at = |left: i32, width: i32, height: i32| {
        let top = (room.start + room.end - height) / 2;
        RECT { left, top, right: left + width, bottom: top + height }
    };
    let (gap, button, high) = (scale(GAP), scale(BUTTON), scale(BUTTON_HEIGHT));
    let close = at(width - scale(EDGE) - button, button, high);
    let more = at(close.left - button, button, high);
    let has_name = width >= scale(WIDE);
    let arrow = if has_name { scale(PAD) + name + scale(EDGE) } else { scale(EDGE) };
    let arrow = at(arrow, scale(ARROW), high);
    let start = arrow.right + scale(EDGE);
    let buttons = scale(EDGE) + 2 * button;
    let most = more.left - start - buttons - gap;
    let beside_count = (most - gap - scale(COUNT)).max(scale(SHORT_FIELD));
    let wide = most.min(beside_count).min(scale(FIELD)).max(scale(LEAST_FIELD));
    let field = at(start, wide, scale(FIELD_HEIGHT));
    let case = at(field.right + scale(EDGE), button, high);
    let word = at(case.right, button, high);
    let left = word.right + gap;
    let count = RECT { left, right: (more.left - gap).max(left), top: room.start, bottom: room.end };
    let name = has_name.then(|| RECT { left: scale(PAD), right: scale(PAD) + name, top: room.start, bottom: room.end });
    Places { name, arrow, field, case, word, count, more, close }
}

/// The parts of the row to replace something, which are below those of the search.
struct ReplacePlaces {
    label: Option<RECT>,
    field: RECT,
    button: RECT,
}

/// The row begins at `top`. `label` and `button` are the widths of what is written there.
fn replace_places(
    places: &Places, top: i32, width: i32, [label, button]: [i32; 2], scale: impl Fn(i32) -> i32,
) -> ReplacePlaces {
    let field = RECT { top, bottom: top + scale(FIELD_HEIGHT), ..places.field };
    // Below the name of the page.
    let right = scale(PAD) + label;
    let has_label = places.name.is_some() && right < field.left;
    let label = has_label.then(|| RECT { left: scale(PAD), right, ..field });
    let left = places.case.left;
    let right = (left + button + 2 * scale(BUTTON_PAD)).min(width - scale(EDGE));
    ReplacePlaces { label, field, button: RECT { left, right, ..field } }
}

/// The line at the bottom: what it says, its button if it has one, and its cross. `undo` is the width of what is
/// written on the button.
struct ToldPlaces {
    row: RECT,
    text: RECT,
    undo: RECT,
    close: RECT,
}

/// `told` is how wide the text is.
fn told_places((width, height): (i32, i32), told: i32, undo: Option<i32>, scale: impl Fn(i32) -> i32) -> ToldPlaces {
    let row = RECT { left: 0, top: height - scale(TOLD), right: width, bottom: height };
    let high = scale(BUTTON_HEIGHT);
    let top = (row.top + row.bottom - high) / 2;
    let button = |left: i32, wide: i32| RECT { left, top, right: left + wide, bottom: top + high };
    let close = button(width - scale(EDGE) - scale(BUTTON), scale(BUTTON));
    let wide = undo.map_or(0, |undo| undo + 2 * scale(BUTTON_PAD));
    let (left, gap) = (scale(PAD), if undo.is_some() { scale(PAD) } else { 0 });
    // The button is right after the text, or before the cross.
    let right = (left + told).min(close.left - scale(EDGE) - wide - gap).max(left);
    ToldPlaces { row, text: RECT { left, right, ..row }, undo: button(right + gap, wide), close }
}

/// The same for the page with the files that changed, and the one with what was put aside.
struct ReviewPlaces {
    /// The name of the page, for which there is always room, and how many things are on it.
    name: RECT,
    count: RECT,
    /// What is left in the row. In a low panel, the file is here.
    file: RECT,
    /// These two are only on one of the pages.
    asides: RECT,
    asides_count: RECT,
    back: RECT,
}

/// How wide things are in that row. What isn't there has no width.
#[derive(Clone, Copy, Default)]
struct ReviewWidths {
    name: i32,
    count: Option<i32>,
    /// The words, which are left out in a narrow panel, and the number.
    asides: Option<[i32; 2]>,
    has_back: bool,
}

/// `list` is how wide the list below is.
fn review_places(places: &Places, widths: ReviewWidths, list: i32, scale: impl Fn(i32) -> i32) -> ReviewPlaces {
    let badge = |left: i32, width: Option<i32>| {
        let top = (places.close.top + places.close.bottom - scale(BADGE)) / 2;
        RECT { left, top, right: left + width.unwrap_or(0), bottom: top + scale(BADGE) }
    };
    let gap = scale(6);
    let of_asides = widths.asides.map(|[words, count]| {
        let words = if words > 0 { words + gap } else { 0 };
        scale(EDGE) + 2 * scale(WORD_PAD) + scale(WORD_ICON) + words + count
    });
    let right = places.more.left - if of_asides.is_some() { scale(EDGE) } else { 0 };
    let asides = RECT { left: places.more.left - of_asides.unwrap_or(0), right, ..places.close };
    let count = widths.asides.map(|[_, count]| count);
    let asides_count = badge(asides.right - scale(WORD_PAD) - count.unwrap_or(0), count);
    let RECT { top, bottom, .. } = places.count;
    let back = RECT { left: scale(EDGE), right: scale(EDGE) + scale(BUTTON), ..places.close };
    let back = if widths.has_back { back } else { RECT { right: back.left, ..back } };
    let left = if widths.has_back { back.right + scale(EDGE) } else { scale(PAD) };
    let name = RECT { left, top, right: left + widths.name, bottom };
    let count = badge(name.right + if widths.count.is_some() { gap } else { 0 }, widths.count);
    let left = list.min(asides.left - scale(LEAST_FILE)).max(count.right + scale(GAP)).min(asides.left);
    let file = RECT { left, top, right: asides.left, bottom };
    ReviewPlaces { name, count, file, asides, asides_count, back }
}

/// The file whose texts are shown.
struct FilePlaces {
    state: RECT,
    name: RECT,
    count: RECT,
    previous: RECT,
    next: RECT,
    open: RECT,
}

/// How wide the words of that are. What isn't there has no width.
#[derive(Clone, Copy, Default)]
struct FileWidths {
    state: i32,
    name: i32,
    /// What the name has to have before there is a number or a button.
    least: i32,
    count: i32,
    open: Option<i32>,
}

/// Without room for all of it in `row`, first the button goes, and then the number of changes.
fn file_places(row: RECT, widths: FileWidths, scale: impl Fn(i32) -> i32) -> FilePlaces {
    let at = |left: i32, width: i32, height: i32| {
        let top = (row.top + row.bottom - height) / 2;
        RECT { left, top, right: left + width, bottom: top + height }
    };
    let has_state = widths.state > 0;
    let state = if has_state { widths.state + scale(STATE_PAD) } else { 0 };
    let state = at(row.left + scale(PAD), state, scale(STATE_HEIGHT));
    let left = state.right + if has_state { scale(8) } else { 0 };
    let right = row.right - scale(EDGE);
    let arrows = scale(EDGE) + 2 * scale(BUTTON);
    let count = if widths.count > 0 { widths.count + scale(BADGE_PAD) } else { 0 };
    let before_count = if count > 0 { scale(GAP) } else { 0 };
    let open = widths.open.map_or(0, |words| words + 2 * scale(WORD_PAD));
    let before_open = if open > 0 { scale(GAP) } else { 0 };
    let all = [(before_count, count, before_open, open), (before_count, count, 0, 0), (0, 0, 0, 0)];
    let room = |(before_count, count, before_open, open)| {
        right - left - arrows - (before_count + count) - (before_open + open)
    };
    let least = widths.name.min(widths.least);
    let shown = all.into_iter().find(|it| room(*it) >= least).unwrap_or_default();
    let (before_count, count, _, open) = shown;
    let name = RECT { left, right: left + widths.name.min(room(shown)).max(0), ..row };
    let count = at(name.right + before_count, count, scale(BADGE));
    let button = if count.right + arrows <= right { scale(BUTTON) } else { 0 };
    let start = (count.right + scale(EDGE)).min(right);
    let previous = at(start, button, scale(BUTTON_HEIGHT));
    let next = at(previous.right, button, scale(BUTTON_HEIGHT));
    FilePlaces { state, name, count, previous, next, open: at(right - open, open, scale(BUTTON_HEIGHT)) }
}

/// How much of `room` the old name of a file gets. Both are cut if they have to, but none of them is missing.
fn before_name(old: i32, new: i32, room: i32) -> i32 {
    old.min((room - new).max(room / 2)).max(0)
}

/// Behind a number that is only for information.
fn quiet_badge(theme: &Theme) -> u32 {
    mix(theme.bar, theme.text, 24)
}

/// The two buttons below the list with what was put aside. In a narrow list, the second one only has an icon.
fn aside_buttons(row: RECT, [bring, delete]: [i32; 2], scale: impl Fn(i32) -> i32) -> [RECT; 2] {
    let [bring, delete] = [bring, delete].map(|words| words + 2 * scale(BUTTON_PAD));
    let has_room = bring + scale(6) + delete <= row.right - row.left;
    let left = row.right - if has_room { delete } else { scale(BUTTON) };
    [RECT { right: left - scale(6), ..row }, RECT { left, ..row }]
}

/// The strip above the files.
struct StripPlaces {
    row: RECT,
    icon: RECT,
    text: RECT,
    button: RECT,
    close: RECT,
}

/// The strip begins at `row`. `words` is the width of what is written on its button.
fn strip_places(row: RECT, words: i32, scale: impl Fn(i32) -> i32) -> StripPlaces {
    let high = scale(BUTTON_HEIGHT);
    let top = (row.top + row.bottom - high) / 2;
    let beside = |right: i32, wide: i32| RECT { left: right - wide, top, right, bottom: top + high };
    let close = beside(row.right - scale(EDGE), scale(BUTTON));
    let button = beside(close.left - scale(EDGE), words + 2 * scale(BUTTON_PAD));
    let icon = RECT { left: scale(PAD), right: scale(PAD + 18), ..row };
    let left = icon.right + scale(6);
    let text = RECT { left, right: (button.left - scale(GAP)).max(left), ..row };
    StripPlaces { row, icon, text, button, close }
}

extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.panel.hwnd == hwnd)
        .and_then(|app| app.panel_message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

impl App {
    /// How high the panel is, or 0 without one. While it slides, this is where it goes.
    pub(super) fn panel_height(&self) -> i32 {
        if self.panel.is_shown.get() { self.high_panel() } else { 0 }
    }

    /// How high it would be, or 0 if there can't be one.
    fn high_panel(&self) -> i32 {
        if self.shows_guide() {
            return 0;
        }
        let room = self.client().bottom - self.scale(STATUS) - self.top();
        let (wanted, most) = (self.scale(self.settings.borrow().panel_height), room - self.scale(TEXT));
        if most < self.scale(LEAST) { 0 } else { wanted.max(self.least_panel()).min(most) }
    }

    /// Lower, there would be no room for the list.
    fn least_panel(&self) -> i32 {
        let replace = &self.panel.replace;
        let row = if replace.is_open() { REPLACE_ROW } else { 0 };
        let told = if replace.told().is_some() { TOLD } else { 0 };
        self.scale(LEAST + row + told) + self.strip_height()
    }

    /// Where the text ends, above the panel and the status bar.
    pub(super) fn text_bottom(&self) -> i32 {
        let slide = self.sliding.panel.get();
        let panel = slide.map_or_else(|| self.panel_height(), |slide| slide.part_of(self.high_panel()));
        self.client().bottom - self.scale(STATUS) - panel
    }

    pub(super) fn set_panel_look(&self) {
        let font = self.settings.borrow().editor_font.name.clone();
        self.panel.set_look(&self.menu_look(), if font.is_empty() { EDITOR_FONT } else { &font });
    }

    /// Returns false if there is no room for it.
    pub(super) fn show_panel(&self) -> bool {
        if !self.panel.is_shown.replace(true) {
            self.start_sliding(&self.sliding.panel, true);
        }
        self.arrange();
        let has_room = self.panel_height() > 0;
        if !has_room {
            self.hide_panel();
            self.notify("The window is too low for the panel");
        }
        self.update_status();
        has_room
    }

    pub(super) fn hide_panel(&self) {
        if !self.panel.is_shown.replace(false) {
            return;
        }
        self.stop_searching();
        self.drop_other_results();
        self.start_sliding(&self.sliding.panel, false);
        self.arrange();
        self.update_status();
        self.look_up();
    }

    pub(super) fn is_page_shown(&self, page: Page) -> bool {
        self.panel.is_shown.get() && self.panel.page.get() == page
    }

    /// Which page the panel has, also while it isn't shown.
    pub(super) fn set_panel_page(&self, page: Page) {
        let before = self.panel.page.replace(page);
        if before == page {
            return;
        }
        // That page shows other texts for the same files.
        if [before, page].contains(&Page::Aside) {
            self.panel.review.is_other.set(true);
        }
        self.arrange_strip();
        if self.panel.is_shown.get() {
            // What was searched for has marks in the text only while it can be seen.
            self.look_up();
        }
        match page {
            Page::Search => self.arrange_panel(),
            Page::Changes => self.fill_changes(None),
            Page::Aside => self.fill_asides(),
        }
    }

    /// The strip can be there now, or not any more. In a low panel, that changes how much room the text has.
    pub(super) fn arrange_strip(&self) {
        if self.strip_height() != self.panel.strip.get() && self.panel_height() > 0 {
            self.arrange();
        }
    }

    // ---- The buttons in the status bar

    /// The buttons that open a page and close it, at the left of the status bar: what each says, and where it is.
    fn openers(&self) -> Vec<(Page, String, RECT)> {
        if !self.has_folder() || self.shows_guide() {
            return Vec::new();
        }
        let (client, look) = (self.client(), self.menu_look());
        let has_names = client.right >= look.scale(WIDE_WINDOW);
        let top = client.bottom - look.scale(STATUS) + look.scale(1).max(1);
        let pages = [Page::Search].into_iter().chain(self.knows_changes().then_some(Page::Changes));
        let mut left = 0;
        let place = |page| {
            // The number stays, as that is different each time.
            let text = match (page, self.panel.review.count()) {
                _ if has_names => self.title_of(page),
                (Page::Changes, count) if count > 0 => count.to_string(),
                _ => String::new(),
            };
            let wide = if text.is_empty() { look.scale(EDGE) } else { look.text_width(&text) + look.scale(OPENER_PAD) };
            let right = left + look.scale(OPENER_PAD) + look.scale(OPENER_ICON) + wide;
            let area = RECT { left, top, right, bottom: client.bottom };
            left = right;
            (page, text, area)
        };
        pages.map(place).collect()
    }

    /// Where the rest of the status bar begins.
    pub(super) fn end_of_openers(&self) -> i32 {
        self.openers().last().map_or(0, |(_, _, area)| area.right)
    }

    /// The command of the button at a place in the status bar.
    pub(super) fn opener_at(&self, x: i32) -> Option<u16> {
        let openers = self.openers();
        let (page, ..) = openers.iter().find(|(_, _, area)| (area.left..area.right).contains(&x))?;
        Some(opener_of(*page))
    }

    /// A click on a button for a page. That closes the page if it is open.
    pub(super) fn use_opener(&self, page: Page) {
        match page {
            _ if self.is_opener_open(page) => self.hide_panel(),
            Page::Search => self.search_files(),
            Page::Changes | Page::Aside => self.show_changes(),
        }
    }

    pub(super) fn is_opener_open(&self, page: Page) -> bool {
        self.panel_height() > 0 && opener_of(self.panel.page.get()) == opener_of(page)
    }

    /// Shows what the button of this command is for, or hides that.
    pub(super) fn set_opener_hot(&self, command: Option<u16>) {
        let Some((page, _, area)) = self.openers().into_iter().find(|(page, ..)| command == Some(opener_of(*page)))
        else {
            return self.panel.opener_tip.hide();
        };
        let what = match (page, self.panel.review.count()) {
            (Page::Search, _) => "Search in all files (Ctrl+Shift+F)".to_string(),
            (_, 0) => "Nothing changed since the last commit (Ctrl+Shift+G)".to_string(),
            (_, 1) => "1 file changed since the last commit (Ctrl+Shift+G)".to_string(),
            (_, count) => format!("{count} files changed since the last commit (Ctrl+Shift+G)"),
        };
        self.panel.opener_tip.show(page as usize, area, &what);
    }

    pub(super) fn draw_openers(&self, dc: HDC, hot: Option<u16>) {
        let look = self.menu_look();
        let theme = look.theme();
        let fill = |area: RECT, colour: u32| unsafe {
            let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
            FillRect(dc, &area, brush);
            let _ = DeleteObject(brush.into());
        };
        for (page, text, area) in self.openers() {
            let is_open = self.is_opener_open(page);
            let is_lit = is_open || hot == Some(opener_of(page));
            if is_lit {
                fill(area, theme.hover);
            }
            if is_open {
                fill(RECT { bottom: area.top + look.scale(OPEN_LINE), ..area }, look.accent());
            }
            let colour = if is_lit { theme.text } else { theme.muted };
            let sign = if page == Page::Search { icons::SEARCH_FILES } else { icons::CHANGES };
            let own = icons::colour(sign, theme.dark).filter(|_| look.coloured.get());
            let left = area.left + look.scale(OPENER_PAD);
            let icon = RECT { left, right: left + look.scale(OPENER_ICON), ..area };
            let line = DT_SINGLELINE | DT_VCENTER;
            unsafe {
                write(dc, sign, look.small_icons, icon, own.unwrap_or(colour), line);
                write(dc, &text, look.font(), RECT { left: icon.right, ..area }, colour, line);
            }
        }
    }

    // ---- Its place

    /// Positions the panel below the text and what is in it.
    pub(super) fn arrange_panel(&self) {
        let (panel, height) = (&self.panel, self.high_panel());
        let (is_wanted, is_moving) = (self.panel_height() > 0, self.sliding.panel.get().is_some());
        let is_full = self.settings.borrow().panel_full_width;
        let across = if is_full { 0..self.client().right } else { self.text_area() };
        let had_focus = !is_wanted && panel.has_focus();
        if is_wanted || is_moving {
            let (top, width) = (self.text_bottom(), across.end - across.start);
            let seen = (self.client().bottom - self.scale(STATUS) - top).max(0);
            let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            let before = (panel.size().0, panel.height.replace(height));
            unsafe {
                let _ = SetWindowPos(panel.hwnd, None, across.start, top, width, seen, flags);
            }
            if self.sliding.is_frame.get() && before == (width, height) {
                return;
            }
        } else {
            unsafe {
                let _ = ShowWindow(panel.hwnd, SW_HIDE);
            }
        }
        if had_focus {
            self.focus_document();
        }
        if !is_wanted {
            return;
        }
        let look = self.menu_look();
        let is_search = panel.page.get() == Page::Search;
        panel.strip.set(self.strip_height());
        let boxes = [
            (panel.search.edit, self.panel_places().field, is_search),
            (panel.replace.edit, self.replace_places().field, is_search && panel.replace.is_open()),
        ];
        for (edit, frame, is_shown) in boxes {
            let (line, flags) = (look.text_height(), SWP_NOZORDER | SWP_NOACTIVATE);
            let (left, right) = (frame.left + look.scale(ICON), frame.right - look.scale(8));
            unsafe {
                let had_focus = GetFocus() == edit;
                let top = (frame.top + frame.bottom - line) / 2;
                let _ = SetWindowPos(edit, None, left, top, (right - left).max(0), line, flags);
                let _ = ShowWindow(edit, if is_shown { SW_SHOWNA } else { SW_HIDE });
                if had_focus && !is_shown {
                    let _ = SetFocus(Some(if is_search { panel.search.edit } else { panel.hwnd }));
                }
            }
        }
        self.arrange_results();
        self.arrange_review(!is_search);
        panel.redraw();
    }

    /// Below the rows at the top, and above the line at the bottom.
    pub(super) fn panel_room(&self) -> RECT {
        let ((width, height), replace) = (self.panel.size(), &self.panel.replace);
        let is_search = self.panel.page.get() == Page::Search;
        let row = if is_search && replace.is_open() { self.scale(REPLACE_ROW) } else { 0 };
        let told = if is_search && replace.told().is_some() { self.scale(TOLD) } else { 0 };
        let top = self.panel_top() + row + self.strip_height() + self.scale(EDGE);
        RECT { left: 0, top, right: width, bottom: (height - told).max(top) }
    }

    fn replace_places(&self) -> ReplacePlaces {
        let look = self.menu_look();
        // It doesn't get smaller while the matches are counted.
        let button = look.text_width(&self.replace_button().0).max(look.text_width("Replace all 99"));
        let top = self.panel_top() + look.scale(EDGE + 2);
        let widths = [look.text_width(REPLACE) + look.scale(2), button];
        replace_places(&self.panel_places(), top, self.panel.size().0, widths, |size| look.scale(size))
    }

    /// The line at the bottom, if there is one.
    fn told_places(&self) -> Option<ToldPlaces> {
        let replace = &self.panel.replace;
        let told = replace.told().filter(|_| self.panel.page.get() == Page::Search)?;
        let look = self.menu_look();
        let undo = replace.can_take_back().then(|| look.text_width(UNDO));
        let wide = look.text_width(&told.text) + look.scale(2);
        Some(told_places(self.panel.size(), wide, undo, |size| look.scale(size)))
    }

    fn strip_places(&self) -> Option<StripPlaces> {
        let (height, top, look) = (self.strip_height(), self.panel_top(), self.menu_look());
        let row = RECT { left: 0, top, right: self.panel.size().0, bottom: top + height };
        let words = look.text_width(self.strip()?.button);
        Some(strip_places(row, words, |size| look.scale(size)))
    }

    /// The two buttons below the list with what was put aside.
    fn aside_buttons(&self) -> [RECT; 2] {
        let look = self.menu_look();
        let words = [BRING, DELETE].map(|words| look.text_width(words));
        aside_buttons(self.commit_places().button, words, |size| look.scale(size))
    }

    /// Whether the page has a list and texts beside it.
    fn has_rows(&self) -> bool {
        match self.panel.page.get() {
            Page::Search => false,
            Page::Changes => self.panel.review.count() > 0,
            Page::Aside => self.aside_count() > 0,
        }
    }

    /// How high the row at the top is, with the line above it.
    fn panel_top(&self) -> i32 {
        self.scale(1).max(1) + self.tab_row_height()
    }

    fn panel_places(&self) -> Places {
        let (look, room, line) = (self.menu_look(), self.tab_room(), self.scale(1).max(1));
        let name = look.text_width(&self.page_title()) + look.scale(2);
        places(self.panel.size().0, name, room.start + line..room.end + line, |size| self.scale(size))
    }

    fn page_title(&self) -> String {
        self.title_of(self.panel.page.get())
    }

    fn title_of(&self, page: Page) -> String {
        match Self::name_of(page) {
            name if page == Page::Search => name.into(),
            name => self.count_of(page).map_or(name.into(), |count| format!("{name}  {count}")),
        }
    }

    fn name_of(page: Page) -> &'static str {
        match page {
            Page::Search => NAME,
            Page::Changes => CHANGES,
            Page::Aside => ASIDE,
        }
    }

    /// How many things are on a page. Without a change there is no number.
    fn count_of(&self, page: Page) -> Option<usize> {
        match page {
            Page::Search => None,
            Page::Changes => Some(self.panel.review.count()).filter(|count| *count > 0),
            Page::Aside => Some(self.asides().len()),
        }
    }

    fn review_places(&self) -> ReviewPlaces {
        let (look, page) = (self.menu_look(), self.panel.page.get());
        let is_wide = self.panel.size().0 >= look.scale(WIDE);
        let badge = |count: usize| look.text_width(&count.to_string()) + look.scale(BADGE_PAD);
        let asides = self.asides().len();
        let words = if is_wide { look.text_width(ASIDE) + look.scale(2) } else { 0 };
        let widths = ReviewWidths {
            name: look.text_width(Self::name_of(page)) + look.scale(2),
            count: self.count_of(page).map(badge),
            asides: (page == Page::Changes && asides > 0).then(|| [words, badge(asides)]),
            has_back: page == Page::Aside,
        };
        let list = if self.has_rows() { self.list_width() } else { 0 };
        review_places(&self.panel_places(), widths, list, |size| look.scale(size))
    }

    /// The row above the texts, if the panel is high enough for it.
    pub(super) fn file_row(&self) -> Option<RECT> {
        let room = self.panel_room();
        let has_it = self.has_rows() && room.bottom - room.top >= self.scale(LOW_ROOM);
        let top = room.top - self.scale(EDGE);
        has_it.then(|| RECT { left: self.list_width(), top, right: room.right, bottom: top + self.scale(FILE_ROW) })
    }

    fn file_places(&self) -> FilePlaces {
        let (look, file) = (self.menu_look(), self.shown_file());
        let row = self.file_row().unwrap_or_else(|| self.review_places().file);
        let width = |text: &str| if text.is_empty() { 0 } else { look.text_width(text) + look.scale(2) };
        let widths = file.map_or(FileWidths::default(), |file| FileWidths {
            state: file.state.map_or(0, |state| look.text_width(look_of(state).1)),
            name: width(&file.before) + width(&file.name),
            least: look.scale(LEAST_NAME) * if file.before.is_empty() { 1 } else { 2 },
            // The arrows stay where they are while somebody clicks them.
            count: file.counts.iter().map(|text| width(text)).max().unwrap_or(0),
            open: (self.panel.page.get() == Page::Changes).then(|| look.text_width(OPEN_FILE)),
        });
        file_places(row, widths, |size| look.scale(size))
    }

    fn panel_part_at(&self, x: i32, y: i32) -> Option<Part> {
        if y < self.scale(GRIP) {
            return Some(Part::Edge);
        }
        let is_in = |area: RECT| (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y);
        let places = self.panel_places();
        let mut parts = vec![(Part::More, places.more), (Part::Close, places.close)];
        if let Some(strip) = self.strip_places() {
            parts.extend([(Part::Strip, strip.button), (Part::CloseStrip, strip.close)]);
        }
        match self.panel.page.get() {
            Page::Search => {
                if let Some(told) = self.told_places() {
                    parts.extend([(Part::Undo, told.undo), (Part::Forget, told.close), (Part::Told, told.text)]);
                }
                if self.panel.replace.is_open() {
                    parts.push((Part::Replace, self.replace_places().button));
                }
                parts.extend([(Part::Case, places.case), (Part::Word, places.word), (Part::Arrow, places.arrow)]);
            }
            _ if self.is_near_divider(x, y) => return Some(Part::Divider),
            page => {
                let own = self.review_places();
                parts.extend([(Part::Asides, own.asides), (Part::Back, own.back)]);
                if self.has_rows() {
                    let file = self.file_places();
                    parts.extend([(Part::Previous, file.previous), (Part::Next, file.next), (Part::Open, file.open)]);
                    if page == Page::Changes {
                        parts.push((Part::Commit, self.commit_places().button));
                    } else {
                        let [bring, delete] = self.aside_buttons();
                        parts.extend([(Part::Bring, bring), (Part::Delete, delete)]);
                    }
                }
            }
        }
        parts.into_iter().find(|(_, area)| is_in(*area)).map(|(part, _)| part)
    }

    fn is_near_divider(&self, x: i32, y: i32) -> bool {
        let top = self.panel_top() + self.strip_height();
        self.has_rows() && y >= top && (x - self.list_width()).abs() <= self.scale(REACH)
    }

    /// Whether the mouse has the edge between the list and the texts, which shows that.
    pub(super) fn is_on_divider(&self) -> bool {
        [self.panel.hot.get(), self.panel.pressed.get()].contains(&Some(Part::Divider))
    }

    /// What belongs to the file can be somewhere else now, also below a mouse that doesn't move.
    pub(super) fn file_moved(&self) {
        let panel = &self.panel;
        let is_over = [Part::Previous, Part::Next, Part::Open].map(Some).contains(&panel.hot.get());
        if is_over && panel.pressed.get().is_none() {
            let mut at = POINT::default();
            unsafe {
                let _ = GetCursorPos(&mut at);
                let _ = ScreenToClient(panel.hwnd, &mut at);
            }
            let part = self.panel_part_at(at.x, at.y);
            // The hint is at the old place.
            self.set_hot_in_panel(None);
            self.set_hot_in_panel(part);
        }
    }

    fn set_hot_in_panel(&self, part: Option<Part>) {
        let panel = &self.panel;
        let before = panel.hot.replace(part);
        if before == part {
            return;
        }
        if [before, part].contains(&Some(Part::Divider)) {
            panel.review.redraw_texts();
        }
        panel.redraw_top();
        let places = self.panel_places();
        match part {
            Some(Part::Case) => panel.tip.show(0, places.case, "Match case (Alt+C)"),
            Some(Part::Word) => panel.tip.show(1, places.word, "Whole word (Alt+W)"),
            Some(Part::Close) if panel.page.get() == Page::Aside => panel.tip.show(2, places.close, "Close"),
            Some(Part::Close) => panel.tip.show(2, places.close, "Close (Esc)"),
            Some(Part::Commit) => panel.tip.show(6, self.commit_places().button, "Commit the ticked files (Ctrl+Enter)"),
            Some(Part::More) => panel.tip.show(3, places.more, "More"),
            Some(Part::Previous) => panel.tip.show(4, self.file_places().previous, "Previous change (Shift+Alt+F5)"),
            Some(Part::Next) => panel.tip.show(5, self.file_places().next, "Next change (Alt+F5)"),
            Some(Part::Arrow) => {
                let is_open = panel.replace.is_open();
                let what = if is_open { "Hide the row to replace it" } else { "Replace (Ctrl+Shift+H)" };
                panel.tip.show(7, places.arrow, what);
            }
            Some(Part::Replace) => {
                panel.tip.show(8, self.replace_places().button, "Replace what is ticked, in all files (Ctrl+Enter)");
            }
            Some(part @ (Part::Told | Part::Undo | Part::Forget)) => {
                let (Some(own), Some(told)) = (self.told_places(), panel.replace.told()) else { return };
                match part {
                    Part::Undo => panel.tip.show(9, own.undo, "Take this back in all files"),
                    Part::Forget => panel.tip.show(10, own.close, "Close"),
                    _ if !told.more.is_empty() => panel.tip.show(11, own.text, &told.more),
                    _ => panel.tip.hide(),
                }
            }
            Some(part @ (Part::Strip | Part::CloseStrip)) => {
                let Some(strip) = self.strip_places() else { return };
                let (button, close) = match self.blocked() {
                    Some((branch, _)) => (format!("Try to switch to {branch} again"), "Stay on this branch"),
                    None => ("Bring these files back".into(), "Not now. They are still put aside"),
                };
                match part {
                    Part::Strip => panel.tip.show(12, strip.button, &button),
                    _ => panel.tip.show(13, strip.close, close),
                }
            }
            Some(Part::Asides) => panel.tip.show(14, self.review_places().asides, "Changes that were put aside"),
            Some(Part::Back) => panel.tip.show(15, self.review_places().back, "Back to the changes (Esc)"),
            Some(Part::Bring) => panel.tip.show(16, self.aside_buttons()[0], "Bring these files back (Ctrl+Enter)"),
            Some(Part::Delete) => panel.tip.show(17, self.aside_buttons()[1], "Delete these changes (Del)"),
            _ => panel.tip.hide(),
        }
    }

    /// What can be chosen for the panel.
    fn show_panel_menu(&self) {
        let Ok(mut menu) = Menu::new() else { return };
        let is_full = self.settings.borrow().panel_full_width;
        menu.item(cmd::PANEL_FULL_WIDTH, "Full width", true, is_full);
        menu.item(cmd::PANEL_TEXT_WIDTH, "Same width as the text", true, !is_full);
        menu.separator();
        let leaves_out = !self.settings.borrow().search_ignored;
        menu.item(cmd::SEARCH_IGNORED, "Leave out what .gitignore lists", true, leaves_out);
        menu.separator();
        menu.item(cmd::EXPLORER_SETTINGS, "Panel settings…", true, false);
        self.panel.tip.hide();
        let area = self.panel_places().more;
        let mut at = POINT { x: area.left, y: area.bottom + self.scale(2) };
        unsafe {
            let _ = ClientToScreen(self.panel.hwnd, &mut at);
        }
        let chosen = menu.show(self.hwnd, at.x, at.y, &self.menu_look());
        self.set_hot_in_panel(None);
        if let Some(command) = chosen {
            self.command(command);
        }
    }

    pub(super) fn set_panel_width(&self, is_full: bool) {
        if self.settings.borrow().panel_full_width != is_full {
            self.settings.borrow_mut().panel_full_width = is_full;
            self.arrange();
        }
    }

    /// Follows the mouse with the upper edge. `y` is a place in the panel.
    fn drag_panel_edge(&self, y: i32) {
        let height = self.panel.size().1 - y + self.panel.grip.get();
        let most = self.client().bottom - self.scale(STATUS) - self.top() - self.scale(TEXT);
        let (least, dots) = (self.least_panel(), unsafe { GetDpiForWindow(self.hwnd) } as i32);
        let wanted = (height.clamp(least, most.max(least)) * 96 + dots / 2) / dots;
        if self.settings.borrow().panel_height != wanted {
            self.settings.borrow_mut().panel_height = wanted;
            self.arrange_for_drag();
        }
    }

    fn panel_message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let panel = &self.panel;
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_PAINT => self.paint_panel(),
            WM_DRAWITEM => {
                let item = unsafe { &*(lparam.0 as *const DRAWITEMSTRUCT) };
                if item.hwndItem == panel.review.list.hwnd {
                    self.draw_changed_file(item);
                } else if item.hwndItem == panel.aside.list.hwnd {
                    self.draw_aside(item);
                } else {
                    self.draw_result(item);
                }
            }
            WM_COMMAND if lparam.0 == panel.search.edit.0 as isize => {
                if (wparam.0 >> 16) as u32 == EN_CHANGE {
                    self.search_typed();
                }
            }
            WM_COMMAND if lparam.0 == panel.replace.edit.0 as isize => {
                if (wparam.0 >> 16) as u32 == EN_CHANGE {
                    self.replacement_typed();
                }
            }
            WM_TIMER => self.search_waited(wparam.0),
            WM_CTLCOLOREDIT => unsafe {
                let (dc, look) = (HDC(wparam.0 as _), self.menu_look());
                let colour = COLORREF(bgr(look.theme().editor) as u32);
                SetTextColor(dc, COLORREF(bgr(look.theme().text) as u32));
                SetBkColor(dc, colour);
                SetDCBrushColor(dc, colour);
                return Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize));
            },
            WM_CTLCOLORLISTBOX => unsafe {
                SetDCBrushColor(HDC(wparam.0 as _), COLORREF(bgr(self.theme.get().bar) as u32));
                return Some(LRESULT(GetStockObject(DC_BRUSH).0 as isize));
            },
            WM_BAR_MOVED if panel.review.list.bar.sent(lparam) => panel.review.list.scroll_to(wparam.0),
            WM_BAR_MOVED if panel.aside.list.bar.sent(lparam) => panel.aside.list.scroll_to(wparam.0),
            WM_BAR_MOVED => panel.search.list.scroll_to(wparam.0),
            WM_MOUSEWHEEL if panel.page.get() == Page::Changes => panel.review.list.turn_wheel(wparam),
            WM_MOUSEWHEEL if panel.page.get() == Page::Aside => panel.aside.list.turn_wheel(wparam),
            WM_MOUSEWHEEL => panel.search.list.turn_wheel(wparam),
            // Without files, the panel itself has the keyboard.
            WM_KEYDOWN if wparam.0 == VK_ESCAPE.0 as usize => {
                self.hide_panel();
                self.focus_document();
            }
            WM_SETCURSOR => {
                let mut at = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut at);
                    let _ = ScreenToClient(panel.hwnd, &mut at);
                    let cursor = match () {
                        _ if wparam.0 != panel.hwnd.0 as usize => return None,
                        _ if at.y < self.scale(GRIP) => IDC_SIZENS,
                        _ if self.is_near_divider(at.x, at.y) => IDC_SIZEWE,
                        _ => return None,
                    };
                    SetCursor(LoadCursorW(None, cursor).ok());
                }
                return Some(LRESULT(1));
            }
            WM_MOUSEMOVE if panel.pressed.get() == Some(Part::Edge) => self.drag_panel_edge(y),
            WM_MOUSEMOVE if panel.pressed.get() == Some(Part::Divider) => self.set_list_width(x - panel.grip.get()),
            // Back to the width that it has at first.
            WM_LBUTTONDBLCLK if self.is_near_divider(x, y) => self.set_list_width(self.scale(CHANGES_WIDTH)),
            WM_MOUSEMOVE => {
                self.set_hot_in_panel(self.panel_part_at(x, y));
                track_leaving(panel.hwnd);
            }
            WM_MOUSELEAVE => self.set_hot_in_panel(None),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if self.panel_part_at(x, y) == Some(Part::More) => {
                self.show_panel_menu();
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                panel.pressed.set(self.panel_part_at(x, y));
                let is_divider = panel.pressed.get() == Some(Part::Divider);
                panel.grip.set(if is_divider { x - self.list_width() } else { y });
                unsafe { SetCapture(panel.hwnd) };
                panel.redraw_top();
            }
            WM_LBUTTONUP => {
                let pressed = panel.pressed.take();
                unsafe {
                    let _ = ReleaseCapture();
                }
                match pressed {
                    Some(Part::Edge) => {
                        self.sync_viewer();
                        self.set_hot_in_panel(self.panel_part_at(x, y));
                    }
                    Some(Part::More) => {}
                    // The mouse can be somewhere else, if the edge couldn't follow it.
                    Some(Part::Divider) => self.set_hot_in_panel(self.panel_part_at(x, y)),
                    _ if self.panel_part_at(x, y) != pressed => {}
                    Some(Part::Case) => self.switch_search_option(true),
                    Some(Part::Word) => self.switch_search_option(false),
                    Some(Part::Close) => self.hide_panel(),
                    Some(Part::Previous) => self.step_in_review(false),
                    Some(Part::Next) => self.step_in_review(true),
                    Some(Part::Open) => self.open_reviewed(),
                    Some(Part::Commit) => self.commit(),
                    Some(Part::Arrow) => self.switch_replace_row(),
                    Some(Part::Replace) => self.replace_in_files(),
                    Some(Part::Undo) => self.take_back_in_files(),
                    Some(Part::Forget) => self.forget_replaced(),
                    Some(part @ (Part::Strip | Part::CloseStrip | Part::Asides | Part::Back)) => {
                        // What is under the mouse goes away.
                        self.set_hot_in_panel(None);
                        match part {
                            Part::Strip => self.use_strip(),
                            Part::CloseStrip => self.close_strip(),
                            Part::Asides => self.show_asides(),
                            _ => self.show_changes(),
                        }
                    }
                    Some(Part::Bring) => self.bring_chosen_back(),
                    Some(Part::Delete) => self.delete_chosen(),
                    Some(Part::Told) => {}
                    // Beside the parts, such as in the frame around the box.
                    None if panel.page.get() == Page::Search => {
                        let is_low = panel.replace.is_open() && y >= self.panel_top();
                        focus_box(if is_low { panel.replace.edit } else { panel.search.edit }, false);
                    }
                    None => {}
                }
            }
            WM_CAPTURECHANGED => {
                panel.pressed.set(None);
                panel.redraw_top();
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// A button of glass, or only its frame while it does nothing.
    fn lay_button(&self, canvas: &mut Canvas, part: Part, area: RECT, is_on: bool) {
        let (panel, look) = (&self.panel, self.menu_look());
        let (theme, gloss, round) = (look.theme(), look.gloss(), Round::all(look.scale(ROUND)));
        if !is_on {
            return canvas.framed(area, round, look.scale(1).max(1), theme.border, &[theme.bar]);
        }
        gloss.lay_glass(canvas, area, round, panel.pressed.get() == Some(part), false, look.dpi);
        if panel.hot.get() == Some(part) {
            gloss.light_up(canvas, area, round, look.dpi);
        }
    }

    fn paint_panel(&self) {
        let (panel, look) = (&self.panel, self.menu_look());
        let (theme, gloss, (width, height)) = (look.theme(), look.gloss(), panel.size());
        let (pixel, skin, places) = (look.scale(1).max(1), Skin::of(&look), self.panel_places());
        let whole = RECT { left: 0, top: 0, right: width, bottom: height };
        let mut canvas = Canvas::new(width, height);
        canvas.fill(whole, &[theme.bar]);
        canvas.fill(RECT { bottom: pixel, ..whole }, &[skin.border]);
        draw_row(&mut canvas, RECT { top: pixel, bottom: self.panel_top(), ..whole }, skin, |size| look.scale(size));
        if [panel.hot.get(), panel.pressed.get()].contains(&Some(Part::Edge)) {
            canvas.fill(RECT { bottom: look.held_edge(), ..whole }, &[look.accent()]);
        }
        let (case, word) = panel.search.options();
        let round = Round::all(look.scale(ROUND));
        let is_search = panel.page.get() == Page::Search;
        let own = self.review_places();
        let (has_rows, is_aside) = (self.has_rows(), panel.page.get() == Page::Aside);
        let has_files = has_rows && !is_aside;
        let (file, file_row, reviewed) = (self.file_places(), self.file_row(), self.shown_file().filter(|_| has_rows));
        if has_rows {
            // In the row at the top, there is only a line between the list and the file.
            let inset = (own.file.bottom - own.file.top) / 4;
            let low = RECT { top: own.file.top + inset, bottom: own.file.bottom - inset, ..own.file };
            let row = file_row.unwrap_or(low);
            if file_row.is_some() {
                canvas.fill(row, &[mix(theme.bar, theme.editor, 128)]);
                canvas.fill(RECT { top: row.bottom - pixel, ..row }, &[theme.border]);
            }
            let is_held = file_row.is_some() && self.is_on_divider();
            let (wide, edge) = if is_held { (look.held_edge(), look.accent()) } else { (pixel, theme.border) };
            canvas.fill(RECT { right: row.left + wide, ..row }, &[edge]);
        }
        let mut parts = vec![(Part::More, places.more, false), (Part::Close, places.close, false)];
        if is_search {
            parts.extend([(Part::Case, places.case, case), (Part::Word, places.word, word)]);
            parts.push((Part::Arrow, places.arrow, false));
        } else {
            parts.extend([(Part::Asides, own.asides, false), (Part::Back, own.back, false)]);
        }
        if has_rows {
            parts.extend([(Part::Previous, file.previous, false), (Part::Next, file.next, false)]);
            parts.push((Part::Open, file.open, false));
        }
        for (part, area, is_on) in parts {
            if is_on {
                let behind = mix(skin.back[0], skin.back[1], 128);
                canvas.shape(area, round, &[mix(behind, gloss.accent, 90)], 256);
            } else if panel.hot.get() == Some(part) {
                canvas.shape(area, round, &[skin.hover.0], skin.hover.1);
            }
        }
        let lay_badge = |canvas: &mut Canvas, area: RECT, colour: u32| {
            if area.right > area.left {
                canvas.shape(area, Round::all((area.bottom - area.top) / 2), &[colour], 256);
            }
        };
        let quiet = quiet_badge(theme);
        if !is_search {
            lay_badge(&mut canvas, own.count, gloss.accent);
            lay_badge(&mut canvas, own.asides_count, quiet);
        }
        let state = reviewed.as_ref().and_then(|file| file.state).map(look_of);
        if let Some(reviewed) = &reviewed {
            if !reviewed.number.is_empty() {
                lay_badge(&mut canvas, file.count, quiet);
            }
            if let Some((kind, _)) = state {
                let colour = mix(theme.bar, theme.changes[kind], 130);
                canvas.framed(file.state, round, pixel, colour, &[mix(theme.bar, theme.editor, 128)]);
            }
        }
        let has_focus = unsafe { GetFocus() } == panel.search.edit;
        let (commit, (button, can_commit)) = (self.commit_places(), self.commit_button());
        if has_files {
            let writes = unsafe { GetFocus() } == panel.review.edit;
            look.draw_box(&mut canvas, commit.field, writes.then_some(gloss.accent));
            self.lay_button(&mut canvas, Part::Commit, commit.button, can_commit);
        }
        // A button that isn't the main one.
        let lay_quiet = |canvas: &mut Canvas, part: Part, area: RECT| {
            let fill = if panel.hot.get() == Some(part) { hover_colour(&look) } else { theme.bar };
            canvas.framed(area, round, pixel, field_border(theme), &[fill]);
        };
        let ([bring, delete], is_ready) = (self.aside_buttons(), !panel.review.is_busy.get());
        if has_rows && is_aside {
            self.lay_button(&mut canvas, Part::Bring, bring, is_ready);
            lay_quiet(&mut canvas, Part::Delete, delete);
        }
        let strip = self.strip_places().zip(self.strip());
        let colour_of = |is_aside: bool| if is_aside { look.accent() } else { theme.changes[0] };
        if let Some((strip, about)) = &strip {
            let own = colour_of(about.is_aside);
            canvas.fill(strip.row, &[mix(theme.bar, own, 26)]);
            canvas.fill(RECT { top: strip.row.bottom - pixel, ..strip.row }, &[theme.border]);
            canvas.fill(RECT { right: look.scale(STRIP_EDGE), ..strip.row }, &[own]);
            if about.is_main {
                self.lay_button(&mut canvas, Part::Strip, strip.button, true);
            } else {
                lay_quiet(&mut canvas, Part::Strip, strip.button);
            }
            if panel.hot.get() == Some(Part::CloseStrip) {
                canvas.shape(strip.close, round, &[skin.hover.0], skin.hover.1);
            }
        }
        let (row, told, replace) = (self.replace_places(), self.told_places(), self.replace_button());
        let can_replace = panel.replace.is_open() && is_search;
        if is_search {
            look.draw_box(&mut canvas, places.field, has_focus.then_some(gloss.accent));
        }
        if can_replace {
            let writes = unsafe { GetFocus() } == panel.replace.edit;
            look.draw_box(&mut canvas, row.field, writes.then_some(gloss.accent));
            self.lay_button(&mut canvas, Part::Replace, row.button, replace.1);
        }
        if let Some(told) = &told {
            canvas.fill(RECT { bottom: told.row.top + pixel, ..told.row }, &[theme.border]);
            if panel.replace.can_take_back() {
                let fill = if panel.hot.get() == Some(Part::Undo) { hover_colour(&look) } else { theme.bar };
                canvas.framed(told.undo, round, pixel, field_border(theme), &[fill]);
            }
            if panel.hot.get() == Some(Part::Forget) {
                canvas.shape(told.close, round, &[skin.hover.0], skin.hover.1);
            }
        }
        let colour = |is_on: bool| if is_on { theme.text } else { theme.muted };
        let half = look.text_width("ab") / 2 + look.scale(1);
        let middle = (places.word.left + places.word.right) / 2;
        let top = (places.word.top + places.word.bottom + look.text_height()) / 2 - look.scale(1);
        let below = RECT { left: middle - half, top, right: middle + half, bottom: top + pixel };
        if is_search {
            canvas.fill(below, &[colour(word)]);
        }
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(panel.hwnd, &mut paint);
            // In one go, so that the background never shows without the text.
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width.max(1), height.max(1));
            let before = SelectObject(dc, bitmap.into());
            canvas.show(dc);
            let line = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
            if let Some(name) = if is_search { places.name } else { Some(own.name) } {
                write(dc, Self::name_of(panel.page.get()), look.font(), name, theme.text, line);
            }
            if let Some(count) = self.count_of(panel.page.get()) {
                write(dc, &count.to_string(), look.font(), own.count, text_on(gloss.accent), DT_CENTER | line);
            }
            write(dc, icons::MORE, look.icons, places.more, theme.muted, DT_CENTER | line);
            write(dc, icons::CLOSE, look.small_icons, places.close, theme.muted, DT_CENTER | line);
            if own.back.right > own.back.left {
                write(dc, icons::ARROW_LEFT, look.small_icons, own.back, theme.muted, DT_CENTER | line);
            }
            if own.asides.right > own.asides.left {
                let left = own.asides.left + look.scale(WORD_PAD);
                let icon = RECT { left, right: left + look.scale(WORD_ICON), ..own.asides };
                let amber = icons::colour(icons::ASIDE, theme.dark).filter(|_| look.coloured.get());
                write(dc, icons::ASIDE, look.small_icons, icon, amber.unwrap_or(theme.muted), line);
                let words = RECT { left: icon.right, right: own.asides_count.left, ..own.asides };
                // Without room for the words, there is only the icon and the number.
                if words.right - words.left > look.scale(2 * WORD_PAD) {
                    write(dc, ASIDE, look.font(), words, theme.text, line);
                }
                let count = self.asides().len().to_string();
                write(dc, &count, look.font(), own.asides_count, theme.muted, DT_CENTER | line);
            }
            if has_rows && is_aside {
                let (words, colour) = match is_ready {
                    true => (BRING, gloss.on_glass),
                    false => ("One moment…", theme.muted),
                };
                write(dc, words, look.font(), bring, colour, DT_CENTER | line);
                if delete.right - delete.left > look.scale(BUTTON) {
                    write(dc, DELETE, look.font(), delete, theme.text, DT_CENTER | line);
                } else {
                    write(dc, icons::DELETE, look.small_icons, delete, theme.muted, DT_CENTER | line);
                }
            }
            if has_files {
                if file.open.right > file.open.left {
                    write(dc, OPEN_FILE, look.font(), file.open, theme.text, DT_CENTER | line);
                }
                let colour = if can_commit { gloss.on_glass } else { theme.muted };
                write(dc, &button, look.font(), commit.button, colour, DT_CENTER | line);
            }
            if has_rows {
                write(dc, icons::UP, look.small_icons, file.previous, theme.muted, DT_CENTER | line);
                write(dc, icons::DOWN, look.small_icons, file.next, theme.muted, DT_CENTER | line);
            }
            if let Some(reviewed) = &reviewed {
                if let Some((kind, letter)) = state {
                    write(dc, letter, look.font(), file.state, theme.changes[kind], DT_CENTER | line);
                }
                let wide = |text: &str| if text.is_empty() { 0 } else { look.text_width(text) + look.scale(2) };
                let room = file.name.right - file.name.left;
                let left = file.name.left + before_name(wide(&reviewed.before), wide(&reviewed.name), room);
                write(dc, &reviewed.before, look.font(), RECT { right: left, ..file.name }, theme.muted, line);
                let name = RECT { left, ..file.name };
                write(dc, &reviewed.name, look.font(), name, theme.text, line | DT_PATH_ELLIPSIS);
                if file.count.right > file.count.left {
                    write(dc, &reviewed.number, look.font(), file.count, theme.muted, DT_CENTER | line);
                }
            }
            if let Some((strip, about)) = &strip {
                let colour = if about.is_main { gloss.on_glass } else { theme.text };
                let icon = if about.is_aside { icons::ASIDE } else { icons::BRANCH };
                write(dc, icon, look.small_icons, strip.icon, colour_of(about.is_aside), DT_CENTER | line);
                write(dc, &about.text, look.font(), strip.text, theme.text, line);
                write(dc, about.button, look.font(), strip.button, colour, DT_CENTER | line);
                write(dc, icons::CLOSE, look.small_icons, strip.close, theme.muted, DT_CENTER | line);
            }
            if let Some(hint) = self.changes_hint().filter(|_| panel.page.get() == Page::Changes) {
                let room = self.panel_room();
                let area = RECT { left: look.scale(PAD), top: room.top + look.scale(EDGE), ..room };
                write(dc, &hint, look.font(), area, theme.muted, DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            let icon = RECT { right: places.field.left + look.scale(ICON), ..places.field };
            let write = |dc, text: &str, font, area, colour, format| {
                if is_search {
                    write(dc, text, font, area, colour, format);
                }
            };
            let arrow = if can_replace { icons::DOWN } else { icons::RIGHT };
            write(dc, arrow, look.small_icons, places.arrow, theme.muted, DT_CENTER | line);
            if can_replace {
                let icon = RECT { right: row.field.left + look.scale(ICON), ..row.field };
                write(dc, icons::REPLACE, look.small_icons, icon, theme.muted, DT_CENTER | line);
                if let Some(label) = row.label {
                    write(dc, REPLACE, look.font(), label, theme.text, line);
                }
                let colour = if replace.1 { gloss.on_glass } else { theme.muted };
                write(dc, &replace.0, look.font(), row.button, colour, DT_CENTER | line);
            }
            if let Some((own, told)) = told.zip(panel.replace.told()) {
                write(dc, &told.text, look.font(), own.text, theme.text, line);
                write(dc, UNDO, look.font(), own.undo, theme.text, DT_CENTER | line);
                write(dc, icons::CLOSE, look.small_icons, own.close, theme.muted, DT_CENTER | line);
            }
            write(dc, icons::FIND, look.small_icons, icon, theme.muted, DT_CENTER | line);
            write(dc, "Aa", look.font(), places.case, colour(case), DT_CENTER | line);
            write(dc, "ab", look.font(), places.word, colour(word), DT_CENTER | line);
            write(dc, &self.search_summary(), look.font(), places.count, theme.muted, line);
            if let Some(hint) = self.search_hint() {
                let room = self.panel_room();
                let area = RECT { left: look.scale(PAD), top: room.top + look.scale(EDGE), ..room };
                write(dc, &hint, look.font(), area, theme.muted, DT_SINGLELINE | DT_END_ELLIPSIS);
            }
            let _ = BitBlt(screen, 0, 0, width, height, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(panel.hwnd, &paint);
        }
    }
}

/// The room for the icon in the box.
pub(super) const ICON: i32 = 28;

/// Behind a row under the mouse.
pub(super) fn hover_colour(look: &menu::Look) -> u32 {
    hover(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas::contrast;
    use crate::theme::DARK;

    #[test]
    fn the_parts_fit_beside_each_other() {
        for dpi in [96, 120, 144, 192] {
            let scale = |size: i32| size * dpi / 96;
            for width in [320, 400, 460, 580, 700, 2000] {
                let places = places(scale(width), scale(42), 0..scale(30), scale);
                let Places { arrow, field, case, word, count, more, close, .. } = places;
                let row = [arrow, field, case, word, count, more, close];
                assert!(row.windows(2).all(|two| two[0].right <= two[1].left), "{width} at {dpi}: {places:?}");
                assert!(places.name.is_none_or(|name| name.right < places.arrow.left));
                assert_eq!(places.name.is_some(), width >= 460);
                // "10,878 matches in 98 files" is seen where the box doesn't need the room.
                let count = places.count.right - places.count.left;
                assert!(count >= scale(170) || width < 580, "{width} at {dpi}: {count}");
                assert!(places.close.right < scale(width) && places.field.right - places.field.left >= scale(110));

                let own = replace_places(&places, scale(40), scale(width), [scale(46), scale(140)], scale);
                assert_eq!((own.field.left, own.field.right), (places.field.left, places.field.right));
                assert!(own.field.right < own.button.left && own.button.right < scale(width));
                assert!(own.button.right - own.button.left >= scale(120), "{width} at {dpi}");
                assert!(own.label.is_none_or(|label| label.left > 0 && label.right < own.field.left));

                let strip = RECT { right: scale(width), bottom: scale(34), ..Default::default() };
                let strip = strip_places(strip, scale(74), scale);
                let row = [strip.icon, strip.text, strip.button, strip.close];
                assert!(row.windows(2).all(|two| two[0].right <= two[1].left), "{width} at {dpi}");
                assert!(strip.close.right < scale(width) && strip.button.top > 0 && strip.button.bottom < scale(34));
                assert_eq!(own.label.is_some(), width >= 460);
            }
        }
    }

    #[test]
    fn what_was_put_aside_has_its_buttons() {
        for dpi in [96, 120, 144, 192] {
            let scale = |size: i32| size * dpi / 96;
            for width in [320, 400, 460, 580, 700, 2000] {
                let places = places(scale(width), scale(42), 0..scale(30), scale);
                let is_wide = width >= 460;
                let widths = ReviewWidths {
                    name: scale(52),
                    count: Some(scale(20)),
                    asides: Some([if is_wide { scale(60) } else { 0 }, scale(19)]),
                    ..Default::default()
                };
                let own = review_places(&places, widths, 0, scale);
                let row = [own.name, own.count, own.file, own.asides, places.more];
                assert!(row.windows(2).all(|two| two[0].right <= two[1].left), "{width} at {dpi}");
                assert!(own.asides_count.right < own.asides.right && own.back.right == own.back.left);
                // In a low panel, the file is in this row, and not above the list if there is room beside it.
                for list in [120, 200, 250, 400] {
                    let row = review_places(&places, widths, scale(list), scale);
                    let [state, name, least] = [8, 200, 90].map(scale);
                    let words = FileWidths { state, name, least, ..Default::default() };
                    let file = file_places(row.file, words, scale);
                    assert!(file.next.right <= row.asides.left, "{list} of {width} at {dpi}");
                    let has_room = width >= 700 && list <= 250;
                    assert!(row.file.left >= own.file.left && (!has_room || row.file.left == scale(list)));
                    let name = file.name.right - file.name.left;
                    assert!(width < 420 || name >= scale(50), "{list} of {width} at {dpi}: {name}");
                }

                let widths = ReviewWidths { name: scale(62), has_back: true, ..Default::default() };
                let own = review_places(&places, widths, 0, scale);
                assert!(own.back.left > 0 && own.back.right < own.name.left);
                assert_eq!((own.count.right - own.count.left, own.asides.right - own.asides.left), (0, 0));
            }
            for (width, has_words) in [(104, false), (234, true)] {
                let row = RECT { left: scale(8), top: 0, right: scale(8 + width), bottom: scale(28) };
                let [bring, delete] = aside_buttons(row, [scale(66), scale(42)], scale);
                assert!(bring.left == row.left && bring.right < delete.left && delete.right == row.right);
                assert_eq!(delete.right - delete.left > scale(BUTTON), has_words);
            }
        }
    }

    #[test]
    fn a_file_has_its_changes_beside_its_name() {
        for dpi in [96, 120, 144, 192] {
            let scale = |size: i32| size * dpi / 96;
            let wide = |area: RECT| area.right - area.left;
            for (width, name) in [(200, 90), (200, 900), (330, 90), (500, 90), (500, 900), (1500, 260)] {
                let row = RECT { left: scale(210), top: scale(40), right: scale(210 + width), bottom: scale(74) };
                let [state, name_width, least, count, open] = [8, name, 90, 64, 56].map(scale);
                let widths = FileWidths { state, name: name_width, least, count, open: Some(open) };
                let own = file_places(row, widths, scale);
                let parts = [own.state, own.name, own.count, own.previous, own.next, own.open];
                assert!(parts.windows(2).all(|two| two[0].right <= two[1].left), "{width} at {dpi}");
                assert!(own.state.left > row.left && own.open.right < row.right && own.state.top > row.top);
                // The name has room before the others, and the arrows are always there.
                assert!(wide(own.name) >= scale(name.min(90)), "{width} at {dpi}");
                assert_eq!((wide(own.previous), wide(own.next)), (scale(BUTTON), scale(BUTTON)));
                assert_eq!((wide(own.count) > 0, wide(own.open) > 0), (width >= 330, width >= 500), "{width}");
            }
            // Without room for the arrows, they aren't over anything else.
            let row = RECT { right: scale(70), bottom: scale(34), ..Default::default() };
            let own = file_places(row, FileWidths { state: scale(8), name: scale(90), ..Default::default() }, scale);
            assert!(own.next.right <= row.right && wide(own.next) == 0);
            // Without a number, the arrows are right after the name.
            let row = RECT { right: scale(900), bottom: scale(34), ..Default::default() };
            let widths = FileWidths { name: scale(90), ..Default::default() };
            let own = file_places(row, widths, scale);
            assert_eq!((wide(own.count), own.previous.left - own.name.right), (0, scale(EDGE)));
        }
    }

    #[test]
    fn the_new_name_is_always_there() {
        // Both fit, the old one gets less, and both are cut.
        assert_eq!([(60, 50, 110), (300, 50, 200), (50, 300, 200), (300, 300, 200)].map(|(old, new, room)| {
            before_name(old, new, room)
        }), [60, 150, 50, 100]);
    }

    #[test]
    fn a_number_can_be_read() {
        for theme in [&DARK, &LIGHT] {
            assert!(contrast(quiet_badge(theme), theme.muted) >= 4.5, "{}", contrast(quiet_badge(theme), theme.muted));
        }
    }

    #[test]
    fn the_button_to_take_it_back_is_beside_what_was_done() {
        let scale = |size: i32| size * 3 / 2;
        for (told, undo) in [(200, Some(40)), (5000, Some(40)), (5000, None), (0, None)] {
            let own = told_places((900, 300), told, undo, scale);
            assert_eq!((own.row.bottom, own.row.top), (300, 300 - scale(TOLD)));
            assert!(own.text.left == scale(PAD) && own.text.right <= own.undo.left && own.undo.right < own.close.left);
            assert_eq!(own.text.right - own.text.left == told, told < 900);
            assert_eq!(own.undo.right > own.undo.left, undo.is_some());
        }
    }
}
