//! Turns markdown into a flat list of blocks, which is what the viewer draws.
//!
//! The list is flat (rather than a tree) so the viewer can lay out only the
//! blocks that are on screen. Nesting is kept in `Block::containers`.
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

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
    Code { lang: String, text: String, first: bool, last: bool },
    /// The first row is the header.
    Table { align: Vec<Align>, rows: Vec<Vec<Rich>> },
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

pub fn parse(source: &str) -> Document {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_MATH
        | Options::ENABLE_GFM;
    let mut builder = Builder::default();
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        builder.event(event, range);
    }
    let words = source
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .count();
    Document { blocks: builder.blocks, words }
}

/// The text block being collected.
struct Leaf {
    start: usize,
    end: usize,
    rich: Rich,
    tight: bool,
}

#[derive(Default)]
struct Builder {
    blocks: Vec<Block>,
    containers: Vec<Container>,
    /// Next number of each open list, or `None` for bullets.
    lists: Vec<Option<u64>>,
    leaf: Option<Leaf>,
    /// How many times each style bit is currently switched on.
    styles: [u8; 6],
    links: Vec<Arc<str>>,
    /// The open image and how many images are nested in its description.
    image: Option<(Image, usize)>,
    /// Collected text and language of an open code or metadata block.
    code: Option<(String, String)>,
    html: Option<String>,
    align: Vec<Align>,
    rows: Vec<Vec<Rich>>,
    slugs: HashMap<String, usize>,
}

impl Builder {
    fn event(&mut self, event: Event, range: Range<usize>) {
        if let Some(leaf) = &mut self.leaf {
            leaf.end = leaf.end.max(range.end);
        }
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag, range),
            Event::Text(text) => {
                if let Some((_, code)) = &mut self.code {
                    code.push_str(&text);
                } else {
                    self.open_leaf(&range);
                    self.push(&text);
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
            Event::SoftBreak => self.push(" "),
            Event::HardBreak => self.push("\n"),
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
            Tag::Emphasis => return self.toggle(Style::ITALIC, true),
            Tag::Strong => return self.toggle(Style::BOLD, true),
            Tag::Strikethrough => return self.toggle(Style::STRIKE, true),
            Tag::Superscript => return self.toggle(Style::SUP, true),
            Tag::Subscript => return self.toggle(Style::SUB, true),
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
            Tag::Paragraph | Tag::Heading { .. } | Tag::TableCell => self.new_leaf(&range, false),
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
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => {
                        info.split([' ', ',', '{']).next().unwrap_or_default().to_string()
                    }
                    CodeBlockKind::Indented => String::new(),
                };
                self.code = Some((lang, String::new()));
            }
            Tag::MetadataBlock(_) => self.code = Some(("yaml".into(), String::new())),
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
                self.align = align
                    .iter()
                    .map(|align| match align {
                        Alignment::Center => Align::Center,
                        Alignment::Right => Align::Right,
                        Alignment::Left | Alignment::None => Align::Left,
                    })
                    .collect();
            }
            Tag::TableHead | Tag::TableRow => self.rows.push(Vec::new()),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd, range: Range<usize>) {
        match tag {
            TagEnd::Emphasis => self.toggle(Style::ITALIC, false),
            TagEnd::Strong => self.toggle(Style::BOLD, false),
            TagEnd::Strikethrough => self.toggle(Style::STRIKE, false),
            TagEnd::Superscript => self.toggle(Style::SUP, false),
            TagEnd::Subscript => self.toggle(Style::SUB, false),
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
                if let Some((lang, text)) = self.code.take() {
                    self.emit_code(range, lang, &text);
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
                    row.push(leaf.rich);
                }
            }
            TagEnd::Table => {
                let align = std::mem::take(&mut self.align);
                let rows = std::mem::take(&mut self.rows);
                self.emit(range, Kind::Table { align, rows }, false);
            }
            _ => {}
        }
    }

    fn new_leaf(&mut self, range: &Range<usize>, tight: bool) {
        let rich = Rich::default();
        self.leaf = Some(Leaf { start: range.start, end: range.end, rich, tight });
    }

    /// Text can arrive without a paragraph around it: that is how tight lists look.
    fn open_leaf(&mut self, range: &Range<usize>) {
        if self.leaf.is_none() {
            self.new_leaf(range, true);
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
        self.styles = [0; 6];
        self.links.clear();
        link_bare_urls(&mut leaf.rich);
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

    fn emit_code(&mut self, src: Range<usize>, lang: String, text: &str) {
        let text = text.replace("\r\n", "\n");
        let text = text.strip_suffix('\n').unwrap_or(&text);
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
        // Where a piece sits in the source is estimated from its share of the text.
        let total = text.len().max(1);
        let place = |at: usize| src.start + src.len() * at / total;
        let count = pieces.len();
        for (index, piece) in pieces.into_iter().enumerate() {
            let last = index + 1 == count;
            let end = if last { src.end } else { place(piece.end) };
            let kind = Kind::Code {
                lang: lang.clone(),
                text: text[piece.clone()].to_string(),
                first: index == 0,
                last,
            };
            self.emit(place(piece.start)..end, kind, false);
        }
    }

    fn toggle(&mut self, style: Style, on: bool) {
        let count = &mut self.styles[style.0.trailing_zeros() as usize];
        *count = if on { count.saturating_add(1) } else { count.saturating_sub(1) };
    }

    fn push(&mut self, text: &str) {
        if let Some((image, _)) = &mut self.image {
            return image.alt.push_str(text);
        }
        let style = (0..6).filter(|&bit| self.styles[bit] > 0).fold(0, |all, bit| all | 1 << bit);
        let link = self.links.last();
        let Some(Leaf { rich, .. }) = &mut self.leaf else { return };
        let start = rich.text.len();
        rich.text.push_str(text);
        if text.is_empty() || (style == 0 && link.is_none()) {
            return;
        }
        let end = rich.text.len();
        if let Some(last) = rich.spans.last_mut()
            && last.range.end == start
            && last.style.0 == style
            && last.link.as_ref() == link
        {
            last.range.end = end;
        } else {
            rich.spans.push(Span { range: start..end, style: Style(style), link: link.cloned() });
        }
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
                    if !leaf.rich.text.is_empty() {
                        leaf.rich.text.push('\n');
                    }
                }
                return;
            }
            _ => return,
        };
        self.toggle(style, opening);
    }
}

fn trim_end(rich: &mut Rich) {
    let len = rich.text.trim_end().len();
    rich.text.truncate(len);
    for span in &mut rich.spans {
        span.range.end = span.range.end.min(len);
    }
    rich.spans.retain(|span| span.range.start < span.range.end);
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

fn link_bare_urls(rich: &mut Rich) {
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
        let taken = |span: &Span| {
            span.range.start < range.end
                && range.start < span.range.end
                && (span.link.is_some() || span.style.has(Style::CODE))
        };
        if !rich.spans.iter().any(taken) {
            let link = url.into();
            add_link(&mut rich.spans, range, link);
        }
    }
}

/// Lays a link over `range`, keeping whatever styles are already there.
fn add_link(spans: &mut Vec<Span>, range: Range<usize>, link: Arc<str>) {
    let mut out = Vec::with_capacity(spans.len() + 1);
    let mut covered = range.start;
    for span in spans.drain(..) {
        let (start, end) = (span.range.start.max(range.start), span.range.end.min(range.end));
        if start >= end {
            out.push(span);
            continue;
        }
        if span.range.start < start {
            out.push(Span { range: span.range.start..start, ..span.clone() });
        }
        if covered < start {
            out.push(Span { range: covered..start, style: Style::default(), link: Some(link.clone()) });
        }
        out.push(Span { range: start..end, style: span.style, link: Some(link.clone()) });
        covered = end;
        if end < span.range.end {
            out.push(Span { range: end..span.range.end, ..span });
        }
    }
    if covered < range.end {
        out.push(Span { range: covered..range.end, style: Style::default(), link: Some(link) });
    }
    out.sort_by_key(|span| span.range.start);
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
        Kind::Table { rows, .. } => rows.iter().flatten().map(|cell| cell.text.as_str()).collect(),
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
