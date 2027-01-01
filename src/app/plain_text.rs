//! Being a text editor: documents that are plain text or code, tools for any text, and the status bar.
use std::ops::{Range, RangeInclusive};

use mdcore::languages::{Kind, LANGUAGES, Language, Look, kind_by_name, kind_of, search_words};
use mdcore::{lines, quotes};
use mdcore::outline::{self, Place};
use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};

use super::*;
use crate::go_to::{Answer, Question};
use crate::picker::{self, List, Picked};
use crate::{go_to, printing};
use mdcore::model::parse_with;

const ENCODINGS: [(Encoding, &str); 5] = [
    (Encoding::Utf8, "UTF-8"),
    (Encoding::Utf8Bom, "UTF-8 with BOM"),
    (Encoding::Utf16Le, "UTF-16 LE"),
    (Encoding::Utf16Be, "UTF-16 BE"),
    (Encoding::Windows1252, "Windows-1252"),
];

/// Between the text of a part of the status bar and its edges.
const PART_PAD: i32 = 8;

/// How much code is coloured and searched for the names in it, in bytes.
const COLOURED: usize = 1 << 20;
const SEARCHED: usize = 32 << 20;
/// How many lines above and below the caret can belong to a text in quotes.
const FAR: usize = 1000;
/// And how much text that can be, in bytes. It is looked at whenever the caret rests.
const MUCH: usize = 256 << 10;
/// A longer line isn't an empty one.
const BLANK: usize = 1000;
/// How many lines are above what was gone to.
const ABOVE: isize = 2;

/// Something the status bar says.
#[derive(PartialEq)]
pub(super) struct Part {
    text: String,
    /// What a click on it does, or 0.
    command: u16,
    /// Whether it is left out where there is no room for everything.
    is_extra: bool,
}

impl App {
    // ---- What kind of document it is

    pub(super) fn kind(&self) -> Kind {
        self.sci.kind.get()
    }

    /// Whether the document isn't markdown, but plain text or code. Then there is no preview.
    pub(super) fn is_plain(&self) -> bool {
        self.kind() != Kind::Markdown
    }

    /// Shows the document as markdown, as plain text or as code in a language.
    pub(super) fn set_kind(&self, kind: Kind) {
        self.set_indent(kind);
        if kind == self.kind() {
            return;
        }
        let was_plain = self.is_plain();
        if kind != Kind::Markdown {
            self.leave_preview();
        }
        self.sci.set_kind(kind, self.theme.get());
        // The icon on its tab.
        self.tab_bar.redraw();
        self.size_margins();
        self.show_brackets();
        self.map_changed();
        if was_plain && self.is_plain() {
            return self.update_status();
        }
        // The preview comes or goes.
        self.update_status();
        self.arrange();
        // What it finds would be out of sight.
        if self.view() == View::Preview && self.find.is_open() {
            self.hide_find();
        }
        if self.find.focused().is_none() {
            self.focus_document();
        }
        self.text_changed();
    }

    /// Goes by the name of the file, unless the new name says the same as the one before.
    pub(super) fn follow_name(&self, before: Option<&Path>, path: &Path) {
        if matches!(self.kind(), Kind::Code(_)) && kind_by_name(path).is_none() {
            // Such as a copy with another ending. It is still the same code.
            return;
        }
        let (old, new) = self.sci.with_text(|text| (before.map(|path| kind_of(path, text)), kind_of(path, text)));
        if old != Some(new) {
            self.set_kind(new);
        }
    }

    /// Shows the list of what the document can be, at its name in the status bar.
    fn choose_kind(&self) {
        let mut names = vec!["Markdown".to_string(), "Plain text".to_string()];
        let mut words = vec!["Markdown md".to_string(), "Plain text txt".to_string()];
        let mut kinds = vec![Kind::Markdown, Kind::Plain];
        for language in LANGUAGES {
            names.push(language.name.to_string());
            words.push(search_words(language));
            kinds.push(Kind::Code(language));
        }
        let chosen = kinds.iter().position(|kind| *kind == self.kind());
        let Some(area) = self.status_place(cmd::MODE_MENU) else { return };
        let icons = kinds.iter().map(|kind| icons::of_kind(*kind)).collect();
        let fonts = Vec::new();
        let title = "languages".into();
        let list = List { title, names, icons, fonts, sample: "", words, typed: None, can_search: true };
        self.set_status_hot(Some(cmd::MODE_MENU));
        let picked = picker::pick(self.hwnd, area, &self.menu_look(), &list, chosen);
        self.set_status_hot(None);
        self.focus_document();
        match picked {
            Ok(Some(Picked::Item(index))) => self.set_kind(kinds[index]),
            Ok(_) => {}
            Err(error) => self.notify(&format!("Can't show the languages: {error}")),
        }
    }

    // ---- Tools

    /// Replaces the selected lines, or all of the text, with what `convert` makes of them. That also gets the line
    /// after them.
    fn change_lines(&self, convert: impl FnOnce(&str, &str) -> String) {
        let selection = self.sci.selection();
        let is_all = selection.is_empty();
        let mut range = if is_all { 0..self.sci.len() } else { self.selected_lines() };
        let mut next = String::new();
        let below = self.sci.line_at(range.end) + 1;
        if below < self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize {
            // What ends the last line goes with it.
            let below = self.sci.line_range(below);
            range.end = below.start;
            next = self.sci.text_in(below);
        }
        let before = self.sci.text_in(range.clone());
        let text = convert(&before, &next);
        if text == before {
            return self.notify("Nothing to change");
        }
        let (line, top) = (self.sci.line_at(selection.start), self.top_line());
        self.sci.replace(range.clone(), &text);
        if is_all {
            let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
            let start = self.sci.line_range(line.min(last)).start;
            self.sci.select(start..start);
            self.show_at_top(top);
        } else {
            let shown = text.strip_suffix('\n').unwrap_or(&text);
            let shown = shown.strip_suffix('\r').unwrap_or(shown);
            self.sci.select(range.start..range.start + shown.len());
        }
        self.sci.send(SCI_CHOOSECARETX, 0, 0);
    }

    /// Changes the case of the selection, or of the word with the caret.
    fn change_case(&self, message: u32) {
        let caret = self.sci.selection();
        if !caret.is_empty() {
            self.sci.send(message, 0, 0);
            return;
        }
        let edge = |question| self.sci.send(question, caret.start, 1) as usize;
        let (start, end) = (edge(SCI_WORDSTARTPOSITION), edge(SCI_WORDENDPOSITION));
        // The other case can have more or fewer bytes, so the place of the caret is counted in characters.
        let characters = self.sci.send(SCI_COUNTCHARACTERS, start, caret.start as isize);
        let after = self.sci.len() - end;
        self.sci.select(start..end);
        self.sci.send(message, 0, 0);
        let end = self.sci.len() - after;
        let place = self.sci.send(SCI_POSITIONRELATIVE, start, characters) as usize;
        let place = if (start..=end).contains(&place) { place } else { end };
        self.sci.select(place..place);
    }

    /// The headings, or the functions and classes of code.
    pub(super) fn places(&self) -> Vec<Place> {
        match self.kind() {
            Kind::Plain => Vec::new(),
            Kind::Markdown => {
                // Quotes are easier to type as they are.
                let syntax = Syntax { smart: false, ..self.settings.borrow().syntax };
                self.sci.with_text(|text| outline::headings(text, syntax))
            }
            Kind::Code(language) => {
                // What is in a comment is left out, but nobody waits for the colours of a very long file.
                let known = self.sci.send(SCI_GETENDSTYLED, 0, 0) as usize;
                let coloured = self.sci.len().min(COLOURED.max(known));
                self.sci.colour_to(coloured);
                let text = self.sci.text_in(0..self.sci.len().min(SEARCHED));
                outline::code(language, &text, |at| at >= coloured || !self.sci.is_quoted(at))
            }
        }
    }

    fn ask_where(&self) {
        let shows_lines = self.view() != View::Preview;
        let places = self.places();
        if !shows_lines && places.is_empty() {
            return self.notify("There are no headings to go to");
        }
        let lines = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize;
        // The last one that starts in the line of the caret, or above it.
        let shown = if shows_lines { self.sci_caret().1 } else { self.viewer.first_shown() };
        let line = self.sci.line_at(shown.min(self.sci.len()));
        let current = places.partition_point(|place| place.at <= self.sci.line_range(line).end).saturating_sub(1);
        let cue = match self.kind() {
            _ if places.is_empty() => "Line, or line:column",
            Kind::Markdown if shows_lines => "Heading, or line",
            Kind::Markdown => "Heading",
            _ => "Name, or line",
        };
        let numbers = places.iter().map(|place| self.sci.line_at(place.at) + 1).collect();
        let question = Question { lines: shows_lines.then_some(lines), places, numbers, current, cue };
        // At what was clicked. The keys open it at the button if there is one.
        let from_status = self.status_hot.get() == Some(cmd::GO_TO) || self.toolbar.place_of(cmd::GO_TO).is_none();
        let place = self.status_place(cmd::GO_TO).filter(|_| from_status);
        if place.is_some() {
            self.set_status_hot(Some(cmd::GO_TO));
        }
        let place = place.unwrap_or_else(|| self.toolbar_place(cmd::GO_TO));
        self.asks_line.set(!from_status);
        self.update_status();
        let text = || (self.sci.send(SCI_GETDOCPOINTER, 0, 0), self.sci.len());
        let before = text();
        let answer = go_to::ask(self.hwnd, place, &self.menu_look(), &question);
        if !unsafe { IsWindow(Some(self.hwnd)) }.as_bool() {
            // Windows is shutting down, for example.
            return;
        }
        self.asks_line.set(false);
        self.set_status_hot(None);
        self.update_status();
        match answer {
            Ok(Some(Answer::Line(line, column))) => {
                self.leave_preview();
                self.focus_document();
                let line = line.min(lines) - 1;
                let place = self.sci.send(SCI_FINDCOLUMN, line, column as isize - 1) as usize;
                self.sci.select(place..place);
                self.sci.send(SCI_SCROLLCARET, 0, 0);
            }
            // Another program can have changed the file meanwhile, or opened another one.
            Ok(Some(Answer::Place(index))) if text() == before => {
                let at = question.places[index].at;
                self.leave_preview();
                self.sci.select(at..at);
                if shows_lines {
                    self.scroll_below(at, ABOVE);
                } else {
                    self.wait_for_preview();
                    self.viewer.show_source(at, 0.0);
                }
                self.focus_document();
            }
            Ok(_) => {}
            Err(error) => self.notify(&format!("Can't ask where to go: {error}")),
        }
    }

    /// The time and the date, written as Windows does.
    fn insert_date(&self) {
        let (mut time, mut date) = ([0u16; 80], [0u16; 80]);
        unsafe {
            GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut time));
            GetDateFormatEx(None, DATE_SHORTDATE, None, None, Some(&mut date), None);
        }
        let read = |units: &[u16]| {
            let end = units.iter().position(|unit| *unit == 0).unwrap_or(0);
            String::from_utf16_lossy(&units[..end])
        };
        let text = format!("{} {}", read(&time), read(&date));
        if self.in_preview() {
            return self.insert_in_preview(&text);
        }
        let selection = self.sci.selection();
        let end = selection.start + text.len();
        self.change(selection, &text, end..end);
    }

    // ---- Printing

    /// Prints the document: markdown as the preview shows it, and plain text in the font of the editor.
    pub(super) fn print(&self) {
        let printer = match printing::choose(self.hwnd) {
            Ok(Some(printer)) => printer,
            Ok(None) => return,
            Err(error) => return self.notify(&format!("Can't show the printers: {error}")),
        };
        self.notify("Printing…");
        unsafe {
            let _ = UpdateWindow(self.hwnd);
        }
        match printing::print(&printer, self.to_print()) {
            Ok(None) => self.notify(""),
            Ok(Some(1)) => self.notify("Printed 1 page"),
            Ok(Some(count)) => self.notify(&format!("Printed {count} pages")),
            Err(error) => {
                self.notify("");
                self.ask(&format!("Can't print {}.\n\n{error}", self.name()), MB_ICONERROR);
            }
        }
    }

    fn to_print(&self) -> viewer::Print {
        let settings = self.settings.borrow();
        let is_plain = self.is_plain();
        let mut fonts = viewer_fonts(&settings, self.mono);
        let mut code = code_look(&settings);
        // On paper, nothing can be scrolled.
        code.wrap = true;
        let doc = self.sci.with_text(|text| match is_plain {
            true => printing::plain_document(text),
            false => parse_with(text, settings.syntax),
        });
        if is_plain {
            let Font { name, size } = &settings.editor_font;
            fonts.code = HSTRING::from(if name.is_empty() { EDITOR_FONT } else { name });
            fonts.code_size = (*size as f32 * 96.0 / 72.0).round();
            code = viewer::CodeLook { numbers: settings.line_numbers, wrap: true, indent: settings.indent };
        }
        let base = self.path.borrow().as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let title = if self.shows_guide() { "Stryk Help".into() } else { self.name() };
        viewer::Print { doc, base, fonts, code, is_plain, title }
    }

    fn set_encoding(&self, encoding: Encoding) {
        if encoding == self.encoding.get() {
            return;
        }
        let is_lossy = self.sci.with_text(|text| text::encode(text, encoding).1 != encoding);
        if is_lossy {
            return self.notify("That encoding can't hold every letter of this text");
        }
        self.encoding.set(encoding);
        self.set_no_file(false);
        self.update_title();
        self.update_status();
    }

    /// Does what is about any text. Returns false for other commands.
    pub(super) fn text_command(&self, command: u16) -> bool {
        // The tools change the source, which must not happen without seeing it.
        let can_change = self.can_type() && !self.in_preview();
        match command {
            cmd::MARKDOWN if !self.shows_guide() => self.set_kind(Kind::Markdown),
            cmd::PLAIN if !self.shows_guide() => self.set_kind(Kind::Plain),
            cmd::MODE_MENU if !self.shows_guide() => self.choose_kind(),
            cmd::EOL_MENU | cmd::ENCODING_MENU => {
                let _ = self.show_status_menu(command);
            }
            cmd::DATE if self.can_type() => self.insert_date(),
            encoding if (cmd::ENCODING..cmd::ENCODING + ENCODINGS.len() as u16).contains(&encoding) => {
                if !self.shows_guide() {
                    self.set_encoding(ENCODINGS[(encoding - cmd::ENCODING) as usize].0);
                }
            }
            cmd::COMMENT..=cmd::UNFOLD_ALL => self.source_command(command),
            cmd::NEXT_CHANGE | cmd::PREVIOUS_CHANGE => {
                self.go_to_change(command == cmd::NEXT_CHANGE);
            }
            cmd::TRUST_GIT => self.trust_git(),
            cmd::SHOW_CHANGES => self.show_changes(),
            cmd::ASIDES if self.aside_count() > 0 => self.show_asides(),
            cmd::BRANCHES => self.ask_for_branches(),
            cmd::SUGGEST => self.ask_for_words(),
            cmd::SELECT_QUOTED => self.select_quoted(),
            cmd::GO_TO if !self.is_blank() => self.ask_where(),
            cmd::UPPER if can_change => self.change_case(SCI_UPPERCASE),
            cmd::LOWER if can_change => self.change_case(SCI_LOWERCASE),
            cmd::SORT if can_change => self.change_lines(|text, _| lines::sort(text, false)),
            cmd::SORT_BACK if can_change => self.change_lines(|text, _| lines::sort(text, true)),
            cmd::UNIQUE if can_change => self.change_lines(|text, _| lines::unique(text)),
            cmd::NO_EMPTY if can_change => self.change_lines(|text, _| lines::without_empty(text)),
            cmd::TRIM if can_change => {
                self.change_lines(|text, next| lines::trim_ends(text, next, !self.is_plain()));
            }
            cmd::GO_TO..=cmd::DATE | cmd::MARKDOWN | cmd::PLAIN | cmd::MODE_MENU => {}
            _ => return self.bulb_command(command),
        }
        true
    }

    /// Everything that changes text into something else, for the Edit menu and the right-click menu.
    pub(super) fn add_text_tools(&self, menu: &mut Menu, enabled: bool) -> Result<()> {
        let mut tools = Menu::new()?;
        tools.item(cmd::UPPER, "UPPER CASE\tCtrl+Shift+U", enabled, false);
        tools.item(cmd::LOWER, "lower case\tCtrl+U", enabled, false);
        tools.separator();
        tools.item(cmd::SORT, "Sort lines, A to Z", enabled, false);
        tools.item(cmd::SORT_BACK, "Sort lines, Z to A", enabled, false);
        tools.item(cmd::UNIQUE, "Remove duplicate lines", enabled, false);
        tools.item(cmd::NO_EMPTY, "Remove empty lines", enabled, false);
        tools.item(cmd::TRIM, "Remove spaces at the ends of lines", enabled, false);
        menu.submenu(icons::TEXT_TOOLS, "Change text", tools, enabled);
        Ok(())
    }

    pub(super) fn add_line_endings(&self, menu: &mut Menu) {
        let mode = self.sci.send(SCI_GETEOLMODE, 0, 0) as u32;
        let enabled = self.view() != View::Preview && !self.shows_guide();
        menu.item(cmd::EOL_CRLF, "Windows (CRLF)", enabled, mode == SC_EOL_CRLF);
        menu.item(cmd::EOL_LF, "Linux and macOS (LF)", enabled, mode == SC_EOL_LF);
    }

    pub(super) fn add_modes(&self, menu: &mut Menu) {
        let (kind, enabled) = (self.kind(), !self.shows_guide());
        menu.item(cmd::MARKDOWN, "Markdown", enabled, kind == Kind::Markdown);
        menu.item(cmd::PLAIN, "Plain text", enabled, kind == Kind::Plain);
        menu.item(cmd::MODE_MENU, "Language…", enabled, matches!(kind, Kind::Code(_)));
    }

    // ---- Text in quotes

    /// The text in the quotation marks around the caret, or what is around that if it is selected already.
    pub(super) fn quoted(&self) -> Option<Range<usize>> {
        if self.is_blank() || self.shows_guide() || self.in_preview() || self.view() == View::Preview {
            return None;
        }
        let selected = self.sci.selection();
        let lines = self.sci.line_at(selected.start)..=self.sci.line_at(selected.end);
        let look = |lines: &RangeInclusive<usize>, language: Option<&Language>| {
            let range = self.sci.line_range(*lines.start()).start..self.sci.line_range(*lines.end()).end;
            let text = self.sci.text_in(range.clone());
            // Damaged text has other lengths, so that the places wouldn't fit.
            let within = selected.start - range.start..selected.end - range.start;
            let has_lone = language.is_some_and(Language::has_lone_quotes);
            let is_whole = text.len() == range.len();
            let found = is_whole.then(|| quotes::around(&text, within, language.is_some(), has_lone));
            found.flatten().map(|found| found.start + range.start..found.end + range.start)
        };
        match self.kind() {
            // The colours tell whether a line starts within quotes.
            Kind::Code(language) => {
                // These colour whole lines like that.
                let is_plain = matches!(language.lexer, "diff" | "yaml" | "latex");
                let goes_on = |line: usize| {
                    let start = self.sci.line_range(line).start;
                    !is_plain && start > 0 && self.sci.look_at(start - 1) == Look::Str
                };
                look(&self.more_lines(lines, goes_on), Some(language))
            }
            // What people write is wrapped at any place, but most of it is within a line.
            _ => look(&lines, None).or_else(|| {
                let is_empty = |line: usize| {
                    let range = self.sci.line_range(line);
                    range.len() < BLANK && self.sci.text_in(range).trim().is_empty()
                };
                look(&self.more_lines(lines.clone(), |line| !is_empty(line - 1) && !is_empty(line)), None)
            }),
        }
    }

    /// Whether a menu can offer to select what is in quotes. Looking for that takes too long in very long lines.
    pub(super) fn may_be_quoted(&self) -> bool {
        let selected = self.sci.selection();
        let line = |at| self.sci.line_range(self.sci.line_at(at));
        line(selected.end).end - line(selected.start).start > MUCH || self.quoted().is_some()
    }

    /// Adds the lines above and below that belong together: `goes_on` says whether a line goes on from the one above.
    fn more_lines(&self, lines: RangeInclusive<usize>, goes_on: impl Fn(usize) -> bool) -> RangeInclusive<usize> {
        let count = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize;
        let (first, last) = lines.into_inner();
        let left = Cell::new(MUCH);
        // Whether there is still room for a line.
        let fits = |line: usize| {
            let rest = left.get().checked_sub(self.sci.line_range(line).len());
            left.set(rest.unwrap_or(0));
            rest.is_some()
        };
        let above = (1..=first).rev().take(FAR).take_while(|line| fits(line - 1) && goes_on(*line)).count();
        let below = (last + 1..count).take(FAR).take_while(|line| fits(*line) && goes_on(*line)).count();
        first - above..=last + below
    }

    fn select_quoted(&self) {
        if let Some(range) = self.quoted() {
            self.sci.select(range);
        }
    }

    // ---- The status bar

    /// What the status bar says, from left to right.
    pub(super) fn status_parts(&self) -> Vec<Part> {
        if self.is_blank() {
            return Vec::new();
        }
        let part = |command, text: String| Part { text, command, is_extra: false };
        let selection = self.sci.selection();
        let caret = self.sci.send(SCI_GETCURRENTPOS, 0, 0) as usize;
        let line = self.sci.line_at(caret) + 1;
        let column = self.sci.send(SCI_GETCOLUMN, caret, 0) + 1;
        let words = self.words.get();
        let plural = if words == 1 { "" } else { "s" };
        let eol = ["CRLF", "CR", "LF"][self.sci.send(SCI_GETEOLMODE, 0, 0) as usize % 3];
        let encoding = ENCODINGS.iter().find(|encoding| encoding.0 == self.encoding.get());
        let mut parts = Vec::new();
        if !selection.is_empty() {
            let count = self.sci.send(SCI_COUNTCHARACTERS, selection.start, selection.end as isize);
            parts.push(Part { is_extra: true, ..part(0, format!("{count} selected")) });
        }
        parts.extend([
            part(cmd::GO_TO, format!("Ln {line}, Col {column}")),
            Part { is_extra: true, ..part(0, format!("{words} word{plural}")) },
            Part { is_extra: true, ..part(cmd::ZOOM_RESET, format!("{}%", (self.zoom_factor() * 100.0) as i32)) },
            part(cmd::MODE_MENU, self.kind().name().into()),
            part(cmd::EOL_MENU, eol.into()),
            part(cmd::ENCODING_MENU, encoding.map_or("", |encoding| encoding.1).into()),
        ]);
        parts
    }

    /// The parts of the status bar that are shown, and where: their number and their area.
    pub(super) fn status_places(&self) -> Vec<(usize, RECT)> {
        let (client, look, parts) = (self.client(), self.menu_look(), self.status.borrow());
        let widths: Vec<i32> =
            parts.iter().map(|part| look.text_width(&part.text) + 2 * look.scale(PART_PAD)).collect();
        let room = client.right - 2 * look.scale(4) - self.end_of_openers();
        let mut shown: Vec<usize> = (0..parts.len()).collect();
        while shown.iter().map(|index| widths[*index]).sum::<i32>() > room
            && let Some(extra) = shown.iter().position(|index| parts[*index].is_extra)
        {
            shown.remove(extra);
        }
        let mut right = client.right - look.scale(4);
        let place = |index: usize| {
            let left = right - widths[index];
            let top = client.bottom - look.scale(STATUS) + look.scale(1).max(1);
            let area = RECT { left, top, right, bottom: client.bottom };
            right = left;
            (index, area)
        };
        shown.into_iter().rev().map(place).collect()
    }

    /// The command of the part of the status bar at a place.
    pub(super) fn status_at(&self, x: i32, y: i32) -> Option<u16> {
        if y < self.client().bottom - self.scale(STATUS) {
            return None;
        }
        let is_here = |area: &RECT| (area.left..area.right).contains(&x) && y >= area.top;
        if let Some(command) = self.opener_at(x) {
            return Some(command);
        }
        if let Some((_, command, _)) = self.branch_parts().into_iter().find(|(_, _, area)| is_here(area)) {
            return Some(command);
        }
        let (index, _) = self.status_places().into_iter().find(|(_, area)| is_here(area))?;
        let command = self.status.borrow()[index].command;
        // In the guide, there is nothing to change.
        let is_there = command != 0 && !(self.shows_guide() && command != cmd::ZOOM_RESET);
        (is_there && !(command == cmd::GO_TO && self.view() == View::Preview)).then_some(command)
    }

    pub(super) fn draw_status(&self, dc: HDC, write: impl Fn(&str, RECT, u32, DRAW_TEXT_FORMAT)) {
        let theme = self.theme.get();
        let places = self.status_places();
        for (index, area) in places {
            let part = &self.status.borrow()[index];
            let is_hot = part.command != 0 && self.status_hot.get() == Some(part.command);
            if is_hot {
                unsafe {
                    let brush = CreateSolidBrush(COLORREF(bgr(theme.hover) as u32));
                    FillRect(dc, &area, brush);
                    let _ = DeleteObject(brush.into());
                }
            }
            write(&part.text, area, if is_hot { theme.text } else { theme.muted }, DT_CENTER);
        }
    }

    pub(super) fn set_status_hot(&self, command: Option<u16>) {
        if self.status_hot.replace(command) != command {
            self.set_opener_hot(command);
            self.redraw_status();
        }
    }

    /// Where the part of the status bar with a command is on the screen.
    fn status_place(&self, command: u16) -> Option<RECT> {
        let is_it = |place: &(usize, RECT)| self.status.borrow()[place.0].command == command;
        let (_, mut area) = self.status_places().into_iter().find(is_it)?;
        unsafe {
            MapWindowPoints(Some(self.hwnd), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        Some(area)
    }

    /// Shows the menu of a part of the status bar, above it.
    fn show_status_menu(&self, which: u16) -> Result<()> {
        let mut menu = Menu::new()?;
        match which {
            cmd::EOL_MENU => self.add_line_endings(&mut menu),
            _ => {
                for (index, (encoding, name)) in ENCODINGS.iter().enumerate() {
                    let is_now = *encoding == self.encoding.get();
                    menu.item(cmd::ENCODING + index as u16, name, true, is_now);
                }
            }
        }
        let Some(area) = self.status_place(which) else { return Ok(()) };
        self.set_status_hot(Some(which));
        let chosen = menu.show_above(self.hwnd, area.left, area.top, &self.menu_look());
        self.set_status_hot(None);
        if let Some(command) = chosen {
            self.command(command);
        }
        Ok(())
    }
}
