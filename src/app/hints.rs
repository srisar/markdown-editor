//! What the light bulb offers: things that fit what is selected, or the place of the caret.
use std::ops::Range;

use mdcore::bulb::{Spot, about, about_word, address_at, corner, short};
use mdcore::insert::link_at;
use mdcore::search::is_word;

use super::searching::find_flags;
use super::*;
use crate::bulb::{self, Bulb};
use crate::find_bar::LIMIT;

/// The timer that lights the bulb.
pub(super) const LIGHT_UP: usize = 6;
/// Nobody wants it to flicker while they move through the text.
const PAUSE: u32 = 350;
/// In longer lines, the bulb doesn't look for quotes and links, in bytes.
const LONG: usize = 64 << 10;
/// What is longer is nothing to look for, in bytes.
const LONGEST: usize = 200;
/// In a longer text, only the first place of a word is offered, not where it is defined.
const QUICK: usize = 1 << 20;
/// How many lines are above the first place of a word.
const FIRST_BELOW: isize = 4;

#[derive(Default)]
pub(super) struct Hints {
    bulb: Bulb,
    /// The selection that was last seen, so that only another one lights the bulb.
    seen: Cell<Option<(usize, usize)>>,
    /// Whether the text was changed since then.
    is_typed: Cell<bool>,
    /// How Find looked for things before it was opened for a whole word.
    before: Cell<Option<(bool, bool)>>,
}

/// What there is at a place.
struct Here {
    selected: Range<usize>,
    /// Whether more than one line is selected.
    has_lines: bool,
    word: Option<String>,
    link: Option<LinkHere>,
    quoted: Option<Range<usize>>,
}

struct LinkHere {
    address: String,
    /// Whether it is written as markdown, so that it can be changed in a window.
    is_markdown: bool,
}

impl App {
    /// The caret may be somewhere else.
    pub(super) fn follow_bulb(&self) {
        let own = &self.hints;
        let place = Some(self.sci_caret());
        let is_typed = own.is_typed.take();
        if own.seen.replace(place) == place {
            return;
        }
        self.hide_bulb();
        // It isn't for what is being written. But lines that were sorted are still selected, for example.
        if !is_typed || !self.sci.selection().is_empty() {
            self.light_bulb_later();
        }
    }

    /// The text was changed.
    pub(super) fn typed_at_bulb(&self) {
        self.hints.is_typed.set(true);
        self.hide_bulb();
    }

    pub(super) fn light_bulb_later(&self) {
        if self.settings.borrow().light_bulb {
            unsafe { SetTimer(Some(self.hwnd), LIGHT_UP, PAUSE, None) };
        }
    }

    pub(super) fn hide_bulb(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), LIGHT_UP);
        }
        self.hints.bulb.hide();
    }

    /// The pause is over.
    pub(super) fn light_bulb(&self) {
        unsafe {
            let _ = KillTimer(Some(self.hwnd), LIGHT_UP);
            if GetFocus() != self.sci.hwnd || !self.settings.borrow().light_bulb || self.has_words() {
                return;
            }
            // While text is being selected with the mouse, more can still follow.
            if GetCapture() == self.sci.hwnd {
                return self.light_bulb_later();
            }
        }
        if self.here().is_some() {
            self.show_bulb();
        }
    }

    fn show_bulb(&self) {
        if self.hints.bulb.light(self.hwnd, self.sci.hwnd, &self.menu_look()).is_ok() {
            self.place_bulb();
        }
    }

    /// Where the bulb belongs, within the editor.
    fn bulb_spot(&self) -> Spot {
        let selected = self.sci.selection();
        let caret = self.sci_caret().1;
        // With whole lines selected, the caret is in the one below them.
        let is_below = !selected.is_empty()
            && caret == selected.end
            && caret == self.sci.line_range(self.sci.line_at(caret)).start;
        let caret = if is_below { self.sci.line_range(self.sci.line_at(caret) - 1).end } else { caret };
        let place = |at: usize| {
            let ask = |question| self.sci.send(question, 0, at as isize) as i32;
            (ask(SCI_POINTXFROMPOSITION), ask(SCI_POINTYFROMPOSITION))
        };
        let (x, top) = place(caret);
        let ends = [place(selected.start), place(selected.end)];
        // A long line can go on in the next row.
        let (left, right) = if ends.iter().all(|(_, y)| *y == top) { (ends[0].0, ends[1].0) } else { (x, x) };
        Spot { left, right, top, bottom: top + self.sci.send(SCI_TEXTHEIGHT, 0, 0) as i32 }
    }

    /// Whether there is no text in a part of the editor.
    fn is_without_text(&self, area: RECT) -> bool {
        let middle = (area.top + area.bottom) / 2;
        [area.left + 1, (area.left + area.right) / 2, area.right - 1].into_iter().all(|x| {
            let at = self.sci.send(SCI_CHARPOSITIONFROMPOINTCLOSE, x as usize, middle as isize);
            at < 0 || (self.sci.send(SCI_GETCHARAT, at as usize, 0) as u8).is_ascii_whitespace()
        })
    }

    /// Keeps the bulb beside the text it is for. This is asked for with every change of what is seen.
    pub(super) fn place_bulb(&self) {
        let bulb = &self.hints.bulb;
        if !bulb.is_lit() {
            return;
        }
        let spot = self.bulb_spot();
        let mut client = RECT::default();
        let _ = unsafe { GetClientRect(self.sci.hwnd, &mut client) };
        if spot.top < 0 || spot.bottom > client.bottom {
            return bulb.place(None);
        }
        let margins: i32 = (0..=4).map(|margin| self.sci.send(SCI_GETMARGINWIDTHN, margin, 0) as i32).sum();
        // It isn't higher than a line, so that it covers no more than one.
        let side = self.scale(bulb::SIDE).min(spot.bottom - spot.top);
        let square = |left, top| RECT { left, top, right: left + side, bottom: top + side };
        let (left, top) = corner(&spot, side, margins..client.right, client.bottom, |left, top| {
            self.is_without_text(square(left, top))
        });
        let mut area = square(left, top);
        unsafe {
            let corners = std::slice::from_raw_parts_mut((&raw mut area).cast(), 2);
            MapWindowPoints(Some(self.sci.hwnd), Some(self.hwnd), corners);
        }
        bulb.place(Some(area));
    }

    /// What can be used at this place, if there is anything.
    fn here(&self) -> Option<Here> {
        let is_seen = !self.is_blank() && !self.shows_guide() && !self.in_preview() && self.view() != View::Preview;
        if !is_seen || self.sci.send(SCI_GETSELECTIONS, 0, 0) != 1 {
            return None;
        }
        let selected = self.sci.selection();
        let line = self.sci.line_range(self.sci.line_at(selected.start));
        let is_short = line.len() <= LONG && selected.end <= line.end;
        let here = Here {
            has_lines: self.sci.line_at(selected.start) < self.last_line(&selected),
            word: self.whole_word(&selected),
            link: is_short.then(|| self.link_here(&line, &selected)).flatten(),
            quoted: is_short.then(|| self.quoted()).flatten(),
            selected,
        };
        let is_text = |range: &Range<usize>| range.len() <= LONG && !self.sci.text_in(range.clone()).trim().is_empty();
        let has_text = here.has_lines || is_text(&here.selected);
        (has_text || here.link.is_some() || here.quoted.is_some()).then_some(here)
    }

    /// The last line that something is selected of.
    fn last_line(&self, selected: &Range<usize>) -> usize {
        let last = self.sci.line_at(selected.end);
        let is_start = !selected.is_empty() && self.sci.line_range(last).start == selected.end;
        last - is_start as usize
    }

    fn whole_word(&self, selected: &Range<usize>) -> Option<String> {
        let is_whole = (1..=LONGEST).contains(&selected.len())
            && self.sci.send(SCI_ISRANGEWORD, selected.start, selected.end as isize) != 0;
        is_whole.then(|| self.sci.text_in(selected.clone())).filter(|word| is_word(word))
    }

    fn link_here(&self, line: &Range<usize>, selected: &Range<usize>) -> Option<LinkHere> {
        let text = self.sci.text_in(line.clone());
        if text.len() != line.len() {
            // Damaged text has other lengths, so that the places wouldn't fit.
            return None;
        }
        let within = selected.start - line.start..selected.end - line.start;
        let written = (!self.is_plain()).then(|| link_at(&text, within.clone())).flatten();
        if let Some(link) = written.filter(|link| !link.address.is_empty()) {
            return Some(LinkHere { address: link.address, is_markdown: true });
        }
        let found = address_at(&text, within)?;
        Some(LinkHere { address: text[found].to_string(), is_markdown: false })
    }

    /// Whether a link leads somewhere from here.
    fn may_open(&self, address: &str) -> bool {
        let base = self.path.borrow().as_deref().and_then(Path::parent).map(Path::to_path_buf);
        match classify(base.as_deref(), address) {
            Target::Web(_) => true,
            Target::Document(path) => path.is_file(),
            // Headings are found in the preview.
            Target::Anchor(_) => self.view() == View::Split,
            Target::Blocked => false,
        }
    }

    /// How many places a word has, and one more than `LIMIT` if there are too many.
    fn count_word(&self, word: &str) -> usize {
        let find = &self.find;
        if !find.stale.get() && find.same.borrow().as_deref() == Some(word) {
            // It has marks. If it is alone, it has none.
            return find.matches.borrow().len().max(1);
        }
        let (mut count, mut at, len) = (0, 0, self.sci.len());
        while count <= LIMIT
            && let Some(found) = self.sci.find(word, at, len, find_flags(true, true))
        {
            at = found.end.max(at + 1);
            count += 1;
        }
        count
    }

    /// Where a word is defined, or else its first place, and which of the two it is.
    fn first_place(&self, word: &str) -> Option<(Range<usize>, bool)> {
        let find = |range: Range<usize>| self.sci.find(word, range.start, range.end, find_flags(true, true));
        let defined = (self.sci.len() <= QUICK).then(|| {
            let place = self.places().into_iter().find(|place| place.name == word)?;
            find(place.at..self.sci.line_range(self.sci.line_at(place.at)).end)
        });
        match defined.flatten() {
            Some(place) => Some((place, true)),
            None => find(0..self.sci.len()).map(|place| (place, false)),
        }
    }

    /// Shows the menu of the bulb.
    pub(super) fn open_bulb(&self, by_key: bool) {
        if by_key && unsafe { GetFocus() } != self.sci.hwnd {
            return;
        }
        let mut here = self.here();
        let mut caret_before = None;
        if here.is_none() && by_key && self.sci.selection().is_empty() {
            // The word at the caret will do.
            let caret = self.sci_caret().1;
            let edge = |question| self.sci.send(question, caret, 1) as usize;
            let word = edge(SCI_WORDSTARTPOSITION)..edge(SCI_WORDENDPOSITION);
            if !word.is_empty() {
                caret_before = Some((caret, word.clone()));
                self.sci.select(word);
                here = self.here();
            }
        }
        let Some(here) = here else {
            return self.notify("Select something first, to see what can be done with it");
        };
        let Ok(mut menu) = self.bulb_menu(&here) else { return };
        self.sci.send(SCI_SCROLLCARET, 0, 0);
        self.show_bulb();
        let bulb = &self.hints.bulb;
        let Some(place) = bulb.on_screen() else { return };
        bulb.set_open(true);
        if by_key {
            // The keyboard starts at the first item.
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_KEYDOWN, WPARAM(VK_DOWN.0 as usize), LPARAM(1));
            }
        }
        // Below the text that it is about.
        let mut line = POINT { x: 0, y: self.bulb_spot().bottom };
        let _ = unsafe { ClientToScreen(self.sci.hwnd, &mut line) };
        let top = place.bottom.max(line.y) + self.scale(2);
        let chosen = menu.show(self.hwnd, place.left, top, &self.menu_look());
        bulb.set_open(false);
        self.hide_bulb();
        match chosen {
            Some(command) => self.command(command),
            None if !by_key => self.light_bulb_later(),
            // Otherwise, the next letter would take the place of the word.
            None => {
                if let Some((caret, word)) = caret_before
                    && self.sci.selection() == word
                {
                    self.sci.select(caret..caret);
                }
            }
        }
    }

    fn bulb_menu(&self, here: &Here) -> Result<Menu> {
        let mut menu = Menu::new()?;
        let (kind, is_selected) = (self.kind(), !here.selected.is_empty());
        let (is_markdown, is_code) = (matches!(kind, Kind::Markdown), matches!(kind, Kind::Code(_)));
        let characters = |range: &Range<usize>| self.sci.send(SCI_COUNTCHARACTERS, range.start, range.end as isize);
        let told = match (&here.link, &here.word, &here.quoted) {
            (Some(link), ..) => short(&link.address),
            (_, Some(word), _) => about_word(word, self.count_word(word), LIMIT),
            (_, _, Some(quoted)) if !is_selected => {
                let count = characters(quoted);
                format!("In quotes: {count} character{}", if count == 1 { "" } else { "s" })
            }
            _ => about(&self.sci.text_in(here.selected.clone()), characters(&here.selected) as usize),
        };
        menu.about(&told);
        if let Some(link) = &here.link {
            menu.separator();
            if self.may_open(&link.address) {
                menu.item(cmd::OPEN_LINK, "Open the link", true, false);
            }
            menu.item(cmd::COPY_LINK, "Copy the address", true, false);
            if link.is_markdown {
                menu.item(cmd::LINK, "Change the link…\tCtrl+K", true, false);
            }
        }
        if let Some(quoted) = &here.quoted {
            menu.separator();
            // All of it may be selected already.
            let is_mark = |range: Range<usize>| {
                let text = self.sci.text_in(range);
                !text.is_empty() && text.chars().all(|c| "\"'`“”‘’".contains(c))
            };
            let is_more = is_mark(quoted.start..here.selected.start) && is_mark(here.selected.end..quoted.end);
            let label = if is_more { "Select the quotes too\tCtrl+'" } else { "Select text in quotes\tCtrl+'" };
            menu.item(cmd::SELECT_QUOTED, label, true, false);
            if !is_more {
                menu.item(cmd::COPY_QUOTED, "Copy text in quotes", true, false);
            }
        }
        if !is_selected {
            return Ok(menu);
        }
        if is_markdown {
            menu.separator();
            if here.has_lines {
                menu.item(cmd::BULLETS, "Bulleted list\tCtrl+Shift+8", true, false);
                menu.item(cmd::NUMBERS, "Numbered list\tCtrl+Shift+7", true, false);
                menu.item(cmd::QUOTE, "Quote\tCtrl+Shift+9", true, false);
            } else {
                menu.item(cmd::BOLD, "Bold\tCtrl+B", true, false);
                menu.item(cmd::ITALIC, "Italic\tCtrl+I", true, false);
                if here.link.is_none() {
                    menu.item(cmd::LINK, "Link…\tCtrl+K", true, false);
                }
            }
        }
        menu.separator();
        if here.has_lines {
            if self.has_comments() {
                menu.item(cmd::COMMENT, "Comment lines\tCtrl+/", true, false);
            }
            menu.item(cmd::SORT, "Sort lines, A to Z", true, false);
            menu.item(cmd::UNIQUE, "Remove duplicate lines", true, false);
        } else {
            if let Some(word) = here.word.as_ref().filter(|_| is_code)
                && let Some((place, is_defined)) = self.first_place(word)
                && let line = self.sci.line_at(place.start)
                && line != self.sci.line_at(here.selected.start)
            {
                let what = if is_defined { "Go to its definition: line" } else { "Go to its first line:" };
                menu.item(cmd::WORD_FIRST, &format!("{what} {}", line + 1), true, false);
            }
            let (find, replace) =
                if here.word.is_some() { (cmd::WORD_FIND, cmd::WORD_REPLACE) } else { (cmd::FIND, cmd::REPLACE) };
            menu.item(find, "Find it in this file\tCtrl+F", true, false);
            if !is_markdown {
                menu.item(replace, "Replace it everywhere…\tCtrl+H", true, false);
            }
            if self.has_folder() {
                menu.item(cmd::SEARCH_FILES, "Find it in all files\tCtrl+Shift+F", true, false);
            }
        }
        self.add_text_tools(&mut menu, true)?;
        Ok(menu)
    }

    /// Does what only the bulb offers. Returns false for other commands.
    pub(super) fn bulb_command(&self, command: u16) -> bool {
        match command {
            cmd::BULB => self.open_bulb(true),
            cmd::WORD_FIND | cmd::WORD_REPLACE => {
                let find = &self.find;
                if self.hints.before.get().is_none() {
                    self.hints.before.set(Some((find.case.get(), find.word.get())));
                }
                find.case.set(true);
                find.word.set(true);
                self.show_find(command == cmd::WORD_REPLACE);
            }
            cmd::WORD_FIRST => {
                let word = self.whole_word(&self.sci.selection());
                if let Some((place, _)) = word.and_then(|word| self.first_place(&word)) {
                    self.sci.select(place.clone());
                    self.scroll_below(place.start, FIRST_BELOW);
                }
            }
            cmd::COPY_QUOTED => {
                if let Some(quoted) = self.quoted() {
                    clipboard::copy(self.hwnd, &self.sci.text_in(quoted));
                }
            }
            cmd::OPEN_LINK | cmd::COPY_LINK => {
                let Some(link) = self.here().and_then(|here| here.link) else { return true };
                if command == cmd::OPEN_LINK {
                    self.follow_link(&link.address);
                } else {
                    clipboard::copy(self.hwnd, &link.address);
                }
            }
            _ => return false,
        }
        true
    }

    /// Find was closed. It looks for things as before, unless the user has changed how.
    pub(super) fn forget_whole_word(&self) {
        let find = &self.find;
        if let Some((case, word)) = self.hints.before.take()
            && find.case.get()
            && find.word.get()
        {
            find.case.set(case);
            find.word.set(word);
        }
    }
}
