//! Suggests words while something is written, see `mdcore::completion`.
use mdcore::completion::{Letters, Source, suggest};
use mdcore::languages::Look;
use mdcore::web::{Words, words_at};

use super::*;
use crate::suggestions::List;

/// After this many letters, words are suggested without being asked for: in code, and in other text, where most words
/// are short.
const LEAST: [usize; 2] = [2, 3];
/// How far around the caret words are looked for, in bytes on each side. It is done with each letter.
const AROUND: usize = 256 << 10;
/// The colours can be this far behind. If it is more, whether the caret is in a comment isn't worth the time.
const BEHIND: usize = 256 << 10;
/// The sizes of the letters, in points. The list isn't for reading, so it doesn't need very large ones.
const SIZES: std::ops::RangeInclusive<i32> = 8..=16;

#[derive(Default)]
pub(super) struct Completing {
    list: List,
    /// Where the word starts that is being written, and the caret.
    place: Cell<(usize, usize)>,
    /// Whether the user asked for the list.
    is_asked: Cell<bool>,
    /// Where the word starts for which the user closed the list, and how many letters it had. It stays closed for more.
    closed: Cell<Option<(usize, usize)>>,
}

/// What the letters of a word can be in such a text.
pub(super) fn letters_of(kind: Kind) -> Letters {
    Letters { dash: matches!(kind, Kind::Code(language) if language.has_dashes()) }
}

impl App {
    /// Suggests words after a letter was written.
    pub(super) fn suggest_while_writing(&self) {
        let own = &self.completing;
        let is_asked = own.list.is_open() && own.is_asked.get();
        if self.settings.borrow().suggest_words && self.settings.borrow().suggest_from_tabs {
            // With the first letter, so that they are there when they are needed.
            self.words_of_tabs(false);
        }
        if is_asked || self.settings.borrow().suggest_words {
            self.suggest_words(is_asked, is_asked as usize);
        }
    }

    /// Suggests words because the user wants some, in any text.
    pub(super) fn ask_for_words(&self) {
        if !self.can_type() || unsafe { GetFocus() } != self.sci.hwnd {
            return;
        }
        self.sci.send(SCI_AUTOCCANCEL, 0, 0);
        self.suggest_words(true, 0);
        if !self.completing.list.is_open() {
            self.notify("No suggestions");
        }
    }

    /// With `is_asked`, at least that many letters have to be there.
    fn suggest_words(&self, is_asked: bool, least: usize) {
        if !self.show_words(is_asked, least) {
            self.hide_words();
        }
    }

    /// Shows the list if there is something to suggest, and says whether there is.
    fn show_words(&self, is_asked: bool, least: usize) -> bool {
        let (own, sci, kind) = (&self.completing, &self.sci, self.kind());
        let selection = sci.selection();
        let has_other = sci.send(SCI_GETSELECTIONS, 0, 0) != 1 || sci.send(SCI_AUTOCACTIVE, 0, 0) != 0;
        if !selection.is_empty() || has_other {
            return false;
        }
        let caret = selection.start;
        let language = match kind {
            Kind::Code(language) => Some(language),
            _ => None,
        };
        let letters = letters_of(kind);
        let first = caret.saturating_sub(AROUND);
        let before = self.text_around(first..caret);
        let before = letters.whole(&before, first > 0, false);
        let Some(typed) = letters.typed(before) else { return false };
        let least = if is_asked { least } else { LEAST[language.is_none() as usize] };
        let (start, count) = (caret - typed.len(), typed.chars().count());
        if count < least {
            return false;
        }
        let above = &before[..before.len() - typed.len()];
        let words = language.map_or_else(Words::default, |language| words_at(language, above));
        if !is_asked && self.is_quoted(caret, words.is_prose) {
            return false;
        }
        let is_closed = own.closed.get().is_some_and(|(place, letters)| place == start && count > letters);
        if !is_asked && is_closed {
            return false;
        }
        own.closed.set(None);
        let last = (caret + AROUND).min(sci.len());
        let after = self.text_around(caret..last);
        let after = letters.whole(&after, false, last < sci.len());
        if !is_asked && letters.goes_on(after) {
            return false;
        }
        let is_loose = language.is_some_and(Language::ignores_case);
        let has_tabs = self.settings.borrow().suggest_from_tabs;
        let tabs = if has_tabs { self.words_of_tabs(is_asked) } else { Vec::new() };
        let of_tabs = tabs.iter().filter_map(|words| words.get()).flatten().map(|word| (&**word, Source::Tab));
        let known = words.iter().map(|word| (word, Source::Language)).chain(of_tabs);
        let found = suggest(letters, before, after, typed, known, is_loose, words.is_exact);
        if found.is_empty() {
            return false;
        }
        own.place.set((start, caret));
        own.is_asked.set(is_asked);
        let Some(place) = self.place_of_word() else { return false };
        let (name, size) = {
            let settings = self.settings.borrow();
            (settings.editor_font.name.clone(), settings.editor_font.size + settings.zoom)
        };
        let font = (if name.is_empty() { EDITOR_FONT } else { &name }, size.clamp(*SIZES.start(), *SIZES.end()));
        own.list.show(self.hwnd, place, found, count, &self.menu_look(), font).is_ok()
    }

    /// A part of the text, without what is cut off of a letter at its ends.
    fn text_around(&self, range: std::ops::Range<usize>) -> String {
        let is_within = |place: &usize| (self.sci.send(SCI_GETCHARAT, *place, 0) as u8) & 0xC0 == 0x80;
        let start = (range.start..range.end).find(|place| !is_within(place)).unwrap_or(range.end);
        let end = (start..=range.end).rev().find(|place| !is_within(place)).unwrap_or(start);
        self.sci.text_in(start..end)
    }

    /// Whether the caret is where code has something else: in a comment, in quotes, or in the text of a page,
    /// where `is_prose` is what the words around it say.
    fn is_quoted(&self, caret: usize, is_prose: bool) -> bool {
        let Kind::Code(language) = self.kind() else { return false };
        let coloured = self.sci.send(SCI_GETENDSTYLED, 0, 0) as usize;
        if caret == 0 || caret > coloured + BEHIND {
            return false;
        }
        let look = self.sci.look_at(caret - 1);
        let is_page = is_prose || language.lexer == "xml";
        // All words are in quotes there.
        let is_data = language.lexer == "json";
        look == Look::Comment
            || !is_data && matches!(look, Look::Str | Look::Bad)
            || is_page && self.sci.send(SCI_GETSTYLEINDEXAT, caret - 1, 0) == 0
    }

    /// Where the written word is on the screen, if it is in sight.
    fn place_of_word(&self) -> Option<RECT> {
        let (start, caret) = self.completing.place.get();
        let at = |message, place: usize| self.sci.send(message, 0, place as isize) as i32;
        let (left, right) = (at(SCI_POINTXFROMPOSITION, start), at(SCI_POINTXFROMPOSITION, caret));
        let top = at(SCI_POINTYFROMPOSITION, caret);
        let bottom = top + self.sci.send(SCI_TEXTHEIGHT, 0, 0) as i32;
        let mut client = RECT::default();
        let mut area = RECT { left: left.min(right), top, right: right.max(left) + 1, bottom };
        unsafe {
            let _ = GetClientRect(self.sci.hwnd, &mut client);
            if bottom <= 0 || top >= client.bottom || right < 0 || right > client.right {
                return None;
            }
            MapWindowPoints(Some(self.sci.hwnd), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        Some(area)
    }

    pub(super) fn has_words(&self) -> bool {
        self.completing.list.is_open()
    }

    pub(super) fn hide_words(&self) {
        self.completing.list.hide();
    }

    /// The same before another document is shown.
    pub(super) fn leave_words(&self) {
        self.hide_words();
        self.completing.closed.set(None);
    }

    /// Keeps the list with its word after something happened in the text, or hides it.
    pub(super) fn follow_words(&self, has_changed: bool) {
        let own = &self.completing;
        if !own.list.is_open() {
            return;
        }
        let ((start, end), selection) = (own.place.get(), self.sci.selection());
        match selection.end {
            _ if !selection.is_empty() => self.hide_words(),
            caret if caret == end => match self.place_of_word() {
                Some(place) => own.list.follow(place),
                None => self.hide_words(),
            },
            // Some letters were deleted.
            caret if has_changed && (start..end).contains(&caret) => {
                let is_asked = own.is_asked.get();
                self.suggest_words(is_asked, is_asked as usize);
            }
            _ => self.hide_words(),
        }
    }

    /// Handles a key while the list is there. Returns true if it was for the list.
    pub(super) fn key_for_words(&self, key: VIRTUAL_KEY) -> bool {
        let own = &self.completing;
        let is_modifier = matches!(key, VK_SHIFT | VK_CONTROL | VK_MENU | VK_CAPITAL);
        if !own.list.is_open() || is_modifier {
            return false;
        }
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        if down(VK_SHIFT) || down(VK_CONTROL) || down(VK_MENU) {
            // Capital letters are written with one of them.
            return false;
        }
        let step = match key {
            VK_UP => -1,
            VK_DOWN => 1,
            VK_PRIOR => -own.list.page(),
            VK_NEXT => own.list.page(),
            VK_ESCAPE => {
                let (start, end) = own.place.get();
                own.closed.set(Some((start, self.sci.text_in(start..end).chars().count())));
                self.hide_words();
                return true;
            }
            VK_TAB | VK_RETURN => {
                self.take_word(None);
                return true;
            }
            _ => return false,
        };
        own.list.step(step);
        true
    }

    /// Writes the word of a row, or the chosen one.
    pub(super) fn take_word(&self, row: Option<usize>) {
        let own = &self.completing;
        let Some(word) = own.list.word(row) else { return };
        let (start, end) = own.place.get();
        self.hide_words();
        let selection = self.sci.selection();
        // The text can be another one by now, such as after it was read again.
        let is_same = || word.to_lowercase().starts_with(&self.sci.text_in(start..end).to_lowercase());
        if self.can_type() && selection.is_empty() && selection.end == end && is_same() {
            let caret = start + word.len();
            self.change(start..end, &word, caret..caret);
            self.sci.send(SCI_SCROLLCARET, 0, 0);
        }
    }
}
