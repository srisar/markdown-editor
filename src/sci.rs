//! A thin wrapper around the Scintilla editing control.
use std::cell::Cell;
use std::ffi::{CStr, CString};
use std::ops::Range;

use mdcore::history::{self, Step};
use mdcore::languages::Kind;
use mdcore::settings::FoundStyle;
use mdcore::style::{State, Tok, style_line};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, WPARAM};
use windows::Win32::UI::Controls::NMHDR;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Result, w};

pub use crate::sci_consts::*;
use crate::theme::{Theme, bgr};

unsafe extern "C" {
    fn Scintilla_RegisterClasses(instance: *mut core::ffi::c_void) -> i32;
}

type DirectFunction = unsafe extern "C" fn(isize, u32, usize, isize) -> isize;

/// The start of `SCNotification`, as far as this program reads it.
#[repr(C)]
pub struct Notification {
    pub header: NMHDR,
    pub position: isize,
    pub ch: i32,
    pub modifiers: i32,
    pub modification_type: i32,
    pub text: *const u8,
    pub length: isize,
    pub lines_added: isize,
    pub message: i32,
    pub wparam: usize,
    pub lparam: isize,
    pub line: isize,
    pub fold_level_now: i32,
    pub fold_level_prev: i32,
    pub margin: i32,
    pub list_type: i32,
    pub x: i32,
    pub y: i32,
    pub token: i32,
    pub annotation_lines_added: isize,
    pub updated: i32,
}

/// One of several documents that Scintilla can show. It must go back to `Sci::release`.
pub struct Text(isize);

/// What is shown at the end of a line, if that is on.
pub const LINE_END: &str = "↵";
/// The indicators for what was found, and for the one that is selected. Two are between them, see `code_colours`.
const FOUND: usize = INDICATOR_CONTAINER as usize;
const FOUND_MORE: usize = FOUND + 3;
const CURRENT: usize = FOUND + 4;
const CURRENT_TEXT: usize = FOUND + 5;
/// For the other places with a word that is selected.
const SAME: usize = FOUND + 6;

/// The parts of markdown: their colour, and whether they are bold or slanted. All others look like the text.
pub fn markdown_looks(theme: &Theme) -> [(Tok, u32, bool, bool); 11] {
    [
        (Tok::Mark, theme.faint, false, false),
        (Tok::Heading, theme.heading, true, false),
        (Tok::Bold, theme.text, true, false),
        (Tok::Italic, theme.text, false, true),
        (Tok::BoldItalic, theme.text, true, true),
        (Tok::Strike, theme.muted, false, false),
        (Tok::Code, theme.string, false, false),
        (Tok::Link, theme.accent, false, false),
        (Tok::Url, theme.muted, false, false),
        (Tok::Bullet, theme.keyword, true, false),
        (Tok::Html, theme.muted, false, false),
    ]
}

pub struct Sci {
    pub hwnd: HWND,
    function: DirectFunction,
    pointer: isize,
    /// What the text gets its colours for.
    pub kind: Cell<Kind>,
    /// The colour of the line ends, if they are shown.
    faint: Cell<isize>,
}

impl Sci {
    pub fn new(parent: HWND, instance: HINSTANCE) -> Result<Sci> {
        unsafe {
            Scintilla_RegisterClasses(instance.0);
            let style = WS_CHILD | WS_CLIPSIBLINGS | WS_TABSTOP;
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("Scintilla"), w!(""), style, 0, 0, 0, 0,
                Some(parent), None, Some(instance), None,
            )?;
            let ask = |message| SendMessageW(hwnd, message, Some(WPARAM(0)), Some(LPARAM(0))).0;
            let function = std::mem::transmute::<isize, DirectFunction>(ask(SCI_GETDIRECTFUNCTION));
            let pointer = ask(SCI_GETDIRECTPOINTER);
            let sci = Sci { hwnd, function, pointer, kind: Cell::new(Kind::Markdown), faint: Cell::new(0) };
            sci.configure();
            Ok(sci)
        }
    }

    pub fn send(&self, message: u32, wparam: usize, lparam: isize) -> isize {
        unsafe { (self.function)(self.pointer, message, wparam, lparam) }
    }

    /// Sends a message whose second argument is a zero-terminated string.
    pub fn send_str(&self, message: u32, wparam: usize, text: &str) -> isize {
        let text = format!("{text}\0");
        self.send(message, wparam, text.as_ptr() as isize)
    }

    fn configure(&self) {
        self.send(SCI_SETTECHNOLOGY, SC_TECHNOLOGY_DIRECTWRITE as usize, 0);
        self.send(SCI_SETBUFFEREDDRAW, 0, 0);
        self.send(SCI_SETCODEPAGE, SC_CP_UTF8 as usize, 0);
        self.send(SCI_SETMODEVENTMASK, (SC_MOD_INSERTTEXT | SC_MOD_DELETETEXT) as usize, 0);
        self.send(SCI_SETLAYOUTCACHE, SC_CACHE_PAGE as usize, 0);
        self.send(SCI_SETMULTIPLESELECTION, 1, 0);
        self.send(SCI_SETADDITIONALSELECTIONTYPING, 1, 0);
        self.send(SCI_SETMULTIPASTE, SC_MULTIPASTE_EACH as usize, 0);
        self.send(SCI_SETUSETABS, 0, 0);
        self.send(SCI_SETWRAPINDENTMODE, SC_WRAPINDENT_SAME as usize, 0);
        self.send(SCI_SETSCROLLWIDTH, 1, 0);
        self.send(SCI_SETSCROLLWIDTHTRACKING, 1, 0);
        self.send(SCI_SETMARGINTYPEN, 0, SC_MARGIN_NUMBER as isize);
        self.send(SCI_SETMARGINWIDTHN, 1, 0);
        // The program shows its own menu for a right click.
        self.send(SCI_USEPOPUP, 0, 0);
        // Undo puts the caret back where it was, also in a table that was written anew.
        self.send(SCI_SETUNDOSELECTIONHISTORY, SC_UNDO_SELECTION_HISTORY_ENABLED as usize, 0);
        self.send(SCI_AUTOCSETSEPARATOR, '\n' as usize, 0);
        self.send(SCI_AUTOCSETMAXHEIGHT, 8, 0);
        self.send(SCI_SETWHITESPACESIZE, 2, 0);
        self.configure_code();
        self.configure_text();
    }

    /// How the marks on what was found look.
    pub fn set_found_look(&self, theme: &Theme, style: FoundStyle) {
        let dots = unsafe { GetDpiForWindow(self.hwnd) } as isize;
        let set = |mark: usize, style: u32, colour: u32, fill: isize, line: isize| {
            self.send(SCI_INDICSETSTYLE, mark, style as isize);
            self.send(SCI_INDICSETUNDER, mark, 1);
            self.send(SCI_INDICSETFORE, mark, bgr(colour));
            self.send(SCI_INDICSETALPHA, mark, fill);
            self.send(SCI_INDICSETOUTLINEALPHA, mark, line);
            // In hundredths of a pixel, but only whole ones are sharp.
            self.send(SCI_INDICSETSTROKEWIDTH, mark, ((dots + 48) / 96).max(1) * 100);
        };
        let [line, back] = theme.found;
        match style {
            FoundStyle::Outline => {
                set(FOUND, INDIC_STRAIGHTBOX, line, 45, 255);
                set(FOUND_MORE, INDIC_HIDDEN, line, 0, 0);
            }
            FoundStyle::Solid => {
                set(FOUND, INDIC_STRAIGHTBOX, back, 255, 255);
                set(FOUND_MORE, INDIC_TEXTFORE, theme.on_found, 0, 0);
            }
            FoundStyle::Underline => {
                set(FOUND, INDIC_STRAIGHTBOX, line, 45, 45);
                set(FOUND_MORE, INDIC_COMPOSITIONTHICK, line, 255, 255);
            }
        }
        set(CURRENT, INDIC_STRAIGHTBOX, theme.current, 255, 255);
        set(CURRENT_TEXT, INDIC_TEXTFORE, theme.on_found, 0, 0);
        set(SAME, INDIC_STRAIGHTBOX, theme.text, 30, 80);
    }

    /// What Scintilla forgets when it shows another document.
    fn configure_text(&self) {
        for end in [c"\r\n", c"\n", c"\r"] {
            // Which kind it is, is in the status bar.
            self.send_str(SCI_SETREPRESENTATION, end.as_ptr() as usize, LINE_END);
            self.send(SCI_SETREPRESENTATIONAPPEARANCE, end.as_ptr() as usize, SC_REPRESENTATION_COLOUR as isize);
            self.send(SCI_SETREPRESENTATIONCOLOUR, end.as_ptr() as usize, self.faint.get());
        }
    }

    /// Room above and below each line, in pixels.
    pub fn set_line_room(&self, [above, below]: [i32; 2]) {
        self.send(SCI_SETEXTRAASCENT, above as usize, 0);
        self.send(SCI_SETEXTRADESCENT, below as usize, 0);
    }

    pub fn set_look(&self, theme: &Theme, font: &str, size: i32) {
        let default = STYLE_DEFAULT as usize;
        self.send_str(SCI_STYLESETFONT, default, font);
        self.send(SCI_STYLESETSIZE, default, size as isize);
        self.send(SCI_STYLESETFORE, default, bgr(theme.text));
        self.send(SCI_STYLESETBACK, default, bgr(theme.editor));
        self.send(SCI_STYLECLEARALL, 0, 0);
        self.set_colours(theme);
        self.send(SCI_STYLESETFORE, STYLE_LINENUMBER as usize, bgr(theme.faint));
        self.send(SCI_STYLESETBACK, STYLE_LINENUMBER as usize, bgr(theme.editor));
        self.send(SCI_STYLESETFORE, STYLE_INDENTGUIDE as usize, bgr(theme.border));
        self.set_code_marks(theme);
        self.send(SCI_SETCARETFORE, bgr(theme.text) as usize, 0);
        self.send(SCI_SETCARETWIDTH, 2, 0);
        let opaque = |colour| bgr(colour) | 0xFF00_0000;
        self.send(SCI_SETELEMENTCOLOUR, SC_ELEMENT_WHITE_SPACE as usize, opaque(theme.faint));
        self.faint.set(opaque(theme.faint));
        self.configure_text();
        for element in [
            SC_ELEMENT_SELECTION_BACK,
            SC_ELEMENT_SELECTION_ADDITIONAL_BACK,
            SC_ELEMENT_SELECTION_INACTIVE_BACK,
        ] {
            self.send(SCI_SETELEMENTCOLOUR, element as usize, opaque(theme.selection));
        }
        for (element, colour) in [
            (SC_ELEMENT_LIST, theme.text),
            (SC_ELEMENT_LIST_BACK, theme.bar),
            (SC_ELEMENT_LIST_SELECTED, theme.text),
            (SC_ELEMENT_LIST_SELECTED_BACK, theme.pressed),
        ] {
            self.send(SCI_SETELEMENTCOLOUR, element as usize, opaque(colour));
        }
    }

    /// The colours for the kind of text that it is.
    pub fn set_colours(&self, theme: &Theme) {
        self.set_code_colours(theme);
        if self.kind.get() != Kind::Markdown {
            return;
        }
        for (tok, colour, bold, italic) in markdown_looks(theme) {
            self.send(SCI_STYLESETFORE, tok as usize, bgr(colour));
            self.send(SCI_STYLESETBOLD, tok as usize, bold as isize);
            self.send(SCI_STYLESETITALIC, tok as usize, italic as isize);
        }
    }

    pub fn len(&self) -> usize {
        self.send(SCI_GETLENGTH, 0, 0) as usize
    }

    /// The whole text, without copying it. Valid only until the next change.
    pub fn with_text<R>(&self, use_text: impl FnOnce(&str) -> R) -> R {
        let len = self.len();
        let start = self.send(SCI_GETCHARACTERPOINTER, 0, 0) as *const u8;
        let bytes = unsafe { std::slice::from_raw_parts(start, len) };
        // Pasted text could in principle be damaged, so this can't assume valid UTF-8.
        use_text(&String::from_utf8_lossy(bytes))
    }

    /// The document that is shown, which stays there until it is released.
    pub fn text(&self) -> Text {
        let text = self.send(SCI_GETDOCPOINTER, 0, 0);
        self.send(SCI_ADDREFDOCUMENT, 0, text);
        Text(text)
    }

    /// An empty document. What is folded in the one that is shown is lost, so another has to be shown right after.
    pub fn new_text(&self) -> Text {
        Text(self.send(SCI_CREATEDOCUMENT, 0, 0))
    }

    /// Shows a document. Its text, undo history and styles are as they were, but nothing is selected or folded.
    pub fn show(&self, text: &Text) {
        self.send(SCI_AUTOCCANCEL, 0, 0);
        self.send(SCI_SETDOCPOINTER, 0, text.0);
        self.configure_text();
        self.send(SCI_SETSCROLLWIDTH, 1, 0);
    }

    /// Lets go of a document that isn't shown.
    pub fn release(&self, text: Text) {
        self.send(SCI_RELEASEDOCUMENT, 0, text.0);
    }

    /// What is selected, also in several places, to give to `select_again`.
    pub fn selected(&self) -> CString {
        let mut buffer = vec![0u8; self.send(SCI_GETSELECTIONSERIALIZED, 0, 0) as usize + 1];
        self.send(SCI_GETSELECTIONSERIALIZED, 0, buffer.as_mut_ptr() as isize);
        CString::from_vec_with_nul(buffer).unwrap_or_default()
    }

    pub fn select_again(&self, selected: &CStr) {
        self.send(SCI_SETSELECTIONSERIALIZED, 0, selected.as_ptr() as isize);
    }

    /// Replaces the document and forgets the undo history.
    pub fn load(&self, text: &str) {
        self.unfold_all();
        self.send(SCI_SETUNDOCOLLECTION, 0, 0);
        self.send(SCI_CLEARALL, 0, 0);
        self.send(SCI_ALLOCATE, text.len() + 1024, 0);
        self.send(SCI_ADDTEXT, text.len(), text.as_ptr() as isize);
        self.send(SCI_SETUNDOCOLLECTION, 1, 0);
        self.send(SCI_EMPTYUNDOBUFFER, 0, 0);
        self.send(SCI_SETSAVEPOINT, 0, 0);
        self.send(SCI_SETSEL, 0, 0);
    }

    /// The text before all that can be undone, and whether that is what was saved last. The undo history has it, so it
    /// needs no memory of its own.
    pub fn first_text(&self) -> Option<(String, bool)> {
        let mut steps = Vec::new();
        // From the first one, as Scintilla finds the text of the next one fast.
        for action in 0..self.send(SCI_GETUNDOCURRENT, 0, 0).max(0) as usize {
            // Whether more can be added to it is there too.
            let kind = self.send(SCI_GETUNDOACTIONTYPE, action, 0) & 0xFF;
            let at = self.send(SCI_GETUNDOACTIONPOSITION, action, 0) as usize;
            let len = self.send(SCI_GETUNDOACTIONTEXT, action, 0) as usize;
            if kind == SC_ACTION_INSERT {
                steps.push(Step::In { at, len });
            } else if kind == SC_ACTION_REMOVE {
                let mut bytes = vec![0u8; len];
                self.send(SCI_GETUNDOACTIONTEXT, action, bytes.as_mut_ptr() as isize);
                steps.push(Step::Out { at, bytes });
            }
        }
        let start = self.send(SCI_GETCHARACTERPOINTER, 0, 0) as *const u8;
        let now = unsafe { std::slice::from_raw_parts(start, self.len()) };
        let text = String::from_utf8(history::first_text(now, &steps)?).ok()?;
        Some((text, self.send(SCI_GETUNDOSAVEPOINT, 0, 0) == 0))
    }

    pub fn selection(&self) -> Range<usize> {
        self.send(SCI_GETSELECTIONSTART, 0, 0) as usize..self.send(SCI_GETSELECTIONEND, 0, 0) as usize
    }

    pub fn select(&self, range: Range<usize>) {
        let line = self.line_at(range.end);
        if self.send(SCI_GETLINEVISIBLE, line, 0) == 0 {
            // It is in something folded.
            self.send(SCI_ENSUREVISIBLE, line, 0);
        }
        self.send(SCI_SETSEL, range.start, range.end as isize);
    }

    /// Replaces a range as one undo step.
    pub fn replace(&self, range: Range<usize>, text: &str) {
        self.send(SCI_BEGINUNDOACTION, 0, 0);
        self.send(SCI_SETTARGETRANGE, range.start, range.end as isize);
        self.send(SCI_REPLACETARGET, text.len(), text.as_ptr() as isize);
        self.send(SCI_ENDUNDOACTION, 0, 0);
    }

    /// Puts text in or takes it out so that undo treats it as typed: letters go together.
    pub fn type_over(&self, range: Range<usize>, text: &str) {
        if range.is_empty() {
            self.send_str(SCI_INSERTTEXT, range.start, text);
        } else if text.is_empty() {
            self.send(SCI_DELETERANGE, range.start, range.len() as isize);
        } else {
            self.replace(range, text);
        }
    }

    /// The bytes of a line, without its line break.
    pub fn line_range(&self, line: usize) -> Range<usize> {
        self.send(SCI_POSITIONFROMLINE, line, 0) as usize..self.send(SCI_GETLINEENDPOSITION, line, 0) as usize
    }

    pub fn line_at(&self, position: usize) -> usize {
        self.send(SCI_LINEFROMPOSITION, position, 0) as usize
    }

    /// Marks a place as found.
    pub fn mark(&self, range: Range<usize>) {
        self.put_marks(&[FOUND, FOUND_MORE], SCI_INDICATORFILLRANGE, range);
    }

    /// Marks a place that has the word which is selected.
    pub fn mark_same(&self, range: Range<usize>) {
        self.put_marks(&[SAME], SCI_INDICATORFILLRANGE, range);
    }

    /// Marks the one of them that is selected.
    pub fn mark_current(&self, range: Range<usize>) {
        self.unmark(range.clone());
        self.put_marks(&[CURRENT, CURRENT_TEXT], SCI_INDICATORFILLRANGE, range);
    }

    pub fn unmark(&self, range: Range<usize>) {
        self.put_marks(&[FOUND, FOUND_MORE, CURRENT, CURRENT_TEXT, SAME], SCI_INDICATORCLEARRANGE, range);
    }

    fn put_marks(&self, marks: &[usize], message: u32, range: Range<usize>) {
        for mark in marks {
            self.send(SCI_SETINDICATORCURRENT, *mark, 0);
            self.send(message, range.start, range.len() as isize);
        }
    }

    /// Finds text and returns where it is. Searches backwards when `range` is reversed.
    pub fn find(&self, needle: &str, start: usize, end: usize, flags: u32) -> Option<Range<usize>> {
        self.send(SCI_SETSEARCHFLAGS, flags as usize, 0);
        self.send(SCI_SETTARGETRANGE, start, end as isize);
        let found = self.send(SCI_SEARCHINTARGET, needle.len(), needle.as_ptr() as isize);
        (found >= 0).then(|| found as usize..self.send(SCI_GETTARGETEND, 0, 0) as usize)
    }

    /// Copies part of the text. Unlike `with_text`, its cost doesn't depend on the document's size.
    fn slice(&self, range: Range<usize>) -> String {
        let start = self.send(SCI_GETRANGEPOINTER, range.start, range.len() as isize) as *const u8;
        if range.is_empty() || start.is_null() {
            return String::new();
        }
        String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(start, range.len()) }).into_owned()
    }

    pub fn text_in(&self, range: Range<usize>) -> String {
        self.slice(range)
    }

    /// The bytes of a range, and the style of each.
    pub fn styled_text(&self, range: Range<usize>) -> (Vec<u8>, Vec<u8>) {
        #[repr(C)]
        struct TextRange {
            start: isize,
            end: isize,
            text: *mut u8,
        }
        // Two zeros go at the end.
        let mut cells = vec![0u8; range.len() * 2 + 2];
        let mut wanted = TextRange { start: range.start as isize, end: range.end as isize, text: cells.as_mut_ptr() };
        self.send(SCI_GETSTYLEDTEXTFULL, 0, (&raw mut wanted) as isize);
        cells.truncate(range.len() * 2);
        (cells.iter().step_by(2).copied().collect(), cells.iter().skip(1).step_by(2).copied().collect())
    }

    /// Colours the text from where styling last stopped up to `end`. Scintilla asks for it, except for code.
    pub fn style_to(&self, end: usize) {
        if self.kind.get() != Kind::Markdown {
            let start = self.send(SCI_GETENDSTYLED, 0, 0) as usize;
            self.send(SCI_STARTSTYLING, start, 0);
            self.send(SCI_SETSTYLING, end.saturating_sub(start), Tok::Text as isize);
            return;
        }
        let first = self.line_at(self.send(SCI_GETENDSTYLED, 0, 0) as usize);
        let last = self.line_at(end);
        let mut state = match first {
            0 => {
                let head = self.line_range((self.send(SCI_GETLINECOUNT, 0, 0) as usize - 1).min(500)).end;
                if opens_front_matter(&self.slice(0..head)) { State::START } else { State::NORMAL }
            }
            _ => State(self.send(SCI_GETLINESTATE, first - 1, 0) as i32),
        };
        let start = self.line_range(first).start;
        let mut styles: Vec<u8> = Vec::new();
        let mut states = Vec::with_capacity(last - first + 1);
        for line in first..=last {
            let range = self.line_range(line);
            let (runs, next) = style_line(&self.slice(range.clone()), state);
            state = next;
            states.push(state);
            for (len, tok) in runs {
                styles.resize(styles.len() + len, tok as u8);
            }
            let next_start = match self.send(SCI_POSITIONFROMLINE, line + 1, 0) {
                -1 => range.end,
                next => next as usize,
            };
            // Covers the line break, and corrects for text that was not valid UTF-8.
            styles.resize(next_start - start, Tok::Text as u8);
        }
        self.send(SCI_STARTSTYLING, start, 0);
        self.send(SCI_SETSTYLINGEX, styles.len(), styles.as_ptr() as isize);
        for (index, state) in states.into_iter().enumerate() {
            self.send(SCI_SETLINESTATE, first + index, state.0 as isize);
        }
    }
}

/// `---` on the first line is front matter only if something closes it; otherwise it is a rule.
fn opens_front_matter(text: &str) -> bool {
    let mut lines = text.lines().take(500);
    lines.next().is_some_and(|line| line.trim_end() == "---")
        && lines.any(|line| matches!(line.trim_end(), "---" | "..."))
}
