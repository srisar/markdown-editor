//! The preview pane: draws a parsed document with Direct2D and DirectWrite.
//!
//! Only blocks near the visible area are laid out; the rest have an estimated
//! height. The scroll position is therefore kept as "this block, this far down"
//! rather than as a distance from the top, so corrected estimates never make
//! the text jump.
use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};

use mdcore::code;
use mdcore::links::image_path;
use mdcore::model::*;
use mdcore::{rounded, table};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT, UpdateWindow};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Controls::{SetScrollInfo, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::Ime::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, Ref, Result, implement, w};
use windows_numerics::Vector2;

mod bar;
mod editing;
mod print;
pub use bar::{BAR_DELETE, BAR_LANGUAGE, BAR_MORE, WM_VIEWER_BUTTON};
pub use editing::{
    Caret, PRESSED_BELOW, PRESSED_TEXT, PRESSED_TITLE, WM_VIEWER_PRESSED, WM_VIEWER_PRESSING, WM_VIEWER_TYPED,
    can_type, joined, neighbour, text_at, text_of,
};
pub use print::{Paper, Print, draw_pages};
use editing::{BLINK, Editing};

use crate::icons;
use crate::images::{self, Pixels, decode};
use crate::script_fonts::ScriptFonts;
use crate::scroll_bar::{self, ScrollBar, WM_BAR_MOVED};
use crate::theme::{LIGHT, PAPER, Theme};

/// Sent to the owner after the user scrolls the preview.
pub const WM_VIEWER_SCROLLED: u32 = WM_APP + 10;
/// Sent to the owner when a link is clicked; `lparam` is a `Box<String>`.
pub const WM_VIEWER_LINK: u32 = WM_APP + 11;
/// Sent to the owner for Ctrl+wheel; `wparam` is the direction.
pub const WM_VIEWER_ZOOM: u32 = WM_APP + 12;
const WM_IMAGE_READY: u32 = WM_APP + 20;

const MAX_COLUMN: f32 = 860.0;
const SIDE: f32 = 32.0;
/// Between the text and the edges of the page.
const PAGE_PAD: f32 = 48.0;
/// The least there is to see beside the page. With less, the page goes from side to side.
const LEAST_DESK: f32 = 16.0;
const TOP: f32 = 24.0;
const BOTTOM: f32 = 48.0;
const QUOTE_INDENT: f32 = 20.0;
const ITEM_INDENT: f32 = 28.0;
const CODE_PAD: f32 = 14.0;
/// The bar for scrolling long lines of code: its thickness, and its distance from the edge.
const STRIP: (f32, f32) = (6.0, 4.0);
/// Stands for no colour at all.
const CLEAR: u32 = u32::MAX;
/// Size of superscript and subscript, compared to the text around it.
const RAISED: f32 = 0.75;
const CELL_PAD: (f32, f32) = (12.0, 7.0);
const LINE_SPACING: f32 = 1.22;
/// Laid-out blocks to keep before dropping the ones far from view.
const MAX_LAID: usize = 1200;

type BoxedImage = (String, PathBuf, Option<Pixels>);

pub struct Viewer {
    pub hwnd: HWND,
    /// Beside the window, not in it.
    pub bar: ScrollBar,
    owner: HWND,
    state: RefCell<State>,
    /// Set once a document has been drawn, for measuring start-up.
    pub painted: std::cell::Cell<bool>,
}

enum Picture {
    Loading,
    Failed,
    Ready { pixels: Pixels, bitmap: Option<ID2D1Bitmap> },
}

struct Entry {
    height: f32,
    laid: Option<Laid>,
}

/// A block, ready to draw. Coordinates are relative to the column and the block's top.
struct Laid {
    fills: Vec<Fill>,
    runs: Vec<Run>,
    /// List markers and the like: drawn but not selectable.
    labels: Vec<Run>,
    pictures: Vec<Placed>,
    /// Where code that doesn't wrap is visible.
    clip: Option<D2D_RECT_F>,
    /// The cells of a table, with their padding.
    cells: Vec<D2D_RECT_F>,
    /// The width of each cell's text on one line, and of its longest word.
    widths: Vec<(f32, f32)>,
}

/// A table before the last change. Most of its cells are still the same, and laying out text is
/// by far the slowest part of showing a long table.
struct OldTable {
    doc: Arc<Document>,
    block: usize,
    /// The cell that had spaces added.
    spaced: Option<usize>,
    laid: Laid,
}

struct Run {
    layout: IDWriteTextLayout,
    x: f32,
    y: f32,
    colour: u32,
}

/// A line of text on the screen.
struct Row {
    /// In UTF-16 units.
    start: u32,
    /// Measured from the top of the layout.
    baseline: f32,
    /// Not the rest of a line that was wrapped.
    is_new: bool,
}

/// A listing whose lines are too long to be seen whole.
struct Strip {
    /// Its first block.
    listing: usize,
    /// Where the bar can move.
    track: D2D_RECT_F,
    /// How much is visible, and how much there is.
    view: f32,
    content: f32,
    across: f32,
}

struct Fill {
    rect: D2D_RECT_F,
    colour: u32,
    radius: f32,
    outline: bool,
}

struct Placed {
    rect: D2D_RECT_F,
    key: String,
}

/// What the preview shows, while another document is there.
#[derive(Default)]
pub struct Shown {
    pub doc: Arc<Document>,
    base: Option<PathBuf>,
    anchor: usize,
    offset: f32,
    pictures: HashMap<String, Picture>,
    across: HashMap<usize, f32>,
}

impl Shown {
    pub fn set_base(&mut self, base: Option<PathBuf>) {
        self.base = base;
    }
}

struct State {
    hwnd: HWND,
    /// The target of `gfx`, if that is the window.
    window: Option<ID2D1HwndRenderTarget>,
    gfx: Gfx,
    doc: Arc<Document>,
    entries: Vec<Entry>,
    /// The block at the top of the view, and how much of it is scrolled out.
    anchor: usize,
    offset: f32,
    width: f32,
    height: f32,
    /// How wide the text can become, for letters of the usual size.
    widest: f32,
    /// How tall pictures can be.
    tallest: f32,
    base: Option<PathBuf>,
    pictures: HashMap<String, Picture>,
    loader: Sender<(String, PathBuf)>,
    selection: (Pos, Pos),
    selecting: bool,
    pressed_link: Option<Arc<str>>,
    /// How far listings are scrolled to the right, by their first block.
    across: HashMap<usize, f32>,
    /// The listing whose bar is being dragged, and where in the bar it was taken.
    dragging: Option<(usize, f32)>,
    /// What the mouse was pressed on, one of `PRESSED_…`.
    pressed_on: usize,
    editing: Option<Editing>,
    old_table: Option<OldTable>,
}

struct Gfx {
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: Option<ID2D1RenderTarget>,
    brushes: RefCell<HashMap<u32, ID2D1SolidColorBrush>>,
    formats: RefCell<HashMap<(u32, bool, bool), IDWriteTextFormat>>,
    theme: &'static Theme,
    zoom: f32,
    dpi: f32,
    fonts: Fonts,
    code: CodeLook,
    /// The font with the icons. Without it, on a very old Windows 10, there are none.
    icons: Option<IDWriteFontCollection>,
}

/// The preview's fonts, with their sizes in pixels at 96 dots per inch.
#[derive(Clone, PartialEq)]
pub struct Fonts {
    pub text: HSTRING,
    pub text_size: f32,
    pub code: HSTRING,
    pub code_size: f32,
    /// For other languages, in text and in code.
    pub scripts: ScriptFonts,
}

/// How code blocks are shown.
#[derive(Clone, Copy, PartialEq)]
pub struct CodeLook {
    pub numbers: bool,
    pub wrap: bool,
    /// Width of a tab, in characters.
    pub indent: i32,
}

/// Reserves room for a picture inside a line of text. The picture itself is drawn separately.
#[implement(IDWriteInlineObject)]
struct Space {
    width: f32,
    height: f32,
}

impl IDWriteInlineObject_Impl for Space_Impl {
    fn Draw(
        &self, _: *const core::ffi::c_void, _: Ref<IDWriteTextRenderer>, _: f32, _: f32,
        _: windows::core::BOOL, _: windows::core::BOOL, _: Ref<windows::core::IUnknown>,
    ) -> Result<()> {
        Ok(())
    }
    fn GetMetrics(&self) -> Result<DWRITE_INLINE_OBJECT_METRICS> {
        Ok(DWRITE_INLINE_OBJECT_METRICS {
            width: self.width,
            height: self.height,
            baseline: self.height,
            supportsSideways: false.into(),
        })
    }
    fn GetOverhangMetrics(&self) -> Result<DWRITE_OVERHANG_METRICS> {
        Ok(DWRITE_OVERHANG_METRICS::default())
    }
    fn GetBreakConditions(
        &self, before: *mut DWRITE_BREAK_CONDITION, after: *mut DWRITE_BREAK_CONDITION,
    ) -> Result<()> {
        unsafe {
            *before = DWRITE_BREAK_CONDITION_NEUTRAL;
            *after = DWRITE_BREAK_CONDITION_NEUTRAL;
        }
        Ok(())
    }
}

/// Converts byte offsets to UTF-16 offsets. Fast when offsets are asked for in order.
struct Offsets<'a> {
    text: &'a str,
    ascii: bool,
    last: (usize, u32),
}

impl<'a> Offsets<'a> {
    fn new(text: &'a str) -> Self {
        Offsets { text, ascii: text.is_ascii(), last: (0, 0) }
    }
    fn at(&mut self, byte: usize) -> u32 {
        if self.ascii {
            return byte as u32;
        }
        if byte < self.last.0 {
            self.last = (0, 0);
        }
        let units = self.text[self.last.0..byte].encode_utf16().count() as u32;
        self.last = (byte, self.last.1 + units);
        self.last.1
    }
    fn range(&mut self, range: &std::ops::Range<usize>) -> DWRITE_TEXT_RANGE {
        let start = self.at(range.start);
        DWRITE_TEXT_RANGE { startPosition: start, length: self.at(range.end) - start }
    }
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + width, bottom: y + height }
}

/// The outline of lines with the corners that `rounded::corners` gives.
fn shape(d2d: &ID2D1Factory, rows: &[rounded::Row], corners: &[[f32; 4]]) -> Result<ID2D1PathGeometry> {
    unsafe {
        let shape = d2d.CreatePathGeometry()?;
        let sink = shape.Open()?;
        sink.SetFillMode(D2D1_FILL_MODE_WINDING);
        for (row, [top_left, top_right, bottom_left, bottom_right]) in rows.iter().zip(corners) {
            let at = |x: f32, y: f32| Vector2 { x, y };
            // A curve out to the line beside this one turns the other way.
            let curve = |x: f32, y: f32, size: f32| {
                let turn =
                    if size < 0.0 { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_CLOCKWISE };
                if size != 0.0 {
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: at(x, y),
                        size: D2D_SIZE_F { width: size.abs(), height: size.abs() },
                        rotationAngle: 0.0,
                        sweepDirection: turn,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                }
            };
            sink.BeginFigure(at(row.left + top_left, row.top), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(at(row.right - top_right, row.top));
            curve(row.right, row.top + top_right.abs(), *top_right);
            sink.AddLine(at(row.right, row.bottom - bottom_right.abs()));
            curve(row.right - bottom_right, row.bottom, *bottom_right);
            sink.AddLine(at(row.left + bottom_left, row.bottom));
            curve(row.left, row.bottom - bottom_left.abs(), *bottom_left);
            sink.AddLine(at(row.left, row.top + top_left.abs()));
            curve(row.left + top_left, row.top, *top_left);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        }
        sink.Close()?;
        Ok(shape)
    }
}

pub fn colour(rgb: u32) -> D2D1_COLOR_F {
    let part = |shift: u32| (rgb >> shift & 0xFF) as f32 / 255.0;
    D2D1_COLOR_F { r: part(16), g: part(8), b: part(0), a: 1.0 }
}

/// The default font for code in the preview: Cascadia Mono where present, otherwise Consolas.
pub fn mono_font(dwrite: &IDWriteFactory) -> &'static str {
    let mut found = windows::core::BOOL(0);
    let mut fonts = None;
    unsafe {
        if dwrite.GetSystemFontCollection(&mut fonts, false).is_ok()
            && let Some(fonts) = fonts
        {
            let _ = fonts.FindFamilyName(w!("Cascadia Mono"), &mut 0, &mut found);
        }
    }
    if found.as_bool() { "Cascadia Mono" } else { "Consolas" }
}

/// The names of the installed fonts that have all of these letters, in order.
pub fn font_families(letters: &str) -> Result<Vec<String>> {
    unsafe {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut fonts = None;
        dwrite.GetSystemFontCollection(&mut fonts, false)?;
        let fonts = fonts.ok_or_else(windows::core::Error::empty)?;
        let mut names = Vec::new();
        for index in 0..fonts.GetFontFamilyCount() {
            let family = fonts.GetFontFamily(index)?;
            if !letters.is_empty() {
                let has = |font: IDWriteFont| {
                    letters.chars().all(|c| font.HasCharacter(c as u32).is_ok_and(|has| has.as_bool()))
                };
                // One that can't be read is of no use.
                if !family.GetFont(0).is_ok_and(has) {
                    continue;
                }
            }
            let family = family.GetFamilyNames()?;
            let (mut language, mut found) = (0, windows::core::BOOL(0));
            let _ = family.FindLocaleName(w!("en-us"), &mut language, &mut found);
            let language = if found.as_bool() { language } else { 0 };
            let mut units = vec![0u16; family.GetStringLength(language)? as usize + 1];
            family.GetString(language, &mut units)?;
            units.pop();
            names.push(String::from_utf16_lossy(&units));
        }
        names.sort_by_key(|name| name.to_lowercase());
        Ok(names)
    }
}

impl Gfx {
    fn text_size(&self) -> f32 {
        self.fonts.text_size * self.zoom
    }

    fn brush(&self, rgb: u32) -> Option<ID2D1SolidColorBrush> {
        if let Some(brush) = self.brushes.borrow().get(&rgb) {
            return Some(brush.clone());
        }
        let mut shade = colour(rgb);
        if rgb == CLEAR {
            shade.a = 0.0;
        }
        let brush = unsafe { self.target.as_ref()?.CreateSolidColorBrush(&shade, None).ok()? };
        self.brushes.borrow_mut().insert(rgb, brush.clone());
        Some(brush)
    }

    fn format(&self, size: f32, bold: bool, mono: bool) -> Result<IDWriteTextFormat> {
        let key = (size.to_bits(), bold, mono);
        if let Some(format) = self.formats.borrow().get(&key) {
            return Ok(format.clone());
        }
        let format = unsafe {
            self.dwrite.CreateTextFormat(
                if mono { &self.fonts.code } else { &self.fonts.text },
                None,
                if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL },
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!(""),
            )?
        };
        self.formats.borrow_mut().insert(key, format.clone());
        Ok(format)
    }

    fn plain(&self, text: &str, size: f32, bold: bool, mono: bool, width: f32) -> Result<IDWriteTextLayout> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(size, bold, mono)?;
        let layout = unsafe { self.dwrite.CreateTextLayout(&units, &format, width.max(1.0), f32::MAX)? };
        self.fonts.scripts.apply(&layout, &units);
        Ok(layout)
    }

    fn space_lines(&self, layout: &IDWriteTextLayout) {
        if let Ok(layout) = layout.cast::<IDWriteTextLayout3>() {
            let spacing = DWRITE_LINE_SPACING {
                method: DWRITE_LINE_SPACING_METHOD_PROPORTIONAL,
                height: LINE_SPACING,
                baseline: 1.0 + (LINE_SPACING - 1.0) / 2.0,
                leadingBefore: 0.0,
                fontLineGapUsage: DWRITE_FONT_LINE_GAP_USAGE_DEFAULT,
            };
            unsafe {
                let _ = layout.SetLineSpacing(&spacing);
            }
        }
    }

    fn paint_range(&self, layout: &IDWriteTextLayout, rgb: u32, range: DWRITE_TEXT_RANGE) {
        if let Some(brush) = self.brush(rgb) {
            unsafe {
                let _ = layout.SetDrawingEffect(&brush, range);
            }
        }
    }
}

fn metrics(layout: &IDWriteTextLayout) -> DWRITE_TEXT_METRICS {
    let mut metrics = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = layout.GetMetrics(&mut metrics);
    }
    metrics
}

fn rows(layout: &IDWriteTextLayout) -> Vec<Row> {
    let mut count = 0;
    let mut lines = vec![DWRITE_LINE_METRICS::default(); metrics(layout).lineCount as usize];
    unsafe {
        let _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
    }
    let (mut start, mut top, mut is_new) = (0, 0.0, true);
    lines
        .iter()
        .map(|line| {
            let row = Row { start, baseline: top + line.baseline, is_new };
            start += line.length;
            top += line.height;
            is_new = line.newlineLength > 0;
            row
        })
        .collect()
}

/// The rectangles covering a range of text, relative to the layout.
fn range_rects(layout: &IDWriteTextLayout, start: u32, len: u32) -> Vec<DWRITE_HIT_TEST_METRICS> {
    let mut count = 0;
    let mut rects = vec![DWRITE_HIT_TEST_METRICS::default(); 8];
    unsafe {
        if layout.HitTestTextRange(start, len, 0.0, 0.0, Some(&mut rects), &mut count).is_err() {
            rects = vec![DWRITE_HIT_TEST_METRICS::default(); count as usize];
            if layout.HitTestTextRange(start, len, 0.0, 0.0, Some(&mut rects), &mut count).is_err() {
                return Vec::new();
            }
        }
    }
    rects.truncate(count as usize);
    rects
}

fn gap(previous: Option<&Block>, block: &Block) -> f32 {
    if let Kind::Code { first: false, .. } = block.kind {
        return 0.0;
    }
    let Some(previous) = previous else {
        // The bar goes above it.
        return if bar::has_bar(block) { bar::BAR_ROOM } else { TOP };
    };
    match (&previous.kind, &block.kind) {
        (Kind::AlertTitle(_), _) => 6.0,
        (_, Kind::Heading { level: 1 | 2, .. }) => 28.0,
        (_, Kind::Heading { .. }) => 22.0,
        _ if block.tight && !block.containers.is_empty() && !previous.containers.is_empty() => 4.0,
        _ => 14.0,
    }
}

fn indent(block: &Block) -> f32 {
    let width = |container: &Container| match container {
        Container::Quote(_) => QUOTE_INDENT,
        Container::Item { .. } => ITEM_INDENT,
    };
    block.containers.iter().map(width).sum()
}

impl OldTable {
    /// Finds the layout of a cell that is the same as before. Rows are compared from both ends,
    /// so that adding or changing one leaves all others.
    fn cells(
        &self, rows: &[Vec<Cell>], columns: usize, spaced: Option<usize>,
    ) -> Option<impl Fn(usize, usize) -> Option<(IDWriteTextLayout, (f32, f32))>> {
        let Kind::Table { align, rows: old } = &self.doc.blocks.get(self.block)?.kind else { return None };
        if align.len() != columns || self.laid.runs.len() != self.laid.widths.len() {
            return None;
        }
        let same = |a: &Vec<Cell>, b: &Vec<Cell>| {
            a.len() == columns && b.len() == columns && a.iter().zip(b).all(|(a, b)| a.rich == b.rich)
        };
        let most = rows.len().min(old.len());
        let before = rows.iter().zip(old).take_while(|(a, b)| same(a, b)).count();
        let after = rows.iter().rev().zip(old.iter().rev()).take(most - before).take_while(|(a, b)| same(a, b)).count();
        let (new_len, old_len) = (rows.len(), old.len());
        let has_pictures = |row: usize, column: usize| !old[row][column].rich.images.is_empty();
        Some(move |row: usize, column: usize| {
            let from = if row < before {
                row
            } else if row >= new_len - after {
                row + old_len - new_len
            } else {
                return None;
            };
            let run = from * columns + column;
            // The header is bold.
            let is_same = (row == 0) == (from == 0)
                && !has_pictures(from, column)
                && self.spaced != Some(run)
                && spaced != Some(row * columns + column);
            Some((self.laid.runs.get(run).filter(|_| is_same)?.layout.clone(), self.laid.widths[run]))
        })
    }
}

/// The left and right edge of the page around a column of text, if there is room beside it.
fn page_edges(width: f32, left: f32, column: f32) -> Option<(f32, f32)> {
    let (start, end) = (left - PAGE_PAD, left + column + PAGE_PAD);
    (start >= LEAST_DESK && width - end >= LEAST_DESK).then_some((start, end))
}

impl State {
    /// Makes sure that a block is laid out again. For a table, keeps what is still right about it.
    /// `spaced` is the cell that has spaces added.
    fn lay_out_again(&mut self, block: usize, spaced: Option<usize>) {
        if let Some(laid) = self.entries.get_mut(block).and_then(|entry| entry.laid.take())
            && !laid.cells.is_empty()
        {
            self.old_table = Some(OldTable { doc: self.doc.clone(), block, spaced, laid });
        }
    }

    fn column(&self) -> f32 {
        (self.width - 2.0 * SIDE).clamp(80.0, self.widest * (self.gfx.text_size() / 15.0).max(1.0))
    }

    fn column_x(&self) -> f32 {
        ((self.width - self.column()) / 2.0).max(SIDE).round()
    }

    /// A quick guess at a block's height, used until it is laid out.
    fn estimate(&self, index: usize) -> f32 {
        let block = &self.doc.blocks[index];
        let size = self.gfx.text_size();
        let line = size * 1.33 * LINE_SPACING;
        let width = (self.column() - indent(block)).max(40.0);
        let lines = |text: &str, size: f32| (text.len() as f32 * size * 0.5 / width).ceil().max(1.0);
        let previous = index.checked_sub(1).map(|index| &self.doc.blocks[index]);
        gap(previous, block)
            + match &block.kind {
                Kind::Paragraph(rich) => lines(&rich.text, size) * line,
                Kind::Heading { level, text, .. } => {
                    let scale = heading_scale(*level);
                    lines(&text.text, size * scale) * line * scale
                }
                Kind::Code { text, .. } => {
                    (text.bytes().filter(|&b| b == b'\n').count() + 1) as f32 * self.gfx.fonts.code_size * self.gfx.zoom * 1.67
                }
                Kind::Table { rows, .. } => rows.len() as f32 * (line + 2.0 * CELL_PAD.1),
                Kind::AlertTitle(_) => line,
                Kind::Rule => 2.0,
            }
    }

    fn fresh_entry(&self, index: usize) -> Entry {
        Entry { height: self.estimate(index), laid: None }
    }

    /// Forgets all layouts, for example after the width or theme changed.
    fn show(&mut self, shown: Shown) {
        let Shown { doc, base, anchor, offset, pictures, across } = shown;
        (self.doc, self.base, self.anchor, self.offset) = (doc, base, anchor, offset);
        (self.pictures, self.across) = (pictures, across);
        self.editing = None;
        self.dragging = None;
        self.selecting = false;
        self.selection = Default::default();
        self.relayout();
    }

    fn relayout(&mut self) {
        self.old_table = None;
        self.entries = (0..self.doc.blocks.len()).map(|index| self.fresh_entry(index)).collect();
    }

    fn ensure_target(&mut self) -> Result<()> {
        if self.gfx.target.is_some() {
            return Ok(());
        }
        let mut client = RECT::default();
        unsafe {
            GetClientRect(self.hwnd, &mut client)?;
            self.gfx.dpi = GetDpiForWindow(self.hwnd) as f32;
            let properties = D2D1_RENDER_TARGET_PROPERTIES {
                dpiX: self.gfx.dpi,
                dpiY: self.gfx.dpi,
                // Drawing text on the CPU is as quick, and loading the graphics driver would
                // double both start-up time and memory use.
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                ..Default::default()
            };
            let window = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: self.hwnd,
                pixelSize: D2D_SIZE_U {
                    width: client.right.max(1) as u32,
                    height: client.bottom.max(1) as u32,
                },
                // Don't wait for the screen: this thread also handles typing.
                presentOptions: D2D1_PRESENT_OPTIONS_IMMEDIATELY,
            };
            let window = self.gfx.d2d.CreateHwndRenderTarget(&properties, &window)?;
            self.gfx.target = Some(window.cast()?);
            self.window = Some(window);
        }
        Ok(())
    }

    /// Drops everything tied to the graphics device.
    fn lose_target(&mut self) {
        self.old_table = None;
        self.gfx.target = None;
        self.window = None;
        self.gfx.brushes.borrow_mut().clear();
        for picture in self.pictures.values_mut() {
            if let Picture::Ready { bitmap, .. } = picture {
                *bitmap = None;
            }
        }
        for entry in &mut self.entries {
            entry.laid = None;
        }
    }

    /// The exact height of a block, laying it out if needed.
    fn measure(&mut self, index: usize) -> f32 {
        if self.entries[index].laid.is_none() {
            let doc = self.doc.clone();
            if let Ok((height, laid)) = self.lay_out(&doc, index) {
                self.entries[index] = Entry { height, laid: Some(laid) };
            }
        }
        self.entries[index].height
    }

    fn lay_out(&mut self, doc: &Document, index: usize) -> Result<(f32, Laid)> {
        self.ensure_target()?;
        let block = &doc.blocks[index];
        let previous = index.checked_sub(1).map(|index| &doc.blocks[index]);
        let theme = self.gfx.theme;
        let size = self.gfx.text_size();
        let top = gap(previous, block);
        let mut out = Laid { fills: vec![], runs: vec![], labels: vec![], pictures: vec![], clip: None, cells: vec![], widths: vec![] };
        let mut colour = theme.text;
        let mut x = 0.0;
        let mut bars = Vec::new();
        let mut depth = 0;
        for (level, container) in block.containers.iter().enumerate() {
            match container {
                Container::Quote(alert) => {
                    let bar = alert.map_or(theme.border, |alert| theme.alerts[alert as usize]);
                    let continues = previous
                        .and_then(|previous| previous.containers.get(level))
                        .is_some_and(|other| matches!(other, Container::Quote(_)))
                        && !matches!(block.kind, Kind::AlertTitle(_));
                    bars.push((x, if continues { 0.0 } else { top }, bar));
                    x += QUOTE_INDENT;
                    if alert.is_none() {
                        colour = theme.muted;
                    }
                }
                Container::Item { marker } => {
                    if let Some(marker) = marker {
                        self.marker(marker, depth, x, top, size, &mut out)?;
                    }
                    depth += 1;
                    x += ITEM_INDENT;
                }
            }
        }
        let width = (self.column() - x).max(40.0);
        let mut bottom = match &block.kind {
            Kind::Paragraph(rich) => {
                let rich = &self.with_spaces(index, rich);
                top + self.rich(rich, None, size, false, colour, (x, top, width), Align::Left, &mut out)?
            }
            Kind::Heading { level, text, .. } => {
                let size = size * heading_scale(*level);
                let colour = if *level == 6 { theme.muted } else { theme.text };
                let text = &self.with_spaces(index, text);
                let height = self.rich(text, None, size, true, colour, (x, top, width), Align::Left, &mut out)?;
                let mut bottom = top + height;
                if *level <= 2 {
                    bottom += 7.0;
                    out.fills.push(line(rect(x, bottom - 1.0, width, 1.0), theme.border));
                }
                bottom
            }
            Kind::Code { lang, text, first, last, line, digits, .. } => {
                let above = if *first { top + CODE_PAD } else { 0.0 };
                let size = self.gfx.fonts.code_size * self.gfx.zoom;
                let look = self.gfx.code;
                let digit = metrics(&self.gfx.plain("0", size, false, true, 100.0)?).width;
                let numbers = digit * *digits as f32;
                let gutter = if look.numbers { (numbers + CODE_PAD).ceil() } else { 0.0 };
                let inner = (width - 2.0 * CODE_PAD - gutter).max(20.0);
                let layout = self.gfx.plain(text, size, false, true, inner)?;
                unsafe {
                    layout.SetIncrementalTabStop((digit * look.indent as f32).max(1.0))?;
                    if !look.wrap {
                        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    }
                }
                self.gfx.space_lines(&layout);
                let mut offsets = Offsets::new(text);
                for (range, tok) in code::highlight(lang, text) {
                    let rgb = match tok {
                        code::Tok::Keyword => theme.keyword,
                        code::Tok::Str => theme.string,
                        code::Tok::Comment => theme.comment,
                        code::Tok::Number => theme.number,
                    };
                    self.gfx.paint_range(&layout, rgb, offsets.range(&range));
                }
                let bottom = above + metrics(&layout).height + if *last { CODE_PAD } else { 0.0 };
                let start = if *first { top } else { 0.0 };
                out.fills.push(Fill {
                    rect: rect(x, start, width, bottom - start),
                    colour: theme.code,
                    radius: if *first && *last { 6.0 } else { 0.0 },
                    outline: false,
                });
                if look.numbers {
                    for (row, number) in rows(&layout).iter().filter(|row| row.is_new).zip(*line..) {
                        let label = self.gfx.plain(&number.to_string(), size, false, true, numbers + 1.0)?;
                        unsafe { label.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)? };
                        let baseline = rows(&label).first().map_or(0.0, |row| row.baseline);
                        let y = above + row.baseline - baseline;
                        out.labels.push(Run { layout: label, x: x + CODE_PAD, y, colour: theme.faint });
                    }
                }
                let left = x + CODE_PAD + gutter;
                if !look.wrap {
                    out.clip = Some(rect(left, start, inner, bottom - start));
                }
                out.runs.push(Run { layout, x: left, y: above, colour: theme.text });
                bottom
            }
            Kind::Table { align, rows } => {
                top + {
                    let editing = self.editing.as_ref().filter(|editing| editing.block == index);
                    let spaces = editing.map_or((0, 0), |editing| (editing.run, editing.spaces));
                    self.table(align, rows, spaces, size, colour, (x, top, width), &mut out)?
                }
            }
            Kind::AlertTitle(alert) => {
                let layout = self.gfx.plain(alert.label(), size, true, false, width)?;
                let height = metrics(&layout).height;
                out.runs.push(Run { layout, x, y: top, colour: theme.alerts[*alert as usize] });
                top + height
            }
            Kind::Rule => {
                out.fills.push(line(rect(x, top, width, 2.0), theme.border));
                top + 2.0
            }
        };
        // Whole pixels keep text sharp while scrolling.
        let pixel = 96.0 / self.gfx.dpi;
        bottom = (bottom / pixel).ceil() * pixel;
        for (x, start, rgb) in bars {
            out.fills.push(line(rect(x, start, 4.0, bottom - start), rgb));
        }
        Ok((bottom, out))
    }

    /// Spaces after the text are left out by markdown, but not while they are being typed.
    fn with_spaces<'a>(&self, block: usize, rich: &'a Rich) -> Cow<'a, Rich> {
        match &self.editing {
            Some(editing) if editing.block == block && editing.spaces > 0 => Cow::Owned(with_spaces(rich, editing.spaces)),
            _ => Cow::Borrowed(rich),
        }
    }

    fn marker(&self, marker: &Marker, depth: usize, x: f32, y: f32, size: f32, out: &mut Laid) -> Result<()> {
        let theme = self.gfx.theme;
        let text = match marker {
            Marker::Bullet => {
                // Drawn as shapes, because not every font has these characters.
                let side = (size * 0.36).round();
                let rect = rect(x + ITEM_INDENT - side - 10.0, (y + size * 0.81 - side / 2.0).round(), side, side);
                let radius = if depth >= 2 { 0.0 } else { side / 2.0 };
                out.fills.push(Fill { rect, colour: theme.muted, radius, outline: depth == 1 });
                return Ok(());
            }
            Marker::Number(number) => format!("{number}."),
            Marker::Footnote(label) => format!("{label}."),
            Marker::Task(done) => {
                let side = (size * 0.93).round();
                let rect = rect(x + ITEM_INDENT - side - 8.0, (y + size * 0.36).round(), side, side);
                let colour = if *done { theme.accent } else { theme.faint };
                out.fills.push(Fill { rect, colour, radius: 3.0, outline: !done });
                if *done {
                    let layout = self.gfx.plain("✓", size * 0.8, true, false, side)?;
                    unsafe { layout.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)? };
                    let y = rect.top + (side - metrics(&layout).height) / 2.0;
                    out.labels.push(Run { layout, x: rect.left, y, colour: theme.page });
                }
                return Ok(());
            }
        };
        let layout = self.gfx.plain(&text, size, false, false, 200.0)?;
        self.gfx.space_lines(&layout);
        let width = metrics(&layout).width;
        out.labels.push(Run { layout, x: x + ITEM_INDENT - width - 8.0, y, colour: theme.muted });
        Ok(())
    }

    /// Lays out styled text at (x, y) within `width` and returns its height.
    fn rich(
        &mut self, rich: &Rich, layout: Option<IDWriteTextLayout>, size: f32, bold: bool, colour: u32,
        (x, y, width): (f32, f32, f32), align: Align, out: &mut Laid,
    ) -> Result<f32> {
        let layout = match layout {
            Some(layout) => {
                unsafe {
                    if layout.GetMaxWidth() != width {
                        layout.SetMaxWidth(width)?;
                    }
                }
                layout
            }
            None => self.rich_layout(rich, size, bold, width)?,
        };
        let align = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        unsafe { layout.SetTextAlignment(align)? };
        let mut offsets = Offsets::new(&rich.text);
        // A highlight can consist of several spans, but should look like one.
        let mut marked: Vec<std::ops::Range<usize>> = Vec::new();
        for span in rich.spans.iter().filter(|span| span.style.has(Style::MARK)) {
            match marked.last_mut() {
                Some(last) if last.end == span.range.start => last.end = span.range.end,
                _ => marked.push(span.range.clone()),
            }
        }
        for range in marked {
            let range = offsets.range(&range);
            for hit in range_rects(&layout, range.startPosition, range.length) {
                out.fills.push(Fill {
                    rect: rect(x + hit.left - 1.0, y + hit.top + 1.0, hit.width + 2.0, hit.height - 2.0),
                    colour: self.gfx.theme.mark,
                    radius: 3.0,
                    outline: false,
                });
            }
        }
        let mut offsets = Offsets::new(&rich.text);
        for span in rich.spans.iter().filter(|span| span.style.has(Style::CODE)) {
            let range = offsets.range(&span.range);
            for hit in range_rects(&layout, range.startPosition, range.length) {
                out.fills.push(Fill {
                    rect: rect(x + hit.left - 2.0, y + hit.top + 1.0, hit.width + 4.0, hit.height - 2.0),
                    colour: self.gfx.theme.code,
                    radius: 4.0,
                    outline: false,
                });
            }
        }
        for image in &rich.images {
            for hit in range_rects(&layout, offsets.at(image.at), 1) {
                let (width, height, ready) = self.picture_size(image, width, size);
                // Pictures sit on the text's baseline, near the bottom of the line.
                let area = rect(x + hit.left, y + hit.top, width, height);
                if ready {
                    out.pictures.push(Placed { rect: area, key: image.src.clone() });
                } else {
                    let colour = self.gfx.theme.border;
                    out.fills.push(Fill { rect: area, colour, radius: 4.0, outline: true });
                    let label = self.gfx.plain(&image_label(image), size * 0.85, false, false, width - 12.0)?;
                    unsafe {
                        label.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    }
                    let y = area.top + (height - metrics(&label).height) / 2.0;
                    let colour = self.gfx.theme.muted;
                    out.labels.push(Run { layout: label, x: area.left + 6.0, y, colour });
                }
            }
        }
        self.raised(rich, &layout, size, bold, colour, (x, y), out)?;
        let height = metrics(&layout).height;
        out.runs.push(Run { layout, x, y, colour });
        Ok(height)
    }

    /// Draws superscript and subscript above and below the line. DirectWrite can't move text up
    /// or down, so in the text itself, where it can be selected, it is invisible.
    fn raised(
        &self, rich: &Rich, layout: &IDWriteTextLayout, size: f32, bold: bool, colour: u32, (x, y): (f32, f32),
        out: &mut Laid,
    ) -> Result<()> {
        let is_raised = |span: &&Span| span.style.has(Style::SUP) || span.style.has(Style::SUB);
        if !rich.spans.iter().any(|span| is_raised(&span)) {
            return Ok(());
        }
        let units: Vec<u16> = rich.text.encode_utf16().collect();
        let lines = rows(layout);
        let mut offsets = Offsets::new(&rich.text);
        for span in rich.spans.iter().filter(is_raised) {
            let range = offsets.range(&span.range);
            for hit in range_rects(layout, range.startPosition, range.length) {
                let from = hit.textPosition as usize;
                let Some(part) = units.get(from..from + hit.length as usize) else { continue };
                let text = String::from_utf16_lossy(part).replace(IMAGE_CHAR, "");
                let Some(row) = lines.iter().rfind(|row| row.start <= hit.textPosition) else { continue };
                let (bold, mono) = (bold || span.style.has(Style::BOLD), span.style.has(Style::CODE));
                let label = self.gfx.plain(&text, size * RAISED, bold, mono, f32::MAX)?;
                let all = DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX };
                unsafe {
                    label.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                    if span.style.has(Style::ITALIC) {
                        label.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, all)?;
                    }
                    label.SetStrikethrough(span.style.has(Style::STRIKE), all)?;
                    label.SetUnderline(span.link.is_some(), all)?;
                }
                let by = if span.style.has(Style::SUP) { -0.36 } else { 0.14 };
                let baseline = rows(&label).first().map_or(0.0, |row| row.baseline);
                let colour = if span.link.is_some() { self.gfx.theme.accent } else { colour };
                let y = y + row.baseline + by * size - baseline;
                out.labels.push(Run { layout: label, x: x + hit.left, y, colour });
            }
        }
        Ok(())
    }

    fn rich_layout(&mut self, rich: &Rich, size: f32, bold: bool, width: f32) -> Result<IDWriteTextLayout> {
        let layout = self.gfx.plain(&rich.text, size, bold, false, width)?;
        let mut offsets = Offsets::new(&rich.text);
        for span in &rich.spans {
            let range = offsets.range(&span.range);
            unsafe {
                if span.style.has(Style::BOLD) {
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range)?;
                }
                if span.style.has(Style::ITALIC) {
                    layout.SetFontStyle(DWRITE_FONT_STYLE_ITALIC, range)?;
                }
                if span.style.has(Style::STRIKE) {
                    layout.SetStrikethrough(true, range)?;
                }
                if span.style.has(Style::CODE) {
                    layout.SetFontFamilyName(&self.gfx.fonts.code, range)?;
                    // In a heading, code grows along.
                    layout.SetFontSize(size * self.gfx.fonts.code_size / self.gfx.fonts.text_size, range)?;
                }
                if span.style.has(Style::SUP) || span.style.has(Style::SUB) {
                    layout.SetFontSize(size * RAISED, range)?;
                }
                if span.link.is_some() {
                    layout.SetUnderline(true, range)?;
                }
            }
            if span.link.is_some() {
                self.gfx.paint_range(&layout, self.gfx.theme.accent, range);
            }
            if span.style.has(Style::SUP) || span.style.has(Style::SUB) {
                self.gfx.paint_range(&layout, CLEAR, range);
            }
        }
        if rich.spans.iter().any(|span| span.style.has(Style::CODE)) {
            // The font for code has just replaced these.
            let units: Vec<u16> = rich.text.encode_utf16().collect();
            self.gfx.fonts.scripts.apply(&layout, &units);
        }
        for image in &rich.images {
            let (width, height, _) = self.picture_size(image, width, size);
            let space: IDWriteInlineObject = Space { width, height }.into();
            let range = DWRITE_TEXT_RANGE { startPosition: offsets.at(image.at), length: 1 };
            unsafe { layout.SetInlineObject(&space, range)? };
        }
        if rich.images.is_empty() {
            self.gfx.space_lines(&layout);
        }
        Ok(layout)
    }

    /// How large to draw a picture, and whether it is available. Starts loading it if needed.
    fn picture_size(&mut self, image: &Image, max: f32, size: f32) -> (f32, f32, bool) {
        if !self.pictures.contains_key(&image.src) {
            let path = image_path(self.base.as_deref(), &image.src);
            let sent = path.is_some_and(|path| self.loader.send((image.src.clone(), path)).is_ok());
            let picture = if sent { Picture::Loading } else { Picture::Failed };
            self.pictures.insert(image.src.clone(), picture);
        }
        if let Some(Picture::Ready { pixels, .. }) = self.pictures.get(&image.src) {
            let scale = (max / pixels.width as f32).min(self.tallest / pixels.height as f32).min(1.0);
            return ((pixels.width as f32 * scale).round(), (pixels.height as f32 * scale).round(), true);
        }
        let label = self.gfx.plain(&image_label(image), size * 0.85, false, false, f32::MAX);
        let width = label.map_or(80.0, |label| metrics(&label).width + 14.0);
        (width.min(max), (size * 1.6).round(), false)
    }

    fn table(
        &mut self, align: &[Align], rows: &[Vec<Cell>], spaces: (usize, usize), size: f32, colour: u32,
        (x, y, width): (f32, f32, f32), out: &mut Laid,
    ) -> Result<f32> {
        let columns = align.len();
        let pad = CELL_PAD.0 * 2.0;
        let spaced = rows.iter().flatten().nth(spaces.0).filter(|_| spaces.1 > 0);
        let spaced = spaced.map(|cell| with_spaces(&cell.rich, spaces.1));
        let rich_of = |row: usize, column: usize| match &spaced {
            Some(rich) if row * columns + column == spaces.0 => rich,
            _ => &rows[row][column].rich,
        };
        let mut natural = vec![0.0f32; columns];
        let mut min = vec![0.0f32; columns];
        let old = self.old_table.take();
        let reuse = old.as_ref().and_then(|old| old.cells(rows, columns, spaced.as_ref().map(|_| spaces.0)));
        let mut layouts = Vec::with_capacity(rows.len() * columns);
        for (index, row) in rows.iter().enumerate() {
            for column in 0..row.len().min(columns) {
                let known = reuse.as_ref().and_then(|cell| cell(index, column));
                let (layout, (text, word)) = match known {
                    Some(known) => known,
                    None => {
                        let layout = self.rich_layout(rich_of(index, column), size, index == 0, 100_000.0)?;
                        let widths = (metrics(&layout).width, unsafe { layout.DetermineMinWidth()? });
                        (layout, widths)
                    }
                };
                // A little slack, so rounding never wraps a cell that fits.
                natural[column] = natural[column].max(text + pad + 1.0);
                min[column] = min[column].max(word + pad + 1.0);
                out.widths.push((text, word));
                layouts.push(layout);
            }
        }
        let mut layouts = layouts.into_iter();
        let widths = table::columns(&natural, &min, width);
        let total: f32 = widths.iter().sum();
        let theme = self.gfx.theme;
        let mut at = y;
        for (index, row) in rows.iter().enumerate() {
            let background = out.fills.len();
            let mut left = x;
            let mut height = size * 1.33;
            for column in 0..row.len().min(columns) {
                let area = (left + CELL_PAD.0, at + CELL_PAD.1, (widths[column] - pad).max(1.0));
                let rich = rich_of(index, column);
                // The size of a picture depends on the width there is.
                let layout = layouts.next().filter(|_| rich.images.is_empty());
                height = height.max(self.rich(rich, layout, size, index == 0, colour, area, align[column], out)?);
                left += widths[column];
            }
            height += 2.0 * CELL_PAD.1;
            let mut left = x;
            for width in &widths[..row.len().min(columns)] {
                out.cells.push(rect(left, at, *width, height));
                left += width;
            }
            if index == 0 {
                // Goes behind anything the cells added.
                out.fills.insert(background, line(rect(x, at, total, height), theme.code));
            } else {
                out.fills.push(line(rect(x, at, total, 1.0), theme.border));
            }
            at += height;
        }
        let mut left = x;
        for width in &widths[..columns.saturating_sub(1)] {
            left += width;
            out.fills.push(line(rect(left, y, 1.0, at - y), theme.border));
        }
        let border = rect(x, y, total, at - y);
        out.fills.push(Fill { rect: border, colour: theme.border, radius: 0.0, outline: true });
        Ok(at - y)
    }

    /// Restores `0 <= offset < height of the anchor block` and stops at both ends.
    fn settle(&mut self) {
        let count = self.entries.len();
        if count == 0 {
            (self.anchor, self.offset) = (0, 0.0);
            return;
        }
        self.anchor = self.anchor.min(count - 1);
        while self.offset < 0.0 && self.anchor > 0 {
            self.anchor -= 1;
            self.offset += self.measure(self.anchor);
        }
        loop {
            let height = self.measure(self.anchor);
            if self.offset < height || self.anchor + 1 == count {
                break;
            }
            self.offset -= height;
            self.anchor += 1;
        }
        let view = self.height - BOTTOM;
        let mut below = -self.offset;
        for index in self.anchor..count {
            if below >= view {
                break;
            }
            below += self.measure(index);
        }
        if below < view {
            self.offset -= view - below;
            while self.offset < 0.0 && self.anchor > 0 {
                self.anchor -= 1;
                self.offset += self.measure(self.anchor);
            }
        }
        self.offset = self.offset.max(0.0);
        let pixel = 96.0 / self.gfx.dpi;
        self.offset = (self.offset / pixel).round() * pixel;
    }

    /// Distance from the top and total height, partly estimated.
    fn position(&self) -> (f32, f32) {
        let mut total = 0.0f64;
        let mut position = 0.0f64;
        for (index, entry) in self.entries.iter().enumerate() {
            if index == self.anchor {
                position = total + self.offset as f64;
            }
            total += entry.height as f64;
        }
        (position as f32, total as f32 + BOTTOM)
    }

    fn jump(&mut self, mut position: f32) {
        self.anchor = self.entries.len().saturating_sub(1);
        for (index, entry) in self.entries.iter().enumerate() {
            if position < entry.height {
                self.anchor = index;
                break;
            }
            position -= entry.height;
        }
        self.offset = position;
        self.settle();
    }

    /// Visits blocks from the top of the view until `visit` returns a value.
    fn walk<T>(&mut self, mut visit: impl FnMut(&mut State, usize, f32, f32) -> Option<T>) -> Option<T> {
        let mut y = -self.offset;
        for index in self.anchor..self.entries.len() {
            let height = self.measure(index);
            if let Some(found) = visit(self, index, y, height) {
                return Some(found);
            }
            y += height;
            if y > self.height {
                break;
            }
        }
        None
    }

    fn draw(&mut self) -> Result<()> {
        self.ensure_target()?;
        self.settle();
        // The shape of what is selected depends on the block below.
        self.walk(|_, _, _, _| None::<()>);
        let Some(target) = self.gfx.target.clone() else { return Ok(()) };
        let left = self.column_x();
        unsafe {
            target.BeginDraw();
            target.Clear(Some(&colour(self.gfx.theme.page)));
        }
        self.draw_desk(&target, left);
        let mut last = self.anchor;
        self.walk(|state, index, y, _| {
            state.draw_block(&target, index, left, y);
            last = index;
            None::<()>
        });
        for strip in self.strips() {
            if let Some(brush) = self.gfx.brush(self.gfx.theme.faint) {
                let radius = STRIP.0 / 2.0;
                let bar = D2D1_ROUNDED_RECT { rect: strip.bar(), radiusX: radius, radiusY: radius };
                unsafe { target.FillRoundedRectangle(&bar, &brush) };
            }
        }
        let drawn = self.draw_editing(&target);
        unsafe { target.EndDraw(None, None)? };
        drawn?;
        if self.entries.iter().filter(|entry| entry.laid.is_some()).count() > MAX_LAID {
            let keep = self.anchor.saturating_sub(200)..last + 200;
            for (index, entry) in self.entries.iter_mut().enumerate() {
                if !keep.contains(&index) {
                    entry.laid = None;
                }
            }
        }
        Ok(())
    }

    /// What is beside the page.
    fn draw_desk(&mut self, target: &ID2D1RenderTarget, left: f32) {
        let Some((start, end)) = page_edges(self.width, left, self.column()) else { return };
        let pixel = 96.0 / self.gfx.dpi;
        let [start, end] = [start, end].map(|x| (x / pixel).round() * pixel);
        let (desk, edge) = (self.gfx.theme.desk, self.gfx.theme.edge);
        let areas = [(0.0, start, desk), (end, self.width, desk), (start - pixel, start, edge), (end, end + pixel, edge)];
        for (left, right, shade) in areas {
            if let Some(brush) = self.gfx.brush(shade) {
                let area = D2D_RECT_F { left, top: 0.0, right, bottom: self.height };
                unsafe { target.FillRectangle(&area, &brush) };
            }
        }
    }

    /// What is selected of the lines of a block that can be seen, on whole pixels.
    fn selected_rows(&self, index: usize, left: f32, top: f32) -> Vec<rounded::Row> {
        let (from, to) = ordered(self.selection);
        let Some(laid) = self.entries.get(index).and_then(|entry| entry.laid.as_ref()) else { return Vec::new() };
        if from == to || index < from.block || index > to.block {
            return Vec::new();
        }
        let (across, pixel) = (self.across_of(index), 96.0 / self.gfx.dpi);
        let snap = |at: f32| (at / pixel).round() * pixel;
        let mut rows = Vec::new();
        for (number, run) in laid.runs.iter().enumerate() {
            let here = (index, number);
            if here < (from.block, from.run) || here > (to.block, to.run) {
                continue;
            }
            let start = if here == (from.block, from.run) { from.offset as u32 } else { 0 };
            let end = if here == (to.block, to.run) { to.offset as u32 } else { u32::MAX / 2 };
            if end <= start {
                continue;
            }
            for hit in range_rects(&run.layout, start, end - start) {
                let (x, y) = (left + run.x + hit.left - across, top + run.y + hit.top);
                // The lines just outside say where the corners are.
                if y + 2.0 * hit.height > 0.0 && y - hit.height < self.height {
                    let (right, bottom) = (x + hit.width.max(4.0), y + hit.height);
                    rows.push(rounded::Row { left: snap(x), top: snap(y), right: snap(right), bottom: snap(bottom) });
                }
            }
        }
        rounded::joined(&rows)
    }

    /// The shape behind the selected text of a block.
    fn selected_shape(&self, index: usize, left: f32, top: f32) -> Option<ID2D1PathGeometry> {
        let rows = self.selected_rows(index, left, top);
        let (first, last) = (rows.first()?, rows.last()?);
        // A long listing is in several blocks, and the shape goes on in the next one.
        let goes_on = |index: usize| {
            matches!(self.doc.blocks.get(index), Some(Block { kind: Kind::Code { first: false, .. }, .. }))
        };
        let mut beside = Vec::new();
        if goes_on(index) {
            let above = self.selected_rows(index - 1, left, top - self.entries[index - 1].height);
            beside.extend(above.last().map(|row| rounded::Row { bottom: first.top, ..*row }));
        }
        if goes_on(index + 1) {
            let below = self.selected_rows(index + 1, left, top + self.entries[index].height);
            beside.extend(below.first().map(|row| rounded::Row { top: last.bottom, ..*row }));
        }
        shape(&self.gfx.d2d, &rows, &rounded::corners(&rows, &beside)).ok()
    }

    fn draw_block(&mut self, target: &ID2D1RenderTarget, index: usize, left: f32, top: f32) {
        let across = self.across_of(index);
        let selected = self.selected_shape(index, left, top);
        let State { gfx, entries, pictures, .. } = self;
        let Some(laid) = &entries[index].laid else { return };
        let shift = |r: &D2D_RECT_F| D2D_RECT_F {
            left: r.left + left,
            top: r.top + top,
            right: r.right + left,
            bottom: r.bottom + top,
        };
        unsafe {
            for fill in &laid.fills {
                let Some(brush) = gfx.brush(fill.colour) else { continue };
                let mut area = shift(&fill.rect);
                if fill.outline {
                    // Centre the line on pixels.
                    area.left += 0.5;
                    area.top += 0.5;
                    area.right -= 0.5;
                    area.bottom -= 0.5;
                }
                let rounded = D2D1_ROUNDED_RECT { rect: area, radiusX: fill.radius, radiusY: fill.radius };
                match (fill.outline, fill.radius > 0.0) {
                    (true, _) => target.DrawRoundedRectangle(&rounded, &brush, 1.0, None),
                    (false, true) => target.FillRoundedRectangle(&rounded, &brush),
                    (false, false) => target.FillRectangle(&area, &brush),
                }
            }
            if let Some(clip) = &laid.clip {
                target.PushAxisAlignedClip(&shift(clip), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            if let (Some(shape), Some(brush)) = (&selected, gfx.brush(gfx.theme.selection)) {
                target.FillGeometry(shape, &brush, None);
            }
            let write = |run: &Run, across: f32| {
                if let Some(brush) = gfx.brush(run.colour) {
                    let origin = Vector2 { x: left + run.x - across, y: top + run.y };
                    let options = D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT;
                    target.DrawTextLayout(origin, &run.layout, &brush, options);
                }
            };
            laid.runs.iter().for_each(|run| write(run, across));
            if laid.clip.is_some() {
                target.PopAxisAlignedClip();
            }
            laid.labels.iter().for_each(|run| write(run, 0.0));
            for placed in &laid.pictures {
                if let Some(Picture::Ready { pixels, bitmap }) = pictures.get_mut(&placed.key) {
                    if bitmap.is_none() {
                        *bitmap = upload(target, pixels).ok();
                    }
                    if let Some(bitmap) = bitmap {
                        let area = shift(&placed.rect);
                        let mode = D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
                        target.DrawBitmap(&*bitmap, Some(&area), 1.0, mode, None);
                    }
                }
            }
        }
    }

    /// The first block of the listing that a code block is part of.
    fn listing(&self, index: usize) -> usize {
        let continues = |index: &usize| matches!(self.doc.blocks[*index].kind, Kind::Code { first: false, .. });
        (1..=index).rev().take_while(continues).last().map_or(index, |index| index - 1)
    }

    /// How far a block is scrolled to the right.
    fn across_of(&self, index: usize) -> f32 {
        let Some(Laid { clip: Some(clip), runs, .. }) = &self.entries[index].laid else { return 0.0 };
        let across = self.across.get(&self.listing(index)).copied().unwrap_or(0.0);
        match (&self.doc.blocks[index].kind, runs.first()) {
            // Its lines may have become shorter.
            (Kind::Code { first: true, last: true, .. }, Some(run)) => {
                across.min(code_width(run) - (clip.right - clip.left)).max(0.0)
            }
            _ => across,
        }
    }

    /// The visible listings with lines that are too long.
    fn strips(&mut self) -> Vec<Strip> {
        let mut strips: Vec<Strip> = Vec::new();
        let left = self.column_x();
        let view_bottom = self.height;
        self.walk(|state, index, top, height| {
            let laid = state.entries[index].laid.as_ref()?;
            let (clip, run) = (laid.clip.as_ref()?, laid.runs.first()?);
            let (listing, across, view) = (state.listing(index), state.across_of(index), clip.right - clip.left);
            let content = code_width(run).max(across + view);
            // At the bottom of the listing, or of the window if that comes first.
            let bottom = (top + height).min(view_bottom) - STRIP.1;
            match strips.last_mut() {
                Some(strip) if strip.listing == listing => {
                    strip.content = strip.content.max(content);
                    (strip.track.top, strip.track.bottom) = (bottom - STRIP.0, bottom);
                }
                _ => {
                    let track = rect(left + clip.left, bottom - STRIP.0, view, STRIP.0);
                    strips.push(Strip { listing, track, view, content, across });
                }
            }
            None::<()>
        });
        strips.retain(|strip| strip.content > strip.view + 0.5);
        strips
    }

    /// The listing at a point that can be scrolled, for the mouse wheel.
    fn strip_at(&mut self, x: f32, y: f32) -> Option<Strip> {
        let strips = self.strips();
        let left = self.column_x();
        let listing = self.walk(|state, index, top, height| {
            if y >= top + height {
                return None;
            }
            let clip = state.entries[index].laid.as_ref().and_then(|laid| laid.clip.as_ref());
            let inside = clip.is_some_and(|clip| y >= top + clip.top && x >= left && x < left + clip.right + CODE_PAD);
            Some(inside.then(|| state.listing(index)))
        })??;
        strips.into_iter().find(|strip| strip.listing == listing)
    }

    /// The text position nearest to a point, and whether the point is on the text.
    fn locate(&mut self, x: f32, y: f32) -> Option<(Pos, bool)> {
        let left = self.column_x();
        let count = self.entries.len();
        let bottom = self.height;
        self.walk(|state, index, top, height| {
            let below = y >= top + height;
            if below && index + 1 < count && top + height <= bottom {
                return None;
            }
            let laid = state.entries[index].laid.as_ref()?;
            let (x, y) = (x - left, y - top);
            // In a table, a click belongs to the cell it is in, however little text that has.
            let cell = laid.cells.iter().position(|cell| {
                x >= cell.left && x < cell.right && y >= cell.top && y < cell.bottom
            });
            let distance = |run: &Run| {
                let size = metrics(&run.layout);
                let outside = |at: f32, start: f32, len: f32| (start - at).max(at - start - len).max(0.0);
                outside(y, run.y, size.height) * 1000.0 + outside(x, run.x, size.layoutWidth)
            };
            let nearest = laid
                .runs
                .iter()
                .enumerate()
                .filter(|(run, _)| cell.is_none_or(|cell| cell == *run))
                .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)));
            let Some((run, nearest)) = nearest else {
                return Some((Pos { block: index, run: 0, offset: 0 }, false));
            };
            let (mut trailing, mut inside) = Default::default();
            let mut hit = DWRITE_HIT_TEST_METRICS::default();
            unsafe {
                let (x, y) = (x - nearest.x + state.across_of(index), y - nearest.y);
                nearest.layout.HitTestPoint(x, y, &mut trailing, &mut inside, &mut hit).ok()?;
            }
            // On the text itself, report the character under the pointer, so links are exact.
            let after = if trailing.as_bool() { hit.length } else { 0 };
            let offset = (hit.textPosition + after) as usize;
            Some((Pos { block: index, run, offset }, inside.as_bool()))
        })
    }

    fn link_at(&mut self, x: f32, y: f32) -> Option<Arc<str>> {
        let (pos, inside) = self.locate(x, y)?;
        if !inside {
            return None;
        }
        let rich = match &self.doc.blocks[pos.block].kind {
            Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich,
            Kind::Table { rows, .. } => &rows.iter().flatten().nth(pos.run)?.rich,
            _ => return None,
        };
        let byte = byte_offset(&rich.text, pos.offset);
        // The position may be on either side of the character.
        let touches = |span: &&Span| span.range.start <= byte && byte <= span.range.end;
        rich.spans.iter().filter(touches).find_map(|span| span.link.clone())
    }

    fn word_at(&self, pos: Pos) -> (Pos, Pos) {
        let runs = runs(&self.doc.blocks[pos.block]);
        let Some(text) = runs.get(pos.run) else { return (pos, pos) };
        let byte = byte_offset(text, pos.offset);
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let start = text[..byte].trim_end_matches(word).len();
        let end = text.len() - text[byte..].trim_start_matches(word).len();
        let at = |byte: usize| Pos { offset: text[..byte].encode_utf16().count(), ..pos };
        (at(start), at(end))
    }

    fn selected_text(&self) -> String {
        let (from, to) = ordered(self.selection);
        if from == to { String::new() } else { copy_text(&self.doc.blocks, from, to) }
    }

    fn end(&self) -> Pos {
        let Some(block) = self.doc.blocks.len().checked_sub(1) else { return Pos::default() };
        let runs = runs(&self.doc.blocks[block]);
        let offset = runs.last().map_or(0, |text| text.encode_utf16().count());
        Pos { block, run: runs.len().saturating_sub(1), offset }
    }
}

impl Strip {
    fn bar(&self) -> D2D_RECT_F {
        let room = self.track.right - self.track.left;
        let width = (room * self.view / self.content).max(24.0).min(room);
        let left = self.track.left + (room - width) * self.across / (self.content - self.view);
        rect(left, self.track.top, width, self.track.bottom - self.track.top)
    }

    /// Whether a point is on the bar or beside it.
    fn holds(&self, x: f32, y: f32) -> bool {
        let track = &self.track;
        x >= track.left && x < track.right && y >= track.top - STRIP.1 && y < track.bottom + STRIP.1
    }

    fn limit(&self, across: f32) -> f32 {
        across.clamp(0.0, self.content - self.view)
    }

    /// How far to scroll so that the bar starts at `left`.
    fn for_bar(&self, left: f32) -> f32 {
        let bar = self.bar();
        let room = (self.track.right - self.track.left) - (bar.right - bar.left);
        self.limit((left - self.track.left) / room.max(1.0) * (self.content - self.view))
    }
}

/// The width of the longest line, with a little room after it.
fn code_width(run: &Run) -> f32 {
    metrics(&run.layout).widthIncludingTrailingWhitespace + 2.0
}

fn ordered((a, b): (Pos, Pos)) -> (Pos, Pos) {
    (a.min(b), a.max(b))
}

fn line(rect: D2D_RECT_F, colour: u32) -> Fill {
    Fill { rect, colour, radius: 0.0, outline: false }
}

fn with_spaces(rich: &Rich, count: usize) -> Rich {
    let mut rich = rich.clone();
    rich.text.extend(std::iter::repeat_n('\u{A0}', count));
    rich
}

fn heading_scale(level: u8) -> f32 {
    [2.0, 1.5, 1.25, 1.1, 1.0, 0.9][(level.clamp(1, 6) - 1) as usize]
}

fn image_label(image: &Image) -> String {
    let name = if image.alt.trim().is_empty() { &image.src } else { &image.alt };
    let short: String = name.chars().take(80).collect();
    format!("🖼 {short}")
}

fn upload(target: &ID2D1RenderTarget, pixels: &Pixels) -> Result<ID2D1Bitmap> {
    let properties = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    let size = D2D_SIZE_U { width: pixels.width, height: pixels.height };
    let data = Some(pixels.data.as_ptr().cast());
    unsafe { target.CreateBitmap(size, data, pixels.width * 4, &properties) }
}

impl Viewer {
    pub fn new(owner: HWND, instance: HINSTANCE, dwrite: IDWriteFactory, fonts: Fonts, code: CodeLook) -> Result<Rc<Viewer>> {
        unsafe {
            let class = WNDCLASSW {
                style: CS_DBLCLKS,
                lpfnWndProc: Some(window_procedure),
                hInstance: instance,
                lpszClassName: w!("MarkdownViewer"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let style = WS_CHILD | WS_CLIPSIBLINGS | WS_VSCROLL | WS_TABSTOP;
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("MarkdownViewer"), w!(""), style, 0, 0, 0, 0,
                Some(owner), None, Some(instance), None,
            )?;
            scroll_bar::hide_windows_bars(hwnd);
            let icons = icons::collection(&dwrite).ok();
            let state = State {
                hwnd,
                window: None,
                gfx: Gfx {
                    d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                    dwrite,
                    target: None,
                    brushes: Default::default(),
                    formats: Default::default(),
                    theme: &LIGHT,
                    zoom: 1.0,
                    dpi: 96.0,
                    fonts,
                    code,
                    icons,
                },
                doc: Default::default(),
                entries: Vec::new(),
                anchor: 0,
                offset: 0.0,
                width: 0.0,
                height: 0.0,
                widest: MAX_COLUMN,
                tallest: f32::INFINITY,
                base: None,
                pictures: HashMap::new(),
                loader: start_loader(hwnd),
                selection: Default::default(),
                selecting: false,
                pressed_link: None,
                across: HashMap::new(),
                dragging: None,
                pressed_on: 0,
                editing: None,
                old_table: None,
            };
            let viewer = Rc::new(Viewer {
                hwnd,
                bar: ScrollBar::new(owner, hwnd, hwnd, false)?,
                owner,
                state: RefCell::new(state),
                painted: std::cell::Cell::new(false),
            });
            // The window borrows the viewer; `App` keeps it alive until the program ends.
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Rc::as_ptr(&viewer) as isize);
            Ok(viewer)
        }
    }

    /// Runs `change`, then brings the scroll bar and the picture up to date.
    /// The borrow ends first because `SetScrollInfo` can call back into this window.
    fn update<R>(&self, change: impl FnOnce(&mut State) -> R) -> R {
        let (result, (position, total), height, theme, has_desk) = {
            let mut state = self.state.borrow_mut();
            let result = change(&mut state);
            let has_desk = page_edges(state.width, state.column_x(), state.column()).is_some();
            (result, state.position(), state.height, state.gfx.theme, has_desk)
        };
        let info = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_RANGE | SIF_PAGE | SIF_POS | SIF_DISABLENOSCROLL,
            nMax: total as i32,
            nPage: height.max(1.0) as u32,
            nPos: position as i32,
            ..Default::default()
        };
        unsafe {
            // Windows doesn't draw it, but still tells others about it.
            SetScrollInfo(self.hwnd, SB_VERT, &info, false);
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
        self.bar.set_look(theme, if has_desk { theme.desk } else { theme.page });
        self.bar.follow(scroll_bar::place_of(self.hwnd, SB_VERT));
        result
    }

    /// Shows a new version of the document. `prefix` and `suffix` count the unchanged blocks.
    pub fn set_document(&self, doc: Arc<Document>, prefix: usize, suffix: usize) {
        self.update(|state| {
            let (old, new) = (state.doc.blocks.len(), doc.blocks.len());
            let edited = state.editing.as_ref().map(|editing| (editing.block, editing.spaces > 0, editing.run));
            if let Some((block, spaced, run)) = edited.filter(|(block, ..)| (prefix..old - suffix).contains(block)) {
                state.lay_out_again(block, spaced.then_some(run));
            } else if prefix + suffix + 1 == old {
                // Typing in the editor changes one block at a time.
                state.lay_out_again(prefix, None);
            }
            state.doc = doc;
            let mut previous = std::mem::take(&mut state.entries);
            let tail = previous.split_off(old - suffix);
            previous.truncate(prefix);
            for index in prefix..new - suffix {
                previous.push(state.fresh_entry(index));
            }
            previous.extend(tail);
            // Spacing depends on the block above, which may have changed.
            if let Some(entry) = previous.get_mut(new - suffix) {
                entry.laid = None;
            }
            state.entries = previous;
            let is_listing = |index: usize| {
                matches!(state.doc.blocks.get(index), Some(Block { kind: Kind::Code { first: true, .. }, .. }))
            };
            state.across = std::mem::take(&mut state.across)
                .into_iter()
                .map(|(index, across)| (if index >= old - suffix { index + new - old } else { index }, across))
                .filter(|(index, _)| is_listing(*index))
                .collect();
            // At the very top, stay at the top.
            if state.anchor > 0 && state.anchor >= old - suffix {
                state.anchor = state.anchor + new - old;
            }
            if state.editing.is_some() {
                state.move_editing(old - suffix, new - suffix);
            } else if prefix != old || new != old {
                state.selection = Default::default();
            }
        });
    }

    /// Takes what it shows out, to show something else.
    pub fn put_away(&self) -> Shown {
        self.update(|state| {
            state.lose_target();
            let mut pictures = std::mem::take(&mut state.pictures);
            // Those that are on their way won't be taken when they arrive.
            pictures.retain(|_, picture| matches!(picture, Picture::Ready { .. }));
            let shown = Shown {
                doc: std::mem::take(&mut state.doc),
                base: state.base.take(),
                anchor: state.anchor,
                offset: state.offset,
                pictures,
                across: std::mem::take(&mut state.across),
            };
            state.show(Shown::default());
            shown
        })
    }

    /// Shows what was put away.
    pub fn show(&self, shown: Shown) {
        self.update(|state| state.show(shown));
    }

    /// The file is in a folder with another name now.
    pub fn set_base(&self, base: Option<PathBuf>) {
        self.update(|state| {
            if state.base != base {
                state.base = base;
                // Those that are on their way are looked for again.
                state.pictures.retain(|_, picture| matches!(picture, Picture::Ready { .. }));
                state.relayout();
            }
        });
    }

    /// Starts afresh for another file.
    pub fn reset(&self, base: Option<PathBuf>) {
        self.update(|state| {
            state.base = base;
            state.pictures.clear();
            state.across.clear();
            state.editing = None;
            (state.anchor, state.offset) = (0, 0.0);
            state.selection = Default::default();
            state.relayout();
        });
    }

    pub fn set_look(&self, theme: &'static Theme, fonts: Fonts, code: CodeLook, zoom: f32) {
        self.update(|state| {
            if state.gfx.fonts != fonts {
                state.gfx.fonts = fonts;
                state.gfx.formats.borrow_mut().clear();
            }
            state.gfx.theme = theme;
            state.gfx.code = code;
            state.gfx.zoom = zoom;
            state.relayout();
        });
    }

    /// Scrolls so that source byte `byte` is `fraction` of the way down the view.
    pub fn show_source(&self, byte: usize, fraction: f32) {
        self.update(|state| {
            if let Some((index, through)) = block_at(&state.doc.blocks, byte) {
                state.anchor = index;
                state.offset = state.measure(index) * through - fraction * state.height;
                state.settle();
            }
        });
    }

    /// Where the block at the upper edge starts in the source.
    pub fn first_shown(&self) -> usize {
        let state = self.state.borrow();
        state.doc.blocks.get(state.anchor).map_or(0, |block| block.src.start)
    }

    /// The source byte shown `fraction` of the way down, where `fraction` is how far
    /// the preview is scrolled. The inverse of `show_source`.
    pub fn source_position(&self) -> Option<(usize, f32)> {
        let mut state = self.state.borrow_mut();
        let (position, total) = state.position();
        let fraction = (position / (total - state.height).max(1.0)).clamp(0.0, 1.0);
        let y = fraction * state.height;
        let found = state.walk(|_, index, top, height| {
            (y < top + height).then(|| (index, ((y - top) / height).clamp(0.0, 1.0)))
        });
        let (index, through) = found.or(state.entries.len().checked_sub(1).map(|last| (last, 1.0)))?;
        let src = &state.doc.blocks[index].src;
        Some((src.start + (src.len() as f32 * through) as usize, fraction))
    }

    pub fn go_to_anchor(&self, name: &str) -> bool {
        let target = |block: &Block| match &block.kind {
            Kind::Heading { slug, .. } if slug.eq_ignore_ascii_case(name) => true,
            _ => block.containers.iter().any(|container| match container {
                Container::Item { marker: Some(Marker::Footnote(label)) } => {
                    name.strip_prefix("fn-") == Some(label)
                }
                _ => false,
            }),
        };
        let index = self.state.borrow().doc.blocks.iter().position(target);
        if let Some(index) = index {
            self.update(|state| {
                (state.anchor, state.offset) = (index, 0.0);
                state.settle();
            });
            self.scrolled();
        }
        index.is_some()
    }

    pub fn has_selection(&self) -> bool {
        let selection = self.state.borrow().selection;
        selection.0 != selection.1
    }

    pub fn selected_text(&self) -> String {
        self.state.borrow().selected_text()
    }

    pub fn select_all(&self) {
        self.update(|state| state.selection = (Pos::default(), state.end()));
    }

    fn scrolled(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.owner), WM_VIEWER_SCROLLED, WPARAM(0), LPARAM(0));
        }
    }

    fn scroll_by(&self, distance: f32) {
        self.update(|state| {
            state.offset += distance;
            state.settle();
        });
        self.scrolled();
    }

    /// Scrolls the listing under the mouse sideways. Returns false if there is nothing to scroll.
    fn scroll_across(&self, lparam: LPARAM, distance: f32) -> bool {
        let mut point = POINT { x: lparam.0 as i16 as i32, y: (lparam.0 >> 16) as i16 as i32 };
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut point);
        }
        let scale = 96.0 / self.state.borrow().gfx.dpi;
        self.update(|state| {
            let Some(strip) = state.strip_at(point.x as f32 * scale, point.y as f32 * scale) else { return false };
            state.across.insert(strip.listing, strip.limit(strip.across + distance));
            true
        })
    }

    fn point(&self, lparam: LPARAM) -> (f32, f32) {
        let scale = 96.0 / self.state.borrow().gfx.dpi;
        (lparam.0 as i16 as f32 * scale, (lparam.0 >> 16) as i16 as f32 * scale)
    }

    fn message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let hwnd = self.hwnd;
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                unsafe { BeginPaint(hwnd, &mut paint) };
                let mut again = false;
                if let Ok(mut state) = self.state.try_borrow_mut() {
                    // The graphics device can disappear, for example after a driver update.
                    if state.draw().is_err() {
                        state.lose_target();
                        again = true;
                    } else if !state.entries.is_empty() {
                        self.painted.set(true);
                    }
                }
                unsafe {
                    let _ = EndPaint(hwnd, &paint);
                    if again {
                        SetTimer(Some(hwnd), 1, 100, None);
                    }
                }
            }
            WM_TIMER if wparam.0 == BLINK => self.blink(),
            WM_SETFOCUS | WM_KILLFOCUS => {
                if let Ok(state) = self.state.try_borrow()
                    && state.editing.is_some()
                {
                    unsafe {
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
                return None;
            }
            WM_IME_STARTCOMPOSITION => {
                if let Some(place) = self.caret_place() {
                    unsafe {
                        let context = ImmGetContext(hwnd);
                        let form = COMPOSITIONFORM {
                            dwStyle: CFS_POINT,
                            ptCurrentPos: POINT { x: place.left, y: place.top },
                            ..Default::default()
                        };
                        let _ = ImmSetCompositionWindow(context, &form);
                        let _ = ImmReleaseContext(hwnd, context);
                    }
                }
                return None;
            }
            WM_TIMER => unsafe {
                let _ = KillTimer(Some(hwnd), wparam.0);
                let _ = InvalidateRect(Some(hwnd), None, false);
            },
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_SIZE => {
                let (width, height) = (lparam.0 as u32 & 0xFFFF, lparam.0 as u32 >> 16);
                let Ok(mut state) = self.state.try_borrow_mut() else { return Some(LRESULT(0)) };
                let dpi = unsafe { GetDpiForWindow(hwnd) } as f32;
                if dpi != state.gfx.dpi {
                    state.lose_target();
                    state.gfx.dpi = dpi;
                }
                if let Some(target) = &state.window {
                    let size = D2D_SIZE_U { width: width.max(1), height: height.max(1) };
                    if unsafe { target.Resize(&size) }.is_err() {
                        state.lose_target();
                    }
                }
                drop(state);
                self.update(|state| {
                    let column = state.column();
                    state.width = width as f32 * 96.0 / dpi;
                    state.height = height as f32 * 96.0 / dpi;
                    if state.column() != column {
                        // Keep the same text at the top while its height changes.
                        let through = state.entries.get(state.anchor).map(|entry| state.offset / entry.height);
                        state.relayout();
                        if let (Some(through), true) = (through, state.height > 0.0) {
                            let height = state.measure(state.anchor);
                            state.offset = through * height;
                        }
                    }
                });
            }
            WM_VSCROLL => {
                let page = self.state.borrow().height * 0.9;
                match SCROLLBAR_COMMAND((wparam.0 & 0xFFFF) as i32) {
                    SB_LINEUP => self.scroll_by(-48.0),
                    SB_LINEDOWN => self.scroll_by(48.0),
                    SB_PAGEUP => self.scroll_by(-page),
                    SB_PAGEDOWN => self.scroll_by(page),
                    SB_THUMBTRACK | SB_THUMBPOSITION => {
                        let mut info = SCROLLINFO {
                            cbSize: size_of::<SCROLLINFO>() as u32,
                            fMask: SIF_TRACKPOS,
                            ..Default::default()
                        };
                        unsafe {
                            let _ = GetScrollInfo(hwnd, SB_VERT, &mut info);
                        }
                        self.update(|state| state.jump(info.nTrackPos as f32));
                        self.scrolled();
                    }
                    _ => {}
                }
            }
            WM_BAR_MOVED => {
                self.update(|state| state.jump(wparam.0 as f32));
                self.scrolled();
            }
            WM_MOUSEWHEEL => {
                let notches = (wparam.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32;
                if wparam.0 as u32 & MK_CONTROL_BIT != 0 {
                    let direction = WPARAM(if notches > 0.0 { 1 } else { 0 });
                    unsafe {
                        let _ = PostMessageW(Some(self.owner), WM_VIEWER_ZOOM, direction, LPARAM(0));
                    }
                } else if wparam.0 as u32 & MK_SHIFT_BIT != 0 && self.scroll_across(lparam, -notches * 96.0) {
                    // Done.
                } else {
                    let mut lines = 3u32;
                    unsafe {
                        let _ = SystemParametersInfoW(
                            SPI_GETWHEELSCROLLLINES, 0, Some(&raw mut lines as _),
                            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                        );
                    }
                    // `u32::MAX` means "one screen at a time".
                    let step = if lines > 100 { self.state.borrow().height * 0.9 } else { lines as f32 * 32.0 };
                    self.scroll_by(-notches * step);
                }
            }
            WM_MOUSEHWHEEL => {
                let notches = (wparam.0 >> 16) as i16 as f32 / WHEEL_DELTA as f32;
                self.scroll_across(lparam, notches * 96.0);
            }
            WM_KEYDOWN => {
                let control = unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                let page = self.state.borrow().height * 0.9;
                let key = VIRTUAL_KEY(wparam.0 as u16);
                // Other keys belong to the text.
                if self.state.borrow().editing.is_some() && key != VK_PRIOR && key != VK_NEXT {
                    return None;
                }
                match key {
                    VK_UP => self.scroll_by(-48.0),
                    VK_DOWN => self.scroll_by(48.0),
                    VK_PRIOR => self.scroll_by(-page),
                    VK_NEXT | VK_SPACE => self.scroll_by(page),
                    VK_HOME => {
                        self.update(|state| state.jump(0.0));
                        self.scrolled();
                    }
                    VK_END => {
                        self.update(|state| state.jump(f32::MAX));
                        self.scrolled();
                    }
                    VK_A if control => self.select_all(),
                    VK_C if control => crate::clipboard::copy(hwnd, &self.selected_text()),
                    _ => return None,
                }
            }
            // The owner knows whether there is a caret to type at.
            WM_CHAR => unsafe {
                SendMessageW(self.owner, WM_VIEWER_TYPED, Some(wparam), None);
            },
            WM_LBUTTONDOWN => {
                unsafe {
                    let _ = SetFocus(Some(hwnd));
                    SetCapture(hwnd);
                }
                self.about_to_press();
                let (x, y) = self.point(lparam);
                let extend = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
                let button = self.state.borrow_mut().button_at(x, y);
                if let Some(index) = button {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.button_pressed(index);
                    return Some(LRESULT(0));
                }
                if self.state.borrow_mut().on_bar(x, y) {
                    return Some(LRESULT(0));
                }
                let on = self.state.borrow_mut().pressed_at(x, y);
                let follow = on != PRESSED_TEXT || unsafe { GetKeyState(VK_CONTROL.0 as i32) } < 0;
                self.update(|state| {
                    state.pressed_on = on;
                    if let Some(strip) = state.strips().into_iter().find(|strip| strip.holds(x, y)) {
                        let bar = strip.bar();
                        let on_bar = x >= bar.left && x < bar.right;
                        // A click beside the bar brings its middle there.
                        let taken = if on_bar { x - bar.left } else { (bar.right - bar.left) / 2.0 };
                        state.dragging = Some((strip.listing, taken));
                        state.across.insert(strip.listing, strip.for_bar(x - taken));
                        return;
                    }
                    // In text that can be edited, a click is for typing. Ctrl opens the link.
                    state.pressed_link = if follow { state.link_at(x, y) } else { None };
                    if let Some((pos, _)) = state.locate(x, y) {
                        state.selection.1 = pos;
                        if !extend {
                            state.selection.0 = pos;
                        }
                        state.selecting = true;
                    }
                });
                // The scroll bar of a listing doesn't move the caret. For a title the click has to be over: it
                // can add a line, which would move what the mouse is on.
                if self.state.borrow().dragging.is_none() && on != PRESSED_TITLE {
                    self.pressed(on);
                }
            }
            WM_LBUTTONDBLCLK => {
                self.about_to_press();
                let (x, y) = self.point(lparam);
                if self.state.borrow_mut().strips().iter().any(|strip| strip.holds(x, y)) {
                    // Two quick clicks on the scroll bar of a listing.
                    unsafe {
                        SendMessageW(hwnd, WM_LBUTTONDOWN, Some(wparam), Some(lparam));
                    }
                    return Some(LRESULT(0));
                }
                let button = self.state.borrow_mut().button_at(x, y);
                if let Some(index) = button {
                    self.button_pressed(index);
                    return Some(LRESULT(0));
                }
                if self.state.borrow_mut().on_bar(x, y) {
                    return Some(LRESULT(0));
                }
                if self.state.borrow_mut().pressed_at(x, y) == PRESSED_TITLE {
                    // The first of the two clicks has put the caret in the alert.
                    return Some(LRESULT(0));
                }
                self.update(|state| {
                    if let Some((pos, _)) = state.locate(x, y) {
                        state.selection = state.word_at(pos);
                    }
                });
                let on = self.state.borrow_mut().pressed_at(x, y);
                self.pressed(on);
            }
            WM_RBUTTONDOWN => {
                unsafe {
                    let _ = SetFocus(Some(hwnd));
                }
                self.about_to_press();
                // The menu is about the text under the mouse, and about the selection if that is there.
                let (x, y) = self.point(lparam);
                if self.state.borrow_mut().on_bar(x, y) {
                    return Some(LRESULT(0));
                }
                let pressed = {
                    let mut state = self.state.borrow_mut();
                    let on = state.pressed_at(x, y);
                    let (a, b) = ordered(state.selection);
                    let cell = state.cell_at(x, y);
                    let pos = state.locate(x, y).map(|(pos, _)| pos);
                    let in_cell = cell == Some((a.block, a.run)) && cell == Some((b.block, b.run));
                    let is_inside = in_cell || pos.is_some_and(|pos| a <= pos && pos <= b);
                    if a != b && on != PRESSED_BELOW && is_inside {
                        None
                    } else {
                        if let Some(pos) = pos.filter(|_| matches!(on, PRESSED_TEXT | PRESSED_TITLE)) {
                            state.selection = (pos, pos);
                        }
                        Some(on)
                    }
                };
                if let Some(on) = pressed {
                    self.pressed(on);
                }
            }
            WM_MOUSELEAVE => self.hover(-1.0, -1.0),
            WM_MOUSEMOVE => {
                let (x, y) = self.point(lparam);
                self.hover(x, y);
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                unsafe {
                    let _ = TrackMouseEvent(&mut track);
                }
                let dragging = self.state.borrow().dragging;
                if let Some((listing, taken)) = dragging {
                    let (x, _) = self.point(lparam);
                    self.update(|state| {
                        if let Some(strip) = state.strips().into_iter().find(|strip| strip.listing == listing) {
                            state.across.insert(listing, strip.for_bar(x - taken));
                        }
                    });
                } else if self.state.borrow().selecting {
                    let (x, y) = self.point(lparam);
                    let height = self.state.borrow().height;
                    if y < 0.0 || y > height {
                        self.scroll_by(if y < 0.0 { y } else { y - height });
                    }
                    self.update(|state| {
                        if let Some((pos, _)) = state.locate(x, y.clamp(0.0, height)) {
                            state.selection.1 = pos;
                        }
                    });
                }
            }
            WM_LBUTTONUP => {
                let (x, y) = self.point(lparam);
                let selected = {
                    let state = self.state.borrow();
                    state.selecting && (state.selection.0 != state.selection.1 || state.pressed_on == PRESSED_TITLE)
                };
                if selected {
                    let on = self.state.borrow().pressed_on;
                    self.pressed(on);
                }
                let link = {
                    let mut state = self.state.borrow_mut();
                    state.selecting = false;
                    let dragged = state.dragging.take().is_some();
                    let pressed = state.pressed_link.take();
                    let clicked = !dragged && state.selection.0 == state.selection.1;
                    pressed.filter(|link| clicked && state.link_at(x, y).as_ref() == Some(link))
                };
                unsafe {
                    let _ = ReleaseCapture();
                    if let Some(link) = link {
                        let link = Box::into_raw(Box::new(link.to_string()));
                        let _ = PostMessageW(Some(self.owner), WM_VIEWER_LINK, WPARAM(0), LPARAM(link as isize));
                    }
                }
            }
            WM_CAPTURECHANGED => {
                let mut state = self.state.borrow_mut();
                state.selecting = false;
                state.dragging = None;
            }
            WM_SETCURSOR if lparam.0 as u32 & 0xFFFF == HTCLIENT => {
                let mut point = POINT::default();
                let cursor = unsafe {
                    let _ = GetCursorPos(&mut point);
                    let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut point);
                    let (x, y) = self.point(LPARAM((point.y << 16 | point.x & 0xFFFF) as isize));
                    let mut state = self.state.borrow_mut();
                    let on_bar = state.on_bar(x, y);
                    let on = if on_bar { 0 } else { state.pressed_at(x, y) };
                    let follow = on != PRESSED_TEXT || GetKeyState(VK_CONTROL.0 as i32) < 0;
                    let on_link = !on_bar && follow && state.link_at(x, y).is_some();
                    let on_strip = state.strips().iter().any(|strip| strip.holds(x, y));
                    let on_text = on != 0 || !on_strip && !on_bar && state.locate(x, y).is_some_and(|(_, inside)| inside);
                    LoadCursorW(None, if on_link { IDC_HAND } else if on_text { IDC_IBEAM } else { IDC_ARROW })
                };
                unsafe { SetCursor(cursor.ok()) };
                return Some(LRESULT(1));
            }
            WM_IMAGE_READY => {
                let (src, path, pixels) = *unsafe { Box::from_raw(lparam.0 as *mut BoxedImage) };
                self.update(|state| {
                    let is_here = image_path(state.base.as_deref(), &src).as_ref() == Some(&path);
                    if !is_here || !state.pictures.contains_key(&src) {
                        return; // Belongs to a file that is no longer open, or in another tab.
                    }
                    let picture = pixels.map_or(Picture::Failed, |pixels| Picture::Ready { pixels, bitmap: None });
                    state.pictures.insert(src.clone(), picture);
                    let shows = |rich: &Rich| rich.images.iter().any(|image| image.src == src);
                    for (block, entry) in state.doc.blocks.iter().zip(&mut state.entries) {
                        let affected = match &block.kind {
                            Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => shows(rich),
                            Kind::Table { rows, .. } => rows.iter().flatten().any(|cell| shows(&cell.rich)),
                            _ => false,
                        };
                        if affected {
                            entry.laid = None;
                        }
                    }
                });
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    pub fn paint_now(&self) {
        unsafe {
            let _ = UpdateWindow(self.hwnd);
        }
    }
}

const MK_CONTROL_BIT: u32 = 8;
const MK_SHIFT_BIT: u32 = 4;

fn start_loader(hwnd: HWND) -> Sender<(String, PathBuf)> {
    let (sender, receiver) = channel::<(String, PathBuf)>();
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for (src, path) in receiver {
            let pixels = decode(&path).ok();
            let result: Box<BoxedImage> = Box::new((src, path, pixels));
            let result = Box::into_raw(result);
            let window = Some(HWND(window as _));
            unsafe {
                if PostMessageW(window, WM_IMAGE_READY, WPARAM(0), LPARAM(result as isize)).is_err() {
                    drop(Box::from_raw(result));
                }
            }
        }
    });
    sender
}

extern "system" fn window_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let viewer = unsafe { (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Viewer).as_ref() };
    viewer
        .and_then(|viewer| viewer.message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_has_no_space_above_it() {
        let doc = crate::printing::plain_document("one\ntwo");
        assert_eq!(gap(None, &doc.blocks[0]), 0.0);
    }

    #[test]
    fn the_page_has_a_desk_only_where_there_is_room() {
        // The column is in the middle, so both sides are the same.
        assert_eq!(page_edges(1160.0, 150.0, 860.0), Some((102.0, 1058.0)));
        assert_eq!(page_edges(988.0, 64.0, 860.0), Some((16.0, 972.0)));
        assert_eq!(page_edges(986.0, 63.0, 860.0), None);
        assert_eq!(page_edges(400.0, 32.0, 336.0), None);
    }
}
