//! Turns markdown into a flat list of blocks, which is what the viewer draws.
//!
//! The list is flat (rather than a tree) so the viewer can lay out only the
//! blocks that are on screen. Nesting is kept in `Block::containers`.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::edit::list_marker;
use crate::flow::blank_out;
use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, Options, Parser, Tag, TagEnd,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style(pub u8);

impl Style {
    pub const BOLD: Style = Style(1);
    pub const ITALIC: Style = Style(2);
    pub const STRIKE: Style = Style(4);
    pub const CODE: Style = Style(8);
    pub const SUP: Style = Style(16);
    pub const SUB: Style = Style(32);
    /// Highlighted, as with a marker pen.
    pub const MARK: Style = Style(64);

    pub fn has(self, other: Style) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Style {
    type Output = Style;
    fn bitor(self, other: Style) -> Style {
        Style(self.0 | other.0)
    }
}

/// A run of text that differs from plain body text. `range` is in bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub range: Range<usize>,
    pub style: Style,
    pub link: Option<Arc<str>>,
}

/// An inline image; `at` is the byte offset of its placeholder (`IMAGE_CHAR`).
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub at: usize,
    pub src: String,
    pub alt: String,
}

pub const IMAGE_CHAR: char = '\u{FFFC}';

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rich {
    pub text: String,
    pub spans: Vec<Span>,
    pub images: Vec<Image>,
    /// These cover the text without gaps. In the source, the marks are between them. Text from
    /// HTML blocks has none.
    pub pieces: Vec<Piece>,
}

impl Rich {
    /// Some pieces are a single step however many letters they show. Moves a place inside one of
    /// those to its end, or to its start.
    pub fn snap(&self, offset: usize, forward: bool) -> usize {
        let inside = |piece: &&Piece| !piece.exact && piece.text.start < offset && offset < piece.text.end;
        match self.pieces.iter().find(inside) {
            Some(piece) if forward => piece.text.end,
            Some(piece) => piece.text.start,
            None => offset,
        }
    }
}

/// Which source a part of the text came from, in bytes from the start of the block.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: Range<usize>,
    pub src: Range<usize>,
    /// The same letters. Otherwise it is something like `&amp;`, which counts as one letter.
    pub exact: bool,
}

/// Where a line of code is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeLine {
    /// In bytes from the start of the block.
    pub at: usize,
    /// So many spaces at the start are shown, but not in the source: a tab is partly the indent of
    /// the list that the code is in.
    pub extra: usize,
}

/// A cell of a table.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub rich: Rich,
    /// Everything between the pipes, in bytes from the start of the block.
    pub src: Range<usize>,
    /// The row ends before this cell; `src` is then the end of the row.
    pub missing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Note,
    Tip,
    Important,
    Warning,
    Caution,
}

impl Alert {
    pub fn label(self) -> &'static str {
        match self {
            Alert::Note => "Note",
            Alert::Tip => "Tip",
            Alert::Important => "Important",
            Alert::Warning => "Warning",
            Alert::Caution => "Caution",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Marker {
    Bullet,
    Number(u64),
    Task(bool),
    Footnote(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Container {
    Quote(Option<Alert>),
    /// `marker` is set only on the item's first block.
    Item { marker: Option<Marker> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Paragraph(Rich),
    Heading { level: u8, text: Rich, slug: String },
    /// Long code is split into pieces; `first`/`last` say where the box starts and ends.
    /// `line` is the number of the first line, from 1, and `digits` how many digits the last
    /// number of the whole listing has. `lines` says where the lines are in the source. It is `None`
    /// for code that can't be edited, and empty if the source has no line between the marks.
    Code {
        lang: String,
        text: String,
        first: bool,
        last: bool,
        line: usize,
        digits: usize,
        lines: Option<Vec<CodeLine>>,
    },
    /// The first row is the header.
    Table { align: Vec<Align>, rows: Vec<Vec<Cell>> },
    AlertTitle(Alert),
    Rule,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Bytes of the source this block came from.
    pub src: Range<usize>,
    pub containers: Vec<Container>,
    pub kind: Kind,
    /// Part of a tight list: drawn with little space above.
    pub tight: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub blocks: Vec<Block>,
    pub words: usize,
}

/// A place in the rendered text. `offset` counts UTF-16 units, as DirectWrite does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub block: usize,
    pub run: usize,
    pub offset: usize,
}

/// Lines of code per block, so one huge listing is never laid out in one go.
pub const CODE_CHUNK_LINES: usize = 100;

/// Syntax that can be turned on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    /// Turn web addresses into links.
    pub links: bool,
    /// `H~2~O`
    pub subscript: bool,
    /// `x^2^`
    pub superscript: bool,
    /// `==text==`
    pub highlight: bool,
    /// `> [!NOTE]`
    pub alerts: bool,
    /// Show straight quotes, `--` and `...` as typographic characters.
    pub smart: bool,
}

impl Default for Syntax {
    /// What GitHub shows.
    fn default() -> Self {
        Syntax { links: true, subscript: false, superscript: false, highlight: false, alerts: true, smart: false }
    }
}

/// Parses with the usual syntax.
pub fn parse(source: &str) -> Document {
    parse_with(source, Syntax::default())
}

impl Syntax {
    pub(crate) fn options(self) -> Options {
        let mut options = Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES
            | Options::ENABLE_STRIKETHROUGH
            | Options::ENABLE_TASKLISTS
            | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
            | Options::ENABLE_MATH;
        options.set(Options::ENABLE_SMART_PUNCTUATION, self.smart);
        // All this one does is recognise alerts.
        options.set(Options::ENABLE_GFM, self.alerts);
        options
    }
}

pub fn parse_with(source: &str, syntax: Syntax) -> Document {
    let mut builder = Builder { source, syntax, ..Default::default() };
    for (event, range) in Parser::new_ext(source, syntax.options()).into_offset_iter() {
        builder.event(event, range);
    }
    let words = source
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count();
    Document { blocks: builder.blocks, words }
}

/// The line with the kind of an alert, such as `> [!TIP]`, if a byte is on one: where it ends, and what the
/// next line of the alert starts with. This only looks at the line itself.
pub fn alert_title(source: &str, at: usize) -> Option<(usize, String)> {
    let start = source.get(..at)?.rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let end = source[at..].find(['\n', '\r']).map_or(source.len(), |len| at + len);
    let line = &source[start..end];
    let kind = line.find("[!")?;
    let label = line[kind + 2..].trim_end().strip_suffix(']')?;
    let labels = [Alert::Note, Alert::Tip, Alert::Important, Alert::Warning, Alert::Caution].map(Alert::label);
    let before = line[..kind].trim_end_matches([' ', '\t']).strip_suffix('>')?;
    // However long the mark of a footnote is, its other lines start with four spaces.
    let before = if before.starts_with("[^") { "    ".to_string() } else { blank_out(before) };
    let is_kind = labels.iter().any(|known| known.eq_ignore_ascii_case(label));
    is_kind.then(|| (end, format!("{before}> ")))
}

/// Whether the line below this end of a line has the address of a link, such as `[a]: https://…`, in an alert
/// that shows no text. Right below text, it would be a part of that.
pub(crate) fn has_address_below(source: &str, end: usize) -> bool {
    let below = &source[end..];
    let below = below.strip_prefix("\r\n").or_else(|| below.strip_prefix(['\n', '\r'])).unwrap_or("");
    below.trim_start_matches([' ', '\t', '>']).starts_with('[')
}

/// Whether a block is the title of an alert that shows nothing else.
pub fn is_empty_alert(blocks: &[Block], title: usize) -> bool {
    let is_title = |block: &Block| matches!(block.kind, Kind::AlertTitle(_));
    let Some(block) = blocks.get(title).filter(|block| is_title(block)) else { return false };
    let goes_on = |next: &Block| {
        let is_same = |(one, other): (&Container, &Container)| match other {
            Container::Item { marker } => marker.is_none() && matches!(one, Container::Item { .. }),
            quote => one == quote,
        };
        next.containers.len() >= block.containers.len()
            && block.containers.iter().zip(&next.containers).all(is_same)
            && !(is_title(next) && next.containers.len() == block.containers.len())
    };
    !blocks.get(title + 1).is_some_and(goes_on)
}

/// Takes the place of what is about to be typed. It can't be seen, and markdown knows it as a letter.
const PLACEHOLDER: char = '\u{2060}';

/// Markdown has no empty paragraphs, and takes a `#` or `-` for a heading or a list before anything
/// follows it. If the line with the caret is one of those, returns where a letter would make it
/// what it is about to be.
pub fn open_place(source: &str, caret: usize) -> Option<usize> {
    let start = source.get(..caret)?.rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let end = source[caret..].find(['\n', '\r']).map_or(source.len(), |at| at + caret);
    let line = &source[start..end];
    let (mut at, mut in_item) = (0, false);
    loop {
        let rest = &line[at..];
        let blank = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let rest = &rest[blank..];
        if rest == ">" || (in_item && matches!(rest, "[ ]" | "[x]" | "[X]")) {
            return Some(start + at + blank);
        }
        let note = rest.strip_prefix("[^").and_then(|rest| rest.find("]:")).map(|end| end + 4);
        let len = match list_marker(rest) {
            _ if rest.starts_with('>') => 1,
            Some((_, len)) => len,
            None => note.unwrap_or(0),
        };
        if len == 0 {
            if at > 0 && !in_item && rest.starts_with("[!") && alert_title(source, caret).is_some() {
                // An alert without text gets a line for it.
                return Some(end);
            }
            let hashes = rest.len() - rest.trim_start_matches('#').len();
            let (first, only) = (rest.chars().next(), rest.trim_end());
            let digits = only.len() - only.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            let is_half = match first {
                None => return Some(end),
                Some('#') if hashes <= 6 && only.len() == hashes && rest.len() > hashes => {
                    return Some(end);
                }
                Some('#') => hashes <= 6 && only.len() == hashes,
                Some('+') => only == "+",
                Some(mark @ ('-' | '*' | '_')) => only.trim_start_matches(mark).is_empty() && only != "_" && only != "__",
                _ => (1..=9).contains(&digits) && matches!(&only[digits..], "." | ")"),
            };
            return is_half.then_some(start + at + blank);
        }
        in_item = !rest.starts_with('>');
        at += blank + len;
    }
}

/// As `parse_with`, but shows the line at `open`, from `open_place`, as what it is about to be.
pub fn parse_open(source: &str, syntax: Syntax, open: Option<usize>) -> Document {
    let Some(open) = open.filter(|at| source.is_char_boundary(*at)) else {
        return parse_with(source, syntax);
    };
    let (mut added, mut gap) = (String::new(), String::new());
    if let Some((_, lead)) = alert_title(source, open).filter(|(end, _)| *end == open) {
        let whole = parse_with(source, syntax);
        let line = source[..open].rfind(['\n', '\r']).map_or(0, |at| at + 1)..open;
        let is_here = |block: &Block| matches!(block.kind, Kind::AlertTitle(_)) && line.contains(&block.src.start);
        let title = whole.blocks.iter().rposition(is_here);
        if !title.is_some_and(|title| is_empty_alert(&whole.blocks, title)) {
            return whole;
        }
        added = format!("\n{lead}");
        if has_address_below(source, open) {
            gap = format!("\n{}", lead.trim_end());
        }
    }
    let place = open + added.len();
    added.push(PLACEHOLDER);
    added.push_str(&gap);
    let mut changed = String::with_capacity(source.len() + added.len());
    changed.push_str(&source[..open]);
    changed.push_str(&added);
    changed.push_str(&source[open..]);
    let mut doc = parse_with(&changed, syntax);
    let len = added.len();
    let moved = |at: usize| if at > open { (at - len).max(open) } else { at };
    let mut is_shown = false;
    let mut after_code = false;
    for index in (0..doc.blocks.len()).rev() {
        let is_after_code = index > 0 && matches!(doc.blocks[index - 1].kind, Kind::Code { .. });
        let block = &mut doc.blocks[index];
        if block.src.end <= place {
            break;
        }
        let src = block.src.clone();
        block.src = moved(src.start)..moved(src.end);
        if src.start > place {
            continue;
        }
        let (Kind::Paragraph(rich) | Kind::Heading { text: rich, .. }) = &mut block.kind else {
            break;
        };
        is_shown = rich.without(PLACEHOLDER, |at| moved(at + src.start) - block.src.start);
        after_code = is_after_code;
    }
    // Inside code, for example, an empty line is just that.
    if !is_shown {
        return parse_with(source, syntax);
    }
    // A list goes on after an empty line but not after a letter there, and the code in it with it.
    if after_code {
        let whole = parse_with(source, syntax);
        if has_line_of_code(&whole.blocks, source, open) {
            return whole;
        }
    }
    doc
}

/// Whether the line with a byte of the source is one of code.
fn has_line_of_code(blocks: &[Block], source: &str, byte: usize) -> bool {
    let Some((index, _)) = block_at(blocks, byte) else { return false };
    let Kind::Code { lines: Some(lines), .. } = &blocks[index].kind else { return false };
    let start = source[..byte].rfind(['\n', '\r']).map_or(0, |at| at + 1);
    let end = source[byte..].find(['\n', '\r']).map_or(source.len(), |at| at + byte);
    lines.iter().any(|line| (start..=end).contains(&(blocks[index].src.start + line.at)))
}

impl Rich {
    /// Takes a letter out. `moved` gives the new places in the source.
    fn without(&mut self, letter: char, moved: impl Fn(usize) -> usize) -> bool {
        if self.pieces.is_empty() {
            return false;
        }
        let Some(found) = self.text.find(letter) else {
            return false;
        };
        let len = letter.len_utf8();
        self.text.replace_range(found..found + len, "");
        let shift = |at: usize| {
            if at > found { (at - len).max(found) } else { at }
        };
        for span in &mut self.spans {
            span.range = shift(span.range.start)..shift(span.range.end);
        }
        self.spans.retain(|span| !span.range.is_empty());
        for image in &mut self.images {
            image.at = shift(image.at);
        }
        for piece in &mut self.pieces {
            piece.text = shift(piece.text.start)..shift(piece.text.end);
            piece.src = moved(piece.src.start)..moved(piece.src.end);
        }
        self.pieces.retain(|piece| !piece.text.is_empty());
        true
    }
}

/// The text block being collected.
struct Leaf {
    start: usize,
    end: usize,
    rich: Rich,
    tight: bool,
    /// Where `==`, `^` and `~` are in the text.
    marks: Vec<(usize, char)>,
    /// Where its block starts, if the places of its text are recorded.
    base: Option<usize>,
}

/// Code while it is being read.
struct Code {
    lang: String,
    text: String,
    /// Where each line starts, from the start of the document, if it can be edited.
    lines: Option<Vec<CodeLine>>,
    /// Where the last of the text ended.
    end: usize,
}

impl Code {
    fn new(lang: String, can_edit: bool) -> Code {
        Code { lang, text: String::new(), lines: can_edit.then(Vec::new), end: 0 }
    }

    fn push(&mut self, source: &str, text: &str, range: &Range<usize>) {
        let starts_line = self.text.is_empty() || self.text.ends_with('\n');
        self.text.push_str(text);
        let before = std::mem::replace(&mut self.end, range.end);
        let Some(lines) = &mut self.lines else { return };
        // The parser loses some line breaks in files that use a single carriage return for them.
        let ends_line = text.starts_with('\n') && source.get(before..range.start) == Some("\r");
        let is_next = starts_line || range.start == before || ends_line;
        if source.get(range.clone()) != Some(text) || text.contains('\r') || !is_next {
            if starts_line && range.is_empty() && text.bytes().all(|b| b == b' ') {
                lines.push(CodeLine { at: range.start, extra: text.len() });
            } else {
                self.lines = None;
            }
            return;
        }
        let mut at = range.start;
        // After spaces that aren't in the source, the line has been added already.
        let mut is_new = starts_line;
        for line in text.split_inclusive('\n') {
            if is_new {
                // An empty line can end with two characters too.
                let len = (line == "\n" && source[..at].ends_with('\r')) as usize;
                lines.push(CodeLine { at: at - len, extra: 0 });
            }
            at += line.len();
            is_new = true;
        }
    }
}

#[derive(Default)]
struct Builder<'a> {
    source: &'a str,
    syntax: Syntax,
    blocks: Vec<Block>,
    containers: Vec<Container>,
    /// Next number of each open list, or `None` for bullets.
    lists: Vec<Option<u64>>,
    leaf: Option<Leaf>,
    /// How many times each style bit is currently switched on.
    styles: [u8; 7],
    links: Vec<Arc<str>>,
    /// The open image and how many images are nested in its description.
    image: Option<(Image, usize)>,
    /// The open code or metadata block.
    code: Option<Code>,
    html: Option<String>,
    align: Vec<Align>,
    rows: Vec<Vec<Cell>>,
    /// The open table, row and cell.
    table: Option<Range<usize>>,
    row: Range<usize>,
    cell: Range<usize>,
    /// The source of the event being handled.
    at: Range<usize>,
    slugs: HashMap<String, usize>,
}

impl Builder<'_> {
    fn event(&mut self, event: Event, range: Range<usize>) {
        // A list inside an item, for example, is not part of the item's text.
        let is_inline = match &event {
            Event::Start(tag) => is_inline(tag.to_end()),
            Event::End(tag) => is_inline(*tag),
            Event::Rule | Event::Html(_) => false,
            _ => true,
        };
        if let Some(leaf) = &mut self.leaf
            && is_inline
        {
            leaf.end = leaf.end.max(range.end);
        }
        self.at = range.clone();
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, range),
            Event::Text(text) => {
                if let Some(code) = &mut self.code {
                    code.push(self.source, &text, &range);
                } else {
                    self.open_leaf(&range);
                    self.text(&text, &range);
                }
            }
            Event::Code(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.open_leaf(&range);
                self.toggle(Style::CODE, true);
                self.push(&text);
                self.toggle(Style::CODE, false);
            }
            Event::Html(html) => match &mut self.html {
                Some(buffer) => buffer.push_str(&html),
                None => self.html_tag(&html),
            },
            Event::InlineHtml(html) => {
                self.open_leaf(&range);
                self.html_tag(&html);
            }
            Event::FootnoteReference(label) => {
                self.open_leaf(&range);
                self.toggle(Style::SUP, true);
                self.links.push(format!("#fn-{label}").into());
                self.push(&label);
                self.links.pop();
                self.toggle(Style::SUP, false);
            }
            Event::SoftBreak => self.line_break(" "),
            Event::HardBreak => self.line_break("\n"),
            Event::Rule => {
                self.close_implicit();
                self.emit(range, Kind::Rule, false);
            }
            Event::TaskListMarker(done) => {
                if let Some(Container::Item { marker }) = self.containers.last_mut() {
                    *marker = Some(Marker::Task(done));
                }
            }
        }
    }

    fn start(&mut self, tag: Tag, range: Range<usize>) {
        match tag {
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough => {
                self.open_leaf(&range);
                let style = match tag {
                    Tag::Emphasis => Style::ITALIC,
                    Tag::Strong => Style::BOLD,
                    _ => self.tilde_style(&range),
                };
                return self.toggle(style, true);
            }
            Tag::Link { dest_url, .. } => {
                self.open_leaf(&range);
                return self.links.push(dest_url.as_ref().into());
            }
            Tag::Image { dest_url, .. } => {
                self.open_leaf(&range);
                match &mut self.image {
                    Some((_, depth)) => *depth += 1,
                    None => {
                        let image = Image { at: 0, src: dest_url.to_string(), alt: String::new() };
                        self.image = Some((image, 0));
                    }
                }
                return;
            }
            _ => self.close_implicit(),
        }
        match tag {
            Tag::Paragraph | Tag::Heading { .. } => self.new_leaf(&range, false),
            Tag::TableCell => {
                self.new_leaf(&range, false);
                if let (Some(leaf), Some(table)) = (&mut self.leaf, &self.table) {
                    leaf.base = Some(table.start);
                }
                self.cell = range;
            }
            Tag::BlockQuote(kind) => {
                let alert = kind.map(|kind| match kind {
                    BlockQuoteKind::Note => Alert::Note,
                    BlockQuoteKind::Tip => Alert::Tip,
                    BlockQuoteKind::Important => Alert::Important,
                    BlockQuoteKind::Warning => Alert::Warning,
                    BlockQuoteKind::Caution => Alert::Caution,
                });
                self.containers.push(Container::Quote(alert));
                if let Some(alert) = alert {
                    self.emit(range.start..range.start, Kind::AlertTitle(alert), false);
                }
            }
            Tag::CodeBlock(kind) => {
                self.code = Some(match kind {
                    CodeBlockKind::Fenced(info) => {
                        Code::new(info.split([' ', ',', '{']).next().unwrap_or_default().to_string(), true)
                    }
                    CodeBlockKind::Indented => Code::new(String::new(), false),
                });
            }
            Tag::MetadataBlock(_) => self.code = Some(Code::new("yaml".into(), false)),
            Tag::HtmlBlock => self.html = Some(String::new()),
            Tag::List(first) => self.lists.push(first),
            Tag::Item => {
                let marker = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        *number += 1;
                        Marker::Number(*number - 1)
                    }
                    _ => Marker::Bullet,
                };
                self.containers.push(Container::Item { marker: Some(marker) });
            }
            Tag::FootnoteDefinition(label) => {
                let marker = Some(Marker::Footnote(label.to_string()));
                self.containers.push(Container::Item { marker });
            }
            Tag::Table(align) => {
                self.table = Some(range);
                self.align = align
                    .iter()
                    .map(|align| match align {
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                        Alignment::Left | Alignment::None => Align::Left,
                    })
                    .collect();
            }
            Tag::TableHead | Tag::TableRow => {
                self.rows.push(Vec::new());
                self.row = range;
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Emphasis => self.toggle(Style::ITALIC, false),
            TagEnd::Strong => self.toggle(Style::BOLD, false),
            TagEnd::Strikethrough => self.toggle(self.tilde_style(&range), false),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => match self.image.take() {
                Some((image, depth)) if depth > 0 => self.image = Some((image, depth - 1)),
                Some((image, _)) => self.push_image(image),
                None => {}
            },
            TagEnd::Paragraph => {
                if let Some(leaf) = self.take_leaf() {
                    self.emit_text(range, leaf.rich, leaf.tight);
                }
            }
            TagEnd::Heading(level) => {
                if let Some(leaf) = self.take_leaf() {
                    let slug = self.unique_slug(&leaf.rich.text);
                    let kind = Kind::Heading { level: level as u8, text: leaf.rich, slug };
                    self.emit(range, kind, false);
                }
            }
            TagEnd::CodeBlock | TagEnd::MetadataBlock(_) => {
                if let Some(mut code) = self.code.take() {
                    // The parser doesn't see where code ends in files with only these at the end of lines.
                    let source = self.source.get(range.clone()).unwrap_or_default();
                    if source.contains('\r') && source.replace("\r\n", "").contains('\r') {
                        code.lines = None;
                    }
                    self.emit_code(range, code);
                }
            }
            TagEnd::HtmlBlock => {
                if let Some(html) = self.html.take() {
                    self.html_block(&html, range);
                }
            }
            TagEnd::List(_) => {
                self.lists.pop();
            }
            TagEnd::Item | TagEnd::FootnoteDefinition => {
                self.close_implicit();
                if matches!(self.containers.last(), Some(Container::Item { marker: Some(_) })) {
                    self.emit(range, Kind::Paragraph(Rich::default()), true);
                }
                self.containers.pop();
            }
            TagEnd::BlockQuote(_) => {
                self.close_implicit();
                self.containers.pop();
            }
            TagEnd::TableCell => {
                if let (Some(leaf), Some(row)) = (self.take_leaf(), self.rows.last_mut()) {
                    let start = self.table.as_ref().map_or(0, |table| table.start);
                    let end = self.row.start + self.source[self.row.clone()].trim_end().len();
                    let missing = self.cell.start >= end;
                    let src = if missing { end..end } else { self.cell.clone() };
                    let src = src.start - start..src.end - start;
                    row.push(Cell { rich: leaf.rich, src, missing });
                }
            }
            TagEnd::Table => {
                let align = std::mem::take(&mut self.align);
                let rows = std::mem::take(&mut self.rows);
                self.table = None;
                self.emit(range, Kind::Table { align, rows }, false);
            }
            _ => {}
        }
    }

    fn new_leaf(&mut self, range: &Range<usize>, tight: bool) {
        let rich = Rich::default();
        let base = Some(range.start);
        self.leaf = Some(Leaf { start: range.start, end: range.end, rich, tight, marks: Vec::new(), base });
    }

    /// Text can arrive without a paragraph around it: that is how tight lists look.
    fn open_leaf(&mut self, range: &Range<usize>) {
        if self.leaf.is_none() {
            // The parser leaves out the backslash of an escaped letter.
            let escaped = self.source[..range.start].ends_with('\\');
            self.new_leaf(&(range.start - escaped as usize..range.end), true);
        }
    }

    fn close_implicit(&mut self) {
        if let Some(leaf) = self.take_leaf() {
            self.emit_text(leaf.start..leaf.end, leaf.rich, leaf.tight);
        }
    }

    fn take_leaf(&mut self) -> Option<Leaf> {
        let mut leaf = self.leaf.take()?;
        // HTML tags may be left open; they must not leak into the next block.
        self.styles = [0; 7];
        self.links.clear();
        apply_marks(&mut leaf.rich, &leaf.marks);
        if self.syntax.links {
            link_bare_urls(&mut leaf.rich);
        }
        Some(leaf)
    }

    fn emit_text(&mut self, src: Range<usize>, rich: Rich, tight: bool) {
        let marked = matches!(self.containers.last(), Some(Container::Item { marker: Some(_) }));
        if marked || !rich.text.trim().is_empty() {
            self.emit(src, Kind::Paragraph(rich), tight);
        }
    }

    fn emit(&mut self, src: Range<usize>, kind: Kind, tight: bool) {
        self.blocks.push(Block { src, containers: self.containers.clone(), kind, tight });
        for container in &mut self.containers {
            if let Container::Item { marker } = container {
                *marker = None;
            }
        }
    }

    fn emit_code(&mut self, src: Range<usize>, code: Code) {
        let Code { lang, text, lines: places, .. } = code;
        let text = text.replace("\r\n", "\n");
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let places = places.filter(|places| places.is_empty() || places.len() == text.split('\n').count());
        let mut pieces = Vec::new();
        let (mut start, mut lines) = (0, 0);
        for (at, _) in text.match_indices('\n') {
            lines += 1;
            if lines == CODE_CHUNK_LINES {
                pieces.push(start..at);
                (start, lines) = (at + 1, 0);
            }
        }
        pieces.push(start..text.len());
        // Where a piece sits in the source is estimated from its share of the text if need be.
        let total = text.len().max(1);
        let digits = (text.matches('\n').count() + 1).ilog10() as usize + 1;
        let place = |index: usize, at: usize| match &places {
            Some(places) if index > 0 => places[index * CODE_CHUNK_LINES].at,
            _ => src.start + src.len() * at / total,
        };
        let count = pieces.len();
        for (index, piece) in pieces.into_iter().enumerate() {
            let last = index + 1 == count;
            let start = place(index, piece.start);
            let end = if last { src.end } else { place(index + 1, piece.end) };
            let lines = places.as_ref().map(|places| {
                let own = places.iter().skip(index * CODE_CHUNK_LINES).take(CODE_CHUNK_LINES);
                own.map(|line| CodeLine { at: line.at - start, ..*line }).collect()
            });
            let kind = Kind::Code {
                lang: lang.clone(),
                text: text[piece.clone()].to_string(),
                first: index == 0,
                last,
                line: index * CODE_CHUNK_LINES + 1,
                digits,
                lines,
            };
            self.emit(start..end, kind, false);
        }
    }

    fn toggle(&mut self, style: Style, on: bool) {
        let count = &mut self.styles[style.0.trailing_zeros() as usize];
        *count = if on { count.saturating_add(1) } else { count.saturating_sub(1) };
    }

    /// The parser takes one tilde for two, but only around whole words.
    fn tilde_style(&self, range: &Range<usize>) -> Style {
        let single = !self.source[range.start..].starts_with("~~");
        if single && self.syntax.subscript { Style::SUB } else { Style::STRIKE }
    }

    /// Adds text from the source, where there may be marks that the parser doesn't know.
    fn text(&mut self, text: &str, range: &Range<usize>) {
        // Typographic characters would break a web address.
        let is_smart = matches!(text, "‘" | "’" | "–" | "—" | "…");
        if is_smart && self.syntax.smart && in_address(self.source, range) {
            return self.push(&self.source[range.clone()]);
        }
        if self.image.is_none() && let Some(leaf) = &mut self.leaf {
            let bytes = self.source.as_bytes();
            let mut at = 0;
            while let Some(found) = text[at..].find(['=', '^', '~']) {
                at += found;
                let mark = text.as_bytes()[at];
                let len = text[at..].bytes().take_while(|b| *b == mark).count();
                let (wanted, right) = match mark {
                    b'=' => (self.syntax.highlight, 2),
                    b'^' => (self.syntax.superscript, 1),
                    _ => (self.syntax.subscript, 1),
                };
                // Marks may be split over several pieces of text, so look around in the source.
                let place = range.start + at..range.start + at + len;
                let alone = bytes[..place.start].last().is_none_or(|b| *b != mark && *b != b'\\')
                    && bytes.get(place.end) != Some(&mark);
                if wanted && len == right && alone && !in_address(self.source, &place) {
                    leaf.marks.push((leaf.rich.text.len() + at, mark as char));
                }
                at += len;
            }
        }
        self.push(text);
    }

    fn push(&mut self, text: &str) {
        if let Some((image, _)) = &mut self.image {
            return image.alt.push_str(text);
        }
        let style = (0..7).filter(|&bit| self.styles[bit] > 0).fold(0, |all, bit| all | 1 << bit);
        let link = self.links.last().cloned();
        let Some(Leaf { rich, .. }) = &mut self.leaf else {
            return;
        };
        let start = rich.text.len();
        rich.text.push_str(text);
        self.record(start, text);
        let Some(Leaf { rich, .. }) = &mut self.leaf else {
            return;
        };
        if text.is_empty() || (style == 0 && link.is_none()) {
            return;
        }
        let end = rich.text.len();
        if let Some(last) = rich.spans.last_mut()
            && last.range.end == start
            && last.style.0 == style
            && last.link == link
        {
            last.range.end = end;
        } else {
            rich.spans.push(Span { range: start..end, style: Style(style), link });
        }
    }

    /// The marks of quotes and the spaces at the start of the next line belong to the break.
    fn line_break(&mut self, text: &str) {
        let rest = &self.source[self.at.end..];
        self.at.end += rest.len() - rest.trim_start_matches([' ', '\t', '>']).len();
        self.push(text);
    }

    /// Remembers where the text that starts at `start` came from.
    fn record(&mut self, start: usize, text: &str) {
        let Some(Leaf { rich: Rich { pieces, .. }, base: Some(base), .. }) = &mut self.leaf else {
            return;
        };
        let base = *base;
        let covered = pieces.last().map_or(0, |last| last.src.end + base);
        let mut add = |text: Range<usize>, src: Range<usize>, exact: bool| {
            let (text, src) = (start + text.start..start + text.end, src.start - base..src.end - base);
            // What looked like the mark of a quote after a line break can be text.
            if let Some(last) = pieces.last_mut() {
                last.src.end = last.src.end.min(src.start.max(last.src.start + 1));
            }
            match pieces.last_mut() {
                _ if text.is_empty() || src.is_empty() => {}
                Some(last) if exact && last.exact && last.src.end == src.start => {
                    (last.text.end, last.src.end) = (text.end, src.end);
                }
                _ => pieces.push(Piece { text, src, exact }),
            }
        };
        let source = &self.source[self.at.clone()];
        if source == text {
            let mut from = 0;
            let before = self.at.start.wrapping_sub(1);
            if self.source.as_bytes().get(before) == Some(&b'\\')
                && text.starts_with(|c: char| c.is_ascii_punctuation())
                && covered <= before
            {
                add(0..1, before..self.at.start + 1, false);
                from = 1;
            }
            return add(from..text.len(), self.at.start + from..self.at.end, true);
        }
        // Code and formulas: the same between their marks, except for `\|` in cells and for line breaks.
        let in_cell = self.table.is_some();
        let mark = source.chars().next().filter(|c| matches!(c, '`' | '$'));
        let len = mark.map_or(0, |mark| source.chars().take_while(|c| *c == mark).count());
        let inner = source.get(len..source.len() - len.min(source.len())).unwrap_or_default();
        let spaced = inner.strip_prefix(' ').and_then(|inner| inner.strip_suffix(' '));
        for (inner, skip) in [(inner, len), (spaced.unwrap_or_default(), len + 1)] {
            let parts = if len > 0 { code_parts(inner, in_cell) } else { Vec::new() };
            if !parts.is_empty() && parts.iter().map(|(_, shown, _)| *shown).collect::<String>() == text {
                let mut at = 0;
                for (src, shown, exact) in parts {
                    let from = self.at.start + skip;
                    add(at..at + shown.len(), from + src.start..from + src.end, exact);
                    at += shown.len();
                }
                return;
            }
        }
        add(0..text.len(), self.at.clone(), false);
    }

    fn push_image(&mut self, mut image: Image) {
        if let Some(leaf) = &mut self.leaf {
            image.at = leaf.rich.text.len();
            leaf.rich.images.push(image);
            self.push(IMAGE_CHAR.encode_utf8(&mut [0; 4]));
        }
    }

    fn unique_slug(&mut self, text: &str) -> String {
        let mut slug = String::new();
        for c in text.trim().chars() {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                slug.extend(c.to_lowercase());
            } else if c == ' ' {
                slug.push('-');
            }
        }
        let seen = self.slugs.entry(slug.clone()).or_insert(0);
        *seen += 1;
        if *seen > 1 { format!("{slug}-{}", *seen - 1) } else { slug }
    }

    /// Shows the readable part of an HTML block: its text, images and links.
    fn html_block(&mut self, html: &str, src: Range<usize>) {
        self.new_leaf(&src, false);
        if let Some(leaf) = &mut self.leaf {
            leaf.base = None;
        }
        let mut rest = html;
        while !rest.is_empty() {
            let Some(open) = rest.find('<') else {
                self.html_text(rest);
                break;
            };
            self.html_text(&rest[..open]);
            rest = &rest[open..];
            if rest.starts_with("<!--") {
                rest = rest.find("-->").map_or("", |end| &rest[end + 3..]);
                continue;
            }
            let Some(close) = rest.find('>') else { break };
            let tag = &rest[..=close];
            rest = &rest[close + 1..];
            let name = tag_name(tag);
            if name == "script" || name == "style" {
                let end = format!("</{name}");
                rest = rest.to_ascii_lowercase().find(&end).map_or("", |at| &rest[at..]);
            } else {
                self.html_tag(tag);
            }
        }
        if let Some(mut leaf) = self.take_leaf() {
            trim_end(&mut leaf.rich);
            self.emit_text(src, leaf.rich, false);
        }
    }

    /// Adds text from an HTML block, where runs of white space count as one space.
    fn html_text(&mut self, text: &str) {
        let text = unescape(text);
        for (index, word) in text.split(|c: char| c.is_ascii_whitespace()).enumerate() {
            let at_line_start = match &self.leaf {
                Some(leaf) => leaf.rich.text.is_empty() || leaf.rich.text.ends_with(['\n', ' ']),
                None => true,
            };
            if index > 0 && !at_line_start {
                self.push(" ");
            }
            self.push(word);
        }
    }

    fn html_tag(&mut self, tag: &str) {
        let opening = !tag.starts_with("</");
        let name = tag_name(tag);
        let style = match name.as_str() {
            "b" | "strong" => Style::BOLD,
            "i" | "em" => Style::ITALIC,
            "s" | "del" | "strike" => Style::STRIKE,
            "code" | "kbd" | "samp" | "tt" => Style::CODE,
            "sup" => Style::SUP,
            "sub" => Style::SUB,
            "mark" => Style::MARK,
            "br" => return self.push("\n"),
            "a" => {
                if !opening {
                    self.links.pop();
                } else {
                    // Keep the stack balanced even for `<a name=...>`.
                    let href = attribute(tag, "href").unwrap_or_default();
                    self.links.push(href.as_str().into());
                }
                return;
            }
            "img" => {
                if let Some(src) = attribute(tag, "src") {
                    let alt = attribute(tag, "alt").unwrap_or_default();
                    self.push_image(Image { at: 0, src, alt });
                }
                return;
            }
            "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "li" | "ul" | "ol" | "tr"
            | "table" | "summary" | "details" | "blockquote" | "pre" | "hr" | "center" => {
                if let Some(leaf) = &mut self.leaf {
                    trim_end(&mut leaf.rich);
                    let start = leaf.rich.text.len();
                    leaf.rich.pieces.retain_mut(|piece| {
                        let cut = piece.text.end.saturating_sub(start).min(piece.text.len());
                        piece.text.end -= cut;
                        piece.src.end -= if piece.exact { cut } else { 0 };
                        piece.text.start < start && !piece.text.is_empty()
                    });
                    if start > 0 {
                        leaf.rich.text.push('\n');
                        self.record(start, "\n");
                    }
                }
                return;
            }
            _ => return,
        };
        self.toggle(style, opening);
    }
}

/// The tags of `html_tag`.
const KNOWN_TAGS: [&str; 38] = [
    "b", "strong", "i", "em", "s", "del", "strike", "code", "kbd", "samp", "tt", "sup", "sub", "mark", "br", "a", "img",
    "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "ul", "ol", "tr", "table", "summary", "details", "blockquote",
    "pre", "hr", "center", "td", "th",
];

fn is_inline(tag: TagEnd) -> bool {
    matches!(tag, TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image)
}

/// The parts of a piece of code: where they are, what they show, and whether that is the same.
fn code_parts(code: &str, in_cell: bool) -> Vec<(Range<usize>, &str, bool)> {
    let mut parts = Vec::new();
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        let next = rest.find(|c| matches!(c, '\r' | '\n') || (in_cell && c == '|')).unwrap_or(rest.len());
        let escaped = rest[..next].ends_with('\\') && rest[next..].starts_with('|');
        let plain = next - escaped as usize;
        if plain > 0 {
            parts.push((at..at + plain, &rest[..plain], true));
        }
        at += plain;
        if next < rest.len() {
            let from = &code[at..];
            let (len, shown) = if in_cell {
                (1 + escaped as usize, "|")
            } else {
                let line = from.strip_prefix('\r').unwrap_or(from);
                let line = line.strip_prefix('\n').unwrap_or(line);
                (from.len() - line.trim_start_matches([' ', '\t', '>']).len(), " ")
            };
            parts.push((at..at + len, shown, false));
            at += len;
        }
    }
    parts
}

fn trim_end(rich: &mut Rich) {
    let len = rich.text.trim_end().len();
    rich.text.truncate(len);
    for span in &mut rich.spans {
        span.range.end = span.range.end.min(len);
    }
    rich.spans.retain(|span| span.range.start < span.range.end);
}

/// Whether a tag is one that shows something, or changes how the text after it looks.
pub(crate) fn is_known_tag(tag: &str) -> bool {
    KNOWN_TAGS.contains(&tag_name(tag).as_str())
}

fn tag_name(tag: &str) -> String {
    tag.trim_start_matches(['<', '/'])
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        from = at + name.len();
        let value = tag[from..].trim_start().strip_prefix('=').map(str::trim_start);
        if let (true, Some(value)) = (tag[..at].ends_with(|c: char| c.is_ascii_whitespace()), value) {
            let value = match value.chars().next()? {
                quote @ ('"' | '\'') => value[1..].split(quote).next()?,
                _ => value.split(|c: char| c.is_ascii_whitespace() || c == '>').next()?,
            };
            return Some(unescape(value));
        }
    }
    None
}

fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let entity = rest.find(';').filter(|&end| end <= 10).and_then(|end| {
            let c = match &rest[1..end] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                "copy" => '©',
                "mdash" => '—',
                "ndash" => '–',
                "middot" => '·',
                "bull" => '•',
                name => {
                    let number = name.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)?
                }
            };
            Some((c, end + 1))
        });
        let (c, len) = entity.unwrap_or(('&', 1));
        out.push(c);
        rest = &rest[len..];
    }
    out.push_str(rest);
    out
}

/// Whether a part of the source is in the middle of a web address.
fn in_address(source: &str, part: &Range<usize>) -> bool {
    let next = source[part.end..].chars().next();
    if !next.is_some_and(|c| c.is_alphanumeric() || "/_-=&#%+~@$".contains(c)) {
        return false;
    }
    // Addresses are short, so there is no need to look back through a long line.
    let mut from = part.start.saturating_sub(2000);
    while !source.is_char_boundary(from) {
        from += 1;
    }
    let before = &source[from..part.start];
    let word = before.rsplit(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).next().unwrap_or("");
    word.contains("http://") || word.contains("https://")
}

/// Styles what is between two of the same marks, and removes those.
fn apply_marks(rich: &mut Rich, marks: &[(usize, char)]) {
    let mut pairs = Vec::new();
    for (mark, len, style) in [('=', 2, Style::MARK), ('^', 1, Style::SUP), ('~', 1, Style::SUB)] {
        let mut open = None;
        for &(at, _) in marks.iter().filter(|(_, other)| *other == mark) {
            let blank = |c: Option<char>| c.is_none_or(char::is_whitespace);
            let (before, after) = (&rich.text[..at], &rich.text[at + len..]);
            let closes = open.is_some_and(|start: usize| {
                let inside = &rich.text[start + len..at];
                // Only a highlight may have spaces inside.
                !inside.is_empty()
                    && if len == 2 { !blank(before.chars().next_back()) } else { !inside.contains(char::is_whitespace) }
            });
            if let (Some(start), true) = (open, closes) {
                pairs.push((start, at, len, style));
                open = None;
            } else if !blank(after.chars().next()) && !(mark == '^' && before.ends_with('[')) {
                open = Some(at);
            }
        }
    }
    if pairs.is_empty() {
        return;
    }
    let mut removed: Vec<_> = pairs.iter().flat_map(|(start, end, len, _)| [(*start, *len), (*end, *len)]).collect();
    removed.sort_unstable();
    let mut text = String::with_capacity(rich.text.len());
    let (mut from, mut total) = (0, 0);
    // How much is removed up to and including each mark.
    let mut totals = vec![0];
    for (at, len) in &removed {
        text.push_str(&rich.text[from..*at]);
        from = at + len;
        total += len;
        totals.push(total);
    }
    text.push_str(&rich.text[from..]);
    rich.text = text;
    let moved = |at: usize| at - totals[removed.partition_point(|(mark, _)| *mark < at)];
    for span in &mut rich.spans {
        span.range = moved(span.range.start)..moved(span.range.end);
    }
    rich.spans.retain(|span| !span.range.is_empty());
    for image in &mut rich.images {
        image.at = moved(image.at);
    }
    let mut marks = removed.iter().peekable();
    let pieces = &mut rich.pieces;
    for mut piece in std::mem::take(pieces) {
        while let Some(&(at, len)) = marks.next_if(|(at, _)| *at < piece.text.end) {
            let before = at.saturating_sub(piece.text.start);
            if before > 0 {
                pieces.push(Piece {
                    text: piece.text.start..at,
                    src: piece.src.start..piece.src.start + before,
                    exact: true,
                });
            }
            piece.src.start += before + len;
            piece.text.start = at + len;
        }
        if !piece.text.is_empty() {
            pieces.push(piece);
        }
    }
    for piece in pieces {
        piece.text = moved(piece.text.start)..moved(piece.text.end);
    }
    for wanted in [Style::MARK, Style::SUP, Style::SUB] {
        let parts = pairs.iter().filter(|pair| pair.3 == wanted);
        let parts = parts.map(|(start, end, len, style)| Span {
            range: moved(start + len)..moved(*end),
            style: *style,
            link: None,
        });
        restyle(&mut rich.spans, parts.collect());
    }
}

fn link_bare_urls(rich: &mut Rich) {
    let mut links = Vec::new();
    let mut from = 0;
    while let Some(found) = rich.text[from..].find("http") {
        let start = from + found;
        from = start + 4;
        let rest = &rich.text[start..];
        let Some(scheme) = ["https://", "http://"].iter().find(|s| rest.starts_with(**s)) else {
            continue;
        };
        if rich.text[..start].ends_with(char::is_alphanumeric) {
            continue;
        }
        let stop = |c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | IMAGE_CHAR);
        let mut url = &rest[..rest.find(stop).unwrap_or(rest.len())];
        loop {
            let unmatched = url.ends_with(')') && url.matches(')').count() > url.matches('(').count();
            if !unmatched && !url.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*', '_', '~']) {
                break;
            }
            url = &url[..url.len() - 1];
        }
        if url.len() <= scheme.len() {
            continue;
        }
        let range = start..start + url.len();
        from = range.end;
        let first = rich.spans.partition_point(|span| span.range.end <= range.start);
        let mut inside = rich.spans[first..].iter().take_while(|span| span.range.start < range.end);
        if !inside.any(|span| span.link.is_some() || span.style.has(Style::CODE)) {
            links.push(Span { range, style: Style::default(), link: Some(url.into()) });
        }
    }
    restyle(&mut rich.spans, links);
}

/// Adds a style or a link to parts of the text, keeping whatever else is already there. The
/// parts, like the spans, are in order and don't overlap.
fn restyle(spans: &mut Vec<Span>, parts: Vec<Span>) {
    if parts.is_empty() {
        return;
    }
    let mut out = Vec::with_capacity(spans.len() + 2 * parts.len());
    let mut old = std::mem::take(spans).into_iter();
    let mut next = old.next();
    for part in parts {
        let mut at = part.range.start;
        while let Some(mut span) = next.take() {
            if span.range.start >= part.range.end {
                next = Some(span);
                break;
            }
            if span.range.start < at {
                let before = span.range.start..span.range.end.min(at);
                out.push(Span { range: before, ..span.clone() });
                if span.range.end <= at {
                    next = old.next();
                    continue;
                }
                span.range.start = at;
            }
            if at < span.range.start {
                out.push(Span { range: at..span.range.start, ..part.clone() });
            }
            at = span.range.end.min(part.range.end);
            out.push(Span {
                range: span.range.start..at,
                style: span.style | part.style,
                link: part.link.clone().or_else(|| span.link.clone()),
            });
            if at < span.range.end {
                span.range.start = at;
                next = Some(span);
                break;
            }
            next = old.next();
        }
        if at < part.range.end {
            out.push(Span { range: at..part.range.end, ..part });
        }
    }
    out.extend(next);
    out.extend(old);
    *spans = out;
}

/// How many blocks at the start and at the end are unchanged between two versions.
pub fn unchanged(old: &[Block], new: &[Block]) -> (usize, usize) {
    let same = |(a, b): &(&Block, &Block)| {
        a.tight == b.tight && a.containers == b.containers && a.kind == b.kind
    };
    let prefix = old.iter().zip(new).take_while(same).count();
    let suffix = old[prefix..].iter().rev().zip(new[prefix..].iter().rev()).take_while(same).count();
    (prefix, suffix)
}

/// The block showing source byte `byte`, and how far through it (0..=1) that byte is.
pub fn block_at(blocks: &[Block], byte: usize) -> Option<(usize, f32)> {
    if blocks.is_empty() {
        return None;
    }
    let index = blocks.partition_point(|block| block.src.start <= byte).saturating_sub(1);
    let src = &blocks[index].src;
    let through = byte.saturating_sub(src.start) as f32 / src.len().max(1) as f32;
    Some((index, through.min(1.0)))
}

/// The rendered text of a block, one entry per run (a table has one run per cell).
pub fn runs(block: &Block) -> Vec<&str> {
    match &block.kind {
        Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => vec![&rich.text],
        Kind::Code { text, .. } => vec![text],
        Kind::Table { rows, .. } => rows.iter().flatten().map(|cell| cell.rich.text.as_str()).collect(),
        Kind::AlertTitle(alert) => vec![alert.label()],
        Kind::Rule => vec![],
    }
}

/// The text between two positions, as it should land on the clipboard.
pub fn copy_text(blocks: &[Block], from: Pos, to: Pos) -> String {
    let mut out = String::new();
    let mut previous: Option<&Block> = None;
    for (index, block) in blocks.iter().enumerate().take(to.block + 1).skip(from.block) {
        let runs = runs(block);
        let columns = match &block.kind {
            Kind::Table { align, .. } => align.len().max(1),
            _ => 1,
        };
        let first = if index == from.block { from.run } else { 0 };
        let last = if index == to.block { to.run + 1 } else { runs.len() };
        for (run, text) in runs.iter().enumerate().take(last).skip(first) {
            if run > first {
                out.push(if run % columns == 0 { '\n' } else { '\t' });
            } else if let Some(previous) = previous {
                let joined = matches!(block.kind, Kind::Code { first: false, .. });
                out.push_str(if joined || (previous.tight && block.tight) { "\n" } else { "\n\n" });
            }
            let at = |pos: Pos, default| {
                if (index, run) == (pos.block, pos.run) { byte_offset(text, pos.offset) } else { default }
            };
            let (start, end) = (at(from, 0), at(to, text.len()));
            out.extend(text[start..end.max(start)].chars().filter(|&c| c != IMAGE_CHAR));
        }
        if !runs.is_empty() {
            previous = Some(block);
        }
    }
    out
}

/// Converts a UTF-16 offset to a byte offset.
pub fn byte_offset(text: &str, utf16: usize) -> usize {
    let mut units = 0;
    for (at, c) in text.char_indices() {
        if units >= utf16 {
            return at;
        }
        units += c.len_utf16();
    }
    text.len()
}
