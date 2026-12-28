//! Being a plain text editor: documents that aren't markdown, tools for any text, and the status bar.
use mdcore::lines;
use windows::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};

use super::*;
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

    /// Whether the document isn't markdown. Then there is no preview, and nothing gets a look of its own.
    pub(super) fn is_plain(&self) -> bool {
        self.sci.plain.get()
    }

    /// Shows the document as plain text or as markdown.
    pub(super) fn set_plain(&self, plain: bool) {
        // Tabs are kept in files that are made with them, such as tables for other programs.
        let has_tabs = plain && self.sci.with_text(|text| text.starts_with('\t') || text.contains("\n\t"));
        self.sci.send(SCI_SETUSETABS, has_tabs as usize, 0);
        if plain == self.is_plain() {
            return;
        }
        if plain {
            self.leave_preview();
        }
        self.sci.set_plain(plain);
        // The toolbar has one row less for plain text.
        self.update_status();
        self.arrange();
        if self.find.focused().is_none() {
            self.focus_document();
        }
        self.text_changed();
    }

    /// Goes by the name of the file, unless the new name says the same as the one before.
    pub(super) fn follow_name(&self, before: Option<&Path>, path: &Path) {
        if before.is_none_or(|before| is_markdown(before) != is_markdown(path)) {
            self.set_plain(!is_markdown(path));
        }
    }

    // ---- Tools

    /// Replaces the selected lines, or all of the text, with what `convert` makes of them.
    fn change_lines(&self, convert: impl FnOnce(&str) -> String) {
        let selection = self.sci.selection();
        let is_all = selection.is_empty();
        let range = if is_all { 0..self.sci.len() } else { self.selected_lines() };
        let before = self.sci.text_in(range.clone());
        let text = convert(&before);
        if text == before {
            return self.notify("Nothing to change");
        }
        let (line, first) = (self.sci.line_at(selection.start), self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0));
        self.sci.replace(range.clone(), &text);
        if is_all {
            let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize - 1;
            let start = self.sci.line_range(line.min(last)).start;
            self.sci.select(start..start);
            self.sci.send(SCI_SETFIRSTVISIBLELINE, first as usize, 0);
        } else {
            self.sci.select(range.start..range.start + text.len());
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
        let end = |question| self.sci.send(question, caret.start, 1) as usize;
        self.sci.select(end(SCI_WORDSTARTPOSITION)..end(SCI_WORDENDPOSITION));
        self.sci.send(message, 0, 0);
        self.sci.select(caret);
    }

    fn go_to_line(&self) {
        let line = self.sci.line_at(self.sci.selection().end) + 1;
        let lines = self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize;
        let answer = go_to::ask(self.hwnd, self.menu_look(), line, lines);
        self.leave_preview();
        self.focus_document();
        match answer {
            Ok(Some((line, column))) => {
                let line = line.min(lines) - 1;
                let place = self.sci.send(SCI_FINDCOLUMN, line, column as isize - 1) as usize;
                self.sci.select(place..place);
                self.sci.send(SCI_SCROLLCARET, 0, 0);
            }
            Ok(None) => {}
            Err(error) => self.notify(&format!("Can't ask for the line: {error}")),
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
            Ok(1) => self.notify("Printed 1 page"),
            Ok(count) => self.notify(&format!("Printed {count} pages")),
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
        viewer::Print { doc, base, fonts, code, is_plain, title: self.name() }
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
        self.is_recoded.set(true);
        self.update_title();
        self.update_status();
    }

    /// Does what is about any text. Returns false for other commands.
    pub(super) fn text_command(&self, command: u16) -> bool {
        // The rest change lines of the source, which must not happen while that is hidden.
        let is_hidden = self.view() == View::Preview;
        match command {
            cmd::MARKDOWN | cmd::PLAIN if !self.shows_guide() => self.set_plain(command == cmd::PLAIN),
            cmd::MODE_MENU | cmd::EOL_MENU | cmd::ENCODING_MENU => {
                let _ = self.show_status_menu(command);
            }
            cmd::DATE if self.can_type() => self.insert_date(),
            encoding if (cmd::ENCODING..cmd::ENCODING + ENCODINGS.len() as u16).contains(&encoding) => {
                if !self.shows_guide() {
                    self.set_encoding(ENCODINGS[(encoding - cmd::ENCODING) as usize].0);
                }
            }
            cmd::GO_TO if !is_hidden => self.go_to_line(),
            cmd::UPPER if !is_hidden => self.change_case(SCI_UPPERCASE),
            cmd::LOWER if !is_hidden => self.change_case(SCI_LOWERCASE),
            cmd::SORT if !is_hidden => self.change_lines(|text| lines::sort(text, false)),
            cmd::SORT_BACK if !is_hidden => self.change_lines(|text| lines::sort(text, true)),
            cmd::UNIQUE if !is_hidden => self.change_lines(lines::unique),
            cmd::NO_EMPTY if !is_hidden => self.change_lines(lines::without_empty),
            cmd::TRIM if !is_hidden => self.change_lines(|text| lines::trim_ends(text, !self.is_plain())),
            cmd::GO_TO..=cmd::DATE | cmd::MARKDOWN | cmd::PLAIN => {}
            _ => return false,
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
        let (plain, enabled) = (self.is_plain(), !self.shows_guide());
        menu.item(cmd::MARKDOWN, "Markdown", enabled, !plain);
        menu.item(cmd::PLAIN, "Plain text", enabled, plain);
    }

    // ---- The status bar

    /// What the status bar says, from left to right.
    pub(super) fn status_parts(&self) -> Vec<Part> {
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
            part(cmd::MODE_MENU, if self.is_plain() { "Plain text" } else { "Markdown" }.into()),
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
        let room = client.right - 2 * look.scale(4);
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
            self.redraw_status();
        }
    }

    /// Shows the menu of a part of the status bar, above it.
    fn show_status_menu(&self, which: u16) -> Result<()> {
        let mut menu = Menu::new()?;
        match which {
            cmd::MODE_MENU => self.add_modes(&mut menu),
            cmd::EOL_MENU => self.add_line_endings(&mut menu),
            _ => {
                for (index, (encoding, name)) in ENCODINGS.iter().enumerate() {
                    let is_now = *encoding == self.encoding.get();
                    menu.item(cmd::ENCODING + index as u16, name, true, is_now);
                }
            }
        }
        let is_it = |place: &(usize, RECT)| self.status.borrow()[place.0].command == which;
        let Some((_, area)) = self.status_places().into_iter().find(is_it) else { return Ok(()) };
        let mut corner = POINT { x: area.left, y: area.top };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut corner);
        }
        self.set_status_hot(Some(which));
        let chosen = menu.show_above(self.hwnd, corner.x, corner.y, &self.menu_look());
        self.set_status_hot(None);
        if let Some(command) = chosen {
            self.command(command);
        }
        Ok(())
    }
}
