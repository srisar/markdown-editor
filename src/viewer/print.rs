//! Drawing a document on paper, with the layout of the preview.
use std::sync::mpsc::channel;

use mdcore::pages::{Piece, Slice, paginate};

use super::*;

/// A sheet of paper, in units of 1/96 inch.
#[derive(Clone, Copy, Debug)]
pub struct Paper {
    pub width: f32,
    pub height: f32,
}

/// What to print, and how it looks.
pub struct Print {
    pub doc: Document,
    /// The folder of the document, for its pictures.
    pub base: Option<PathBuf>,
    pub fonts: Fonts,
    pub code: CodeLook,
    /// Whether it is only text, which has no box around it.
    pub is_plain: bool,
    /// Shown at the bottom of each page.
    pub title: String,
}

/// The space around the text.
const MARGIN: f32 = 72.0;
/// From the bottom of the paper to the line with the page number.
const FOOTER: f32 = 48.0;
const FOOTER_SIZE: f32 = 11.0;

/// Draws all pages, each into a list of commands that `add` gets.
pub fn draw_pages(
    context: &ID2D1DeviceContext, dwrite: IDWriteFactory, print: Print, paper: Paper,
    mut add: impl FnMut(&ID2D1CommandList) -> Result<()>,
) -> Result<usize> {
    let title = print.title.clone();
    let mut state = State::for_print(context, dwrite, print, paper)?;
    let room = (paper.height - 2.0 * MARGIN).max(100.0);
    let pieces: Vec<Piece> = (0..state.entries.len()).map(|index| state.piece(index)).collect();
    let pages = paginate(&pieces, room);
    // An empty document is one empty page.
    let count = pages.len().max(1);
    for number in 1..=count {
        let slices = pages.get(number - 1).map_or(&[][..], |page| page);
        unsafe {
            let list = context.CreateCommandList()?;
            context.SetTarget(&list);
            context.BeginDraw();
            state.draw_page(slices, paper);
            state.draw_footer(&title, number, count, paper)?;
            context.EndDraw(None, None)?;
            context.SetTarget(None);
            list.Close()?;
            add(&list)?;
        }
    }
    Ok(count)
}

impl State {
    fn for_print(context: &ID2D1DeviceContext, dwrite: IDWriteFactory, print: Print, paper: Paper) -> Result<State> {
        let icons = icons::collection(&dwrite).ok();
        // Nothing is loaded later: all pictures have to be there now.
        let (loader, _) = channel();
        let mut state = State {
            hwnd: HWND::default(),
            window: None,
            gfx: Gfx {
                d2d: unsafe { context.GetFactory()? },
                dwrite,
                target: Some(context.cast()?),
                brushes: Default::default(),
                formats: Default::default(),
                theme: if print.is_plain { &PAPER } else { &LIGHT },
                zoom: 1.0,
                dpi: 96.0,
                fonts: print.fonts,
                code: print.code,
                icons,
            },
            doc: Arc::new(print.doc),
            entries: Vec::new(),
            anchor: 0,
            offset: 0.0,
            width: (paper.width - 2.0 * MARGIN).max(100.0) + 2.0 * SIDE,
            height: paper.height,
            // The margins of the paper are enough.
            widest: f32::INFINITY,
            base: print.base,
            pictures: HashMap::new(),
            loader,
            selection: Default::default(),
            selecting: false,
            pressed_link: None,
            across: HashMap::new(),
            dragging: None,
            pressed_on: 0,
            editing: None,
            old_table: None,
        };
        for block in &state.doc.blocks {
            let images: Vec<&Image> = match &block.kind {
                Kind::Paragraph(rich) | Kind::Heading { text: rich, .. } => rich.images.iter().collect(),
                Kind::Table { rows, .. } => rows.iter().flatten().flat_map(|cell| &cell.rich.images).collect(),
                _ => continue,
            };
            for image in images {
                if !state.pictures.contains_key(&image.src) {
                    let path = image_path(state.base.as_deref(), &image.src);
                    let pixels = path.and_then(|path| images::decode(&path).ok());
                    let picture = pixels.map_or(Picture::Failed, |pixels| Picture::Ready { pixels, bitmap: None });
                    state.pictures.insert(image.src.clone(), picture);
                }
            }
        }
        state.relayout();
        Ok(state)
    }

    /// The size of a block, and where it can go on on another page.
    fn piece(&mut self, index: usize) -> Piece {
        let height = self.measure(index);
        let block = &self.doc.blocks[index];
        let previous = index.checked_sub(1).map(|index| &self.doc.blocks[index]);
        let gap = gap(previous, block).min(height);
        let keep = matches!(block.kind, Kind::Heading { .. } | Kind::AlertTitle(_));
        let mut breaks = Vec::new();
        if let Some(laid) = &self.entries[index].laid {
            if laid.cells.is_empty() {
                for run in &laid.runs {
                    breaks.extend(line_tops(&run.layout).into_iter().skip(1).map(|top| run.y + top));
                }
            } else {
                // Between rows, but not right below the titles of the columns.
                let mut tops: Vec<f32> = laid.cells.iter().map(|cell| cell.top).collect();
                tops.dedup();
                breaks.extend(tops.into_iter().skip(2));
            }
        }
        Piece { height, gap, breaks, keep }
    }

    fn draw_page(&mut self, slices: &[Slice], paper: Paper) {
        let Some(target) = self.gfx.target.clone() else { return };
        for slice in slices {
            let top = MARGIN + slice.y;
            unsafe {
                let clip = D2D_RECT_F { left: 0.0, top, right: paper.width, bottom: top + slice.to - slice.from };
                target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                self.draw_block(&target, slice.piece, MARGIN, top - slice.from);
                target.PopAxisAlignedClip();
            }
        }
    }

    fn draw_footer(&mut self, title: &str, number: usize, count: usize, paper: Paper) -> Result<()> {
        let (Some(target), Some(brush)) = (self.gfx.target.clone(), self.gfx.brush(self.gfx.theme.muted)) else {
            return Ok(());
        };
        let width = paper.width - 2.0 * MARGIN;
        let page = self.gfx.plain(&format!("{number} / {count}"), FOOTER_SIZE, false, false, width)?;
        let name = self.gfx.plain(title, FOOTER_SIZE, false, false, (width - 80.0).max(10.0))?;
        let origin = Vector2 { x: MARGIN, y: paper.height - FOOTER };
        unsafe {
            page.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
            name.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let sign = self.gfx.dwrite.CreateEllipsisTrimmingSign(&name)?;
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            name.SetTrimming(&trimming, &sign)?;
            target.DrawTextLayout(origin, &page, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            target.DrawTextLayout(origin, &name, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
        }
        Ok(())
    }
}

fn line_tops(layout: &IDWriteTextLayout) -> Vec<f32> {
    let mut count = 0;
    let mut lines = vec![DWRITE_LINE_METRICS::default(); metrics(layout).lineCount as usize];
    unsafe {
        let _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
    }
    let next = |top: &mut f32, line: &DWRITE_LINE_METRICS| {
        let start = *top;
        *top += line.height;
        Some(start)
    };
    lines.iter().scan(0.0, next).collect()
}
