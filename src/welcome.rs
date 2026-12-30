//! The tour that a new user sees once: what the program can do, on a few pages with a picture each. The pictures are
//! drawn here, so that they have the colours of the theme and are sharp everywhere.
use std::cell::{Cell, RefCell};

use mdcore::settings::{Accent, Settings, ToolbarStyle};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result};

use crate::canvas::{Canvas, Round, inside};
use crate::commands as cmd;
use crate::default_app;
use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::gloss;
use crate::icons;
use crate::menu::Look;
use crate::picker::name_window;
use crate::settings_window::{ACCENTS, STYLES, THEMES};
use crate::theme::{self, Theme};

const WIDTH: i32 = 600;
const HEIGHT: i32 = 390;
const PAD: i32 = 22;
/// The height of the pictures, and the row of buttons at the bottom.
const PICTURE: i32 = 226;
const BUTTONS: i32 = HEIGHT - 16 - FIELD;
const BUTTON: i32 = 106;
/// A dot for each page, and from one to the next.
const DOT: i32 = 8;
const DOTS_APART: i32 = 17;

/// The frames in a picture: their top and height, and the first line of text in one.
const TOP: i32 = 20;
const TALL: i32 = PICTURE - 2 * TOP;
const FIRST: i32 = TOP + 10;

/// On the page with the looks: where the names are, and what can be chosen.
const NAMES: i32 = 44;
const CHOICES: i32 = 116;
const ROWS: [i32; 3] = [28, 74, 122];
const SAMPLE_WIDTH: i32 = 56;

/// On the last page.
const START_LEFT: i32 = 118;
const START_HEIGHT: i32 = 38;

struct Page {
    title: &'static str,
    /// What is said about it, in two lines.
    lines: [&'static str; 2],
    /// The words on the button that goes on.
    next: &'static str,
}

const PAGES: [Page; 6] = [
    Page {
        title: "Welcome to Stryk",
        lines: ["Instant editing. Zero friction.", "Take a quick look around, or press Skip and start right away."],
        next: "Take a look",
    },
    Page {
        title: "Pick your look",
        lines: [
            "Everything changes at once, also behind this window.",
            "You can change it later in the settings, on the Theme page.",
        ],
        next: "Next",
    },
    Page {
        title: "Write markdown your way",
        lines: [
            "Type in the text, or right in the preview: tables, lists and code too.",
            "Both sides always say the same.",
        ],
        next: "Next",
    },
    Page {
        title: "At home with code and text",
        lines: [
            "Source code has its colours, with line numbers and matching brackets.",
            "The minimap takes you to any place in a long file.",
        ],
        next: "Next",
    },
    Page {
        title: "Open a folder, find anything",
        lines: [
            "The explorer shows the files of a folder, and each one opens in a tab.",
            "Ctrl+Shift+F searches all of them at once.",
        ],
        next: "Next",
    },
    Page {
        title: "Ready when you are",
        lines: ["You find this tour again in the Help menu.", "The whole guide is there too, or press F1."],
        next: "Start writing",
    },
];
const LOOKS: usize = 1;
const LAST: usize = PAGES.len() - 1;

/// What one can do on the last page. The first ones close the tour.
const STARTS: [(&str, &str, &str); 4] = [
    (icons::FOLDER_OPEN, "Open a folder", "Ctrl+Shift+O"),
    (icons::NEW, "Start a new file", "Ctrl+N"),
    (icons::HELP, "Read the guide", "F1"),
    (icons::MARKDOWN, "Open markdown and text files with Stryk…", ""),
];
const COMMANDS: [u16; 3] = [cmd::OPEN_FOLDER, cmd::NEW, cmd::HELP];

/// Control numbers; the last ones are for `THEMES`, `STYLES`, `ACCENTS` and `STARTS`.
const BACK: i32 = 10;
const NEXT: i32 = 11;
const THEME: i32 = 20;
const STYLE: i32 = 30;
const SAMPLE: i32 = 40;
const START: i32 = 60;

struct Tour<'a> {
    page: Cell<usize>,
    settings: RefCell<Settings>,
    apply: &'a dyn Fn(&Settings),
    /// What to do once the tour is closed.
    chosen: Cell<Option<u16>>,
    /// The controls that are only on one page.
    controls: Vec<(usize, HWND)>,
    /// The title and the lines below it.
    texts: [HWND; 3],
    logo: HICON,
    fonts: Fonts,
}

struct Fonts {
    name: HFONT,
    title: HFONT,
    strong: HFONT,
    code: HFONT,
}

impl Fonts {
    fn new(look: &Look, code: &str) -> Fonts {
        let mut plain = LOGFONTW::default();
        unsafe { GetObjectW(look.text.into(), size_of::<LOGFONTW>() as i32, Some((&raw mut plain).cast())) };
        let font = |percent: i32, weight: FONT_WEIGHT, name: Option<&str>| {
            let mut font = LOGFONTW { lfHeight: plain.lfHeight * percent / 100, lfWeight: weight.0 as i32, ..plain };
            if let Some(name) = name {
                font.lfFaceName = [0; 32];
                for (slot, unit) in font.lfFaceName.iter_mut().zip(name.encode_utf16().take(31)) {
                    *slot = unit;
                }
            }
            unsafe { CreateFontIndirectW(&font) }
        };
        Fonts {
            name: font(225, FW_SEMIBOLD, None),
            title: font(150, FW_SEMIBOLD, None),
            strong: font(100, FW_SEMIBOLD, None),
            code: font(100, FW_NORMAL, Some(code)),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        for font in [self.name, self.title, self.strong, self.code] {
            let _ = unsafe { DeleteObject(font.into()) };
        }
    }
}

/// Shows the tour until it is closed, and returns the command that was chosen on its last page. `code` is the font
/// for source code.
pub fn show(
    owner: HWND, look: Look, settings: &Settings, code: &str, apply: &dyn Fn(&Settings),
) -> Result<Option<u16>> {
    let dialog = Dialog::new(owner, look, "Welcome to Stryk", WIDTH, HEIGHT)?;
    let fonts = Fonts::new(&dialog.look, code);

    let mut controls = Vec::new();
    let mut left = CHOICES;
    for (id, (name, _)) in (THEME..).zip(THEMES) {
        let width = dialog.width_of(name) + 28;
        controls.push((LOOKS, dialog.button(id, name, left, ROWS[0], width)?));
        left += width + 8;
    }
    left = CHOICES;
    for (id, (name, _)) in (STYLE..).zip(STYLES) {
        let width = dialog.width_of(name) + 28;
        controls.push((LOOKS, dialog.button(id, name, left, ROWS[1], width)?));
        left += width + 8;
    }
    for (index, name) in (0..).zip(ACCENTS) {
        let area = [CHOICES - 7 + index * SAMPLE_WIDTH, ROWS[2], SAMPLE_WIDTH, 58];
        controls.push((LOOKS, dialog.sample(SAMPLE + index, name, area)?));
    }
    for (index, (_, name, _)) in (0..).zip(STARTS) {
        let area = [START_LEFT, TOP + 2 + index * (START_HEIGHT + 8), WIDTH - 2 * START_LEFT, START_HEIGHT];
        controls.push((LAST, dialog.sample(START + index, name, area)?));
    }

    let wide = WIDTH - 2 * PAD;
    let title = dialog.heading("", PAD, PICTURE + 14, wide, 28)?;
    unsafe { SendMessageW(title, WM_SETFONT, Some(WPARAM(fonts.title.0 as usize)), None) };
    let texts = [title, dialog.help("", PAD, PICTURE + 46, wide, 20)?, dialog.help("", PAD, PICTURE + 67, wide, 20)?];

    dialog.button(IDCANCEL.0, "Skip", PAD, BUTTONS, 78)?;
    dialog.button(BACK, "Back", WIDTH - PAD - BUTTON - 8 - 78, BUTTONS, 78)?;
    let next = dialog.button(NEXT, "", WIDTH - PAD - BUTTON, BUTTONS, BUTTON)?;

    let tour = Tour {
        page: Cell::new(0),
        settings: RefCell::new(settings.clone()),
        apply,
        chosen: Cell::new(None),
        controls,
        texts,
        logo: icons::program(dialog.look.scale(104)).unwrap_or_default(),
        fonts,
    };
    tour.show_page(&dialog, 0);
    tour.name_choices(&dialog);
    dialog.run(&tour, next);
    // Its texts have fonts of the tour.
    drop(dialog);
    let _ = unsafe { DestroyIcon(tour.logo) };
    Ok(tour.chosen.get())
}

impl Tour<'_> {
    fn show_page(&self, dialog: &Dialog, page: usize) {
        self.page.set(page);
        let Page { title, lines, next } = &PAGES[page];
        let show = |control: HWND, is_shown: bool| unsafe {
            if !is_shown && GetFocus() == control {
                // The keyboard would stay with a button that nobody sees.
                let _ = SetFocus(Some(dialog.control(NEXT)));
            }
            let _ = ShowWindow(control, if is_shown { SW_SHOW } else { SW_HIDE });
        };
        for (control, text) in self.texts.iter().zip([title, &lines[0], &lines[1]]) {
            set_text(*control, text);
        }
        set_text(dialog.control(NEXT), next);
        for (on, control) in &self.controls {
            show(*control, *on == page);
        }
        show(dialog.control(IDCANCEL.0), page < LAST);
        show(dialog.control(BACK), page > 0);
        dialog.redraw();
    }

    fn change(&self, dialog: &Dialog, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings.borrow_mut());
        let settings = self.settings.borrow().clone();
        (self.apply)(&settings);
        dialog.set_theme(theme::of(settings.theme));
        dialog.set_glossy(settings.toolbar_style == ToolbarStyle::Glossy);
        dialog.set_colour(settings.accent());
        self.name_choices(dialog);
    }

    /// Whether something on the page with the looks is what the settings say.
    fn is_chosen(&self, id: i32) -> bool {
        let settings = self.settings.borrow();
        match id {
            START.. => false,
            SAMPLE.. => Accent::ALL[(id - SAMPLE) as usize].1 == settings.accent(),
            STYLE.. => STYLES[(id - STYLE) as usize].1 == settings.toolbar_style,
            THEME.. => THEMES[(id - THEME) as usize].1 == settings.theme,
            _ => false,
        }
    }

    /// Says to screen readers what is chosen. For the others it can be seen.
    fn name_choices(&self, dialog: &Dialog) {
        for (id, name) in (SAMPLE..).zip(ACCENTS) {
            let text = if self.is_chosen(id) { format!("{name}, chosen") } else { name.to_string() };
            set_text(dialog.control(id), &text);
        }
        // The text of these is on them.
        let themes = (THEME..).zip(THEMES.iter().map(|(name, _)| name));
        for (id, name) in themes.chain((STYLE..).zip(STYLES.iter().map(|(name, _)| name))) {
            let text = if self.is_chosen(id) { format!("{name}, chosen") } else { name.to_string() };
            // It can be used without this too.
            let _ = name_window(dialog.control(id), &text);
        }
    }

    fn draw_picture(&self, dialog: &Dialog, dc: HDC) {
        let scene = Scene { dialog, dc, fonts: &self.fonts, theme: dialog.look.theme() };
        match self.page.get() {
            0 => {
                let size = dialog.look.scale(104);
                let left = dialog.look.scale(WIDTH / 2) - size / 2;
                unsafe {
                    let _ = DrawIconEx(dc, left, dialog.look.scale(26), self.logo, size, size, 0, None, DI_NORMAL);
                }
                let area = scene.area(0, 142, WIDTH, 48);
                dialog.write(dc, "Stryk", area, self.fonts.name, scene.theme.text, DT_CENTER);
            }
            LOOKS => {
                for (name, top) in ["Theme", "Style", "Colour"].into_iter().zip(ROWS) {
                    scene.write(&[(name, dialog.look.text, scene.theme.muted)], NAMES, top, FIELD, CHOICES);
                }
            }
            2 => scene.draw_markdown(),
            3 => scene.draw_code(),
            4 => scene.draw_folder(),
            _ => {}
        }
    }
}

impl Content for Tour<'_> {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (scale, theme) = (|size| dialog.look.scale(size), dialog.look.theme());
        let line = scale(1).max(1);
        let picture = RECT { left: 0, top: 0, right: scale(WIDTH), bottom: scale(PICTURE) };
        dialog.fill(dc, picture, theme.bar);
        dialog.fill(dc, RECT { top: picture.bottom - line, ..picture }, theme.border);
        self.draw_picture(dialog, dc);

        let size = scale(DOT);
        let left = (WIDTH - (PAGES.len() as i32 - 1) * DOTS_APART - DOT) / 2;
        for page in 0..PAGES.len() {
            let mut dot = Canvas::new(size, size);
            let whole = RECT { left: 0, top: 0, right: size, bottom: size };
            dot.fill(whole, &[theme.editor]);
            let colour = if page == self.page.get() { dialog.look.accent() } else { gloss::field_border(theme) };
            dot.shape(whole, Round::all(size / 2), &[colour], 256);
            dot.show_at(dc, scale(left + page as i32 * DOTS_APART), scale(BUTTONS + (FIELD - DOT) / 2));
        }
    }

    /// Those in the picture are on its colour.
    fn behind(&self, dialog: &Dialog, id: i32) -> u32 {
        if id >= THEME { dialog.look.theme().bar } else { dialog.look.theme().editor }
    }

    fn role(&self, id: i32) -> Role {
        match id {
            NEXT => Role::Main,
            START.. => {
                let (icon, _, keys) = STARTS[(id - START) as usize];
                Role::Choice { icon, keys }
            }
            SAMPLE.. => {
                let index = (id - SAMPLE) as usize;
                Role::Sample { accent: Accent::ALL[index].1, name: ACCENTS[index], shown: self.is_chosen(id) }
            }
            THEME.. if self.is_chosen(id) => Role::Main,
            _ => Role::Normal,
        }
    }

    fn default_button(&self) -> i32 {
        NEXT
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        let page = self.page.get();
        match id {
            NEXT if page < LAST => self.show_page(dialog, page + 1),
            BACK if page > 0 => self.show_page(dialog, page - 1),
            START.. => match COMMANDS.get((id - START) as usize) {
                Some(command) => {
                    self.chosen.set(Some(*command));
                    dialog.close();
                }
                // The first of two clicks has done it.
                None if code == BN_DOUBLECLICKED => {}
                None => default_app::choose_or_tell(dialog.window()),
            },
            SAMPLE.. => {
                self.change(dialog, |settings| settings.set_accent(Accent::ALL[(id - SAMPLE) as usize].1));
            }
            STYLE.. => self.change(dialog, |settings| settings.toolbar_style = STYLES[(id - STYLE) as usize].1),
            THEME.. => self.change(dialog, |settings| settings.theme = THEMES[(id - THEME) as usize].1),
            _ if id == IDCANCEL.0 || id == NEXT => dialog.close(),
            _ => {}
        }
    }
}

fn set_text(control: HWND, text: &str) {
    unsafe {
        let _ = SetWindowTextW(control, &HSTRING::from(text));
    }
}

/// Words with their font and colour.
type Words<'a> = (&'a str, HFONT, u32);

/// The code in the picture. Each part has its kind: plain, a keyword, a name, a type, a string or a comment.
const CODE: [&[(&str, char)]; 9] = [
    &[("// Say hello to everyone.", 'c')],
    &[("fn ", 'k'), ("greet", 'n'), ("(names: &[&", ' '), ("str", 't'), ("]) {", ' ')],
    &[("    for ", 'k'), ("name ", ' '), ("in ", 'k'), ("names {", ' ')],
    &[("        println!", 'n'), ("(", ' '), ("\"Hello, {name}!\"", 's'), (");", ' ')],
    &[("    }", ' ')],
    &[("}", ' ')],
    &[],
    &[("fn ", 'k'), ("main", 'n'), ("() {", ' ')],
    &[("    greet", 'n'), ("(&[", ' '), ("\"Anna\"", 's'), (", ", ' '), ("\"Ravi\"", 's'), ("]);", ' ')],
];

fn colour_of(kind: char, theme: &Theme) -> u32 {
    match kind {
        'k' => theme.keyword,
        'n' => theme.names,
        't' => theme.types,
        's' => theme.string,
        'c' => theme.comment,
        _ => theme.text,
    }
}

/// Draws the pictures. Places and sizes are at 96 dots per inch.
struct Scene<'a> {
    dialog: &'a Dialog,
    dc: HDC,
    fonts: &'a Fonts,
    theme: &'static Theme,
}

impl Scene<'_> {
    fn scale(&self, size: i32) -> i32 {
        self.dialog.look.scale(size)
    }

    fn area(&self, left: i32, top: i32, width: i32, height: i32) -> RECT {
        let [left, right, top, bottom] = [left, left + width, top, top + height].map(|at| self.scale(at));
        RECT { left, top, right, bottom }
    }

    /// Draws a shape of this size on the picture, which has `under` there.
    fn shape(&self, area: RECT, under: u32, draw: impl FnOnce(&mut Canvas, RECT)) {
        let whole = RECT { left: 0, top: 0, right: area.right - area.left, bottom: area.bottom - area.top };
        let mut canvas = Canvas::new(whole.right, whole.bottom);
        canvas.fill(whole, &[under]);
        draw(&mut canvas, whole);
        canvas.show_at(self.dc, area.left, area.top);
    }

    /// A part of the window, as the program has them.
    fn frame(&self, area: RECT) {
        let (theme, line) = (self.theme, self.scale(1).max(1));
        self.shape(area, theme.bar, |canvas, whole| {
            canvas.framed(whole, Round::all(self.scale(6)), line, theme.border, &[theme.editor]);
        });
    }

    fn width(&self, text: &str, font: HFONT) -> i32 {
        let units: Vec<u16> = text.encode_utf16().collect();
        let mut size = SIZE::default();
        unsafe {
            let before = SelectObject(self.dc, font.into());
            let _ = GetTextExtentPoint32W(self.dc, &units, &mut size);
            SelectObject(self.dc, before);
        }
        size.cx
    }

    /// Writes words after each other, up to `right`.
    fn write(&self, words: &[Words], left: i32, top: i32, height: i32, right: i32) {
        let mut area = self.area(left, top, right - left, height);
        for (text, font, colour) in words {
            self.dialog.write(self.dc, text, area, *font, *colour, DT_LEFT);
            area.left += self.width(text, *font);
        }
    }

    fn icon(&self, icon: &str, left: i32, top: i32, height: i32) {
        self.dialog.icon(self.dc, icon, self.area(left, top, 20, height));
    }

    /// Markdown, and how it looks.
    fn draw_markdown(&self) {
        const RIGHT: i32 = 308;
        const PANE: i32 = 272;
        let (theme, fonts, text) = (self.theme, self.fonts, self.dialog.look.text);
        self.frame(self.area(20, TOP, PANE, TALL));
        self.frame(self.area(RIGHT, TOP, PANE, TALL));

        let source = [
            ("# Trip to the hills", theme.heading), ("", 0), ("We leave at **six**.", theme.text), ("", 0),
            ("- [x] Tickets", theme.text), ("- [ ] Water", theme.text), ("", 0), ("| Day | Plan |", theme.text),
            ("|-----|------|", theme.muted), ("| Sat | Walk |", theme.text),
        ];
        for (row, (line, colour)) in (0..).zip(source) {
            self.write(&[(line, fonts.code, colour)], 34, FIRST - 2 + row * 17, 17, 20 + PANE - 8);
        }

        let (left, end) = (RIGHT + 16, RIGHT + PANE - 16);
        self.write(&[("Trip to the hills", fonts.title, theme.heading)], left, FIRST - 2, 28, end);
        let words = [("We leave at ", text, theme.text), ("six", fonts.strong, theme.text), (".", text, theme.text)];
        self.write(&words, left, FIRST + 30, 20, end);
        let gloss = self.dialog.look.gloss();
        for (is_done, name, top) in [(true, "Tickets", FIRST + 54), (false, "Water", FIRST + 76)] {
            let area = self.area(left, top + 2, 16, 16);
            self.shape(area, theme.editor, |canvas, whole| {
                let button = gloss::Button { is_glass: is_done, pressed: false, focus: false, round: 4 };
                gloss.draw_button(canvas, whole, button, self.dialog.look.dpi);
            });
            if is_done {
                self.dialog.write(self.dc, icons::CHECK, area, self.dialog.look.small_icons, gloss.on_glass, DT_CENTER);
            }
            self.write(&[(name, text, theme.text)], left + 24, top, 20, end);
        }
        const CELL: [i32; 2] = [(PANE - 32) / 2, 26];
        let line = self.scale(1).max(1);
        for (index, name) in ["Day", "Plan", "Sat", "Walk"].into_iter().enumerate() {
            let (column, row) = (index as i32 % 2, index as i32 / 2);
            let (x, y) = (left + column * CELL[0], FIRST + 106 + row * CELL[1]);
            let area = self.area(x, y, CELL[0], CELL[1]);
            // Neighbours share a line.
            let area = RECT { right: area.right + line, bottom: area.bottom + line, ..area };
            let is_edited = index == 3;
            let fill = if row == 0 { theme.code } else { theme.editor };
            self.shape(area, theme.editor, |canvas, whole| {
                let (border, line) = if is_edited { (theme.accent, line * 2) } else { (theme.border, line) };
                canvas.framed(whole, Round::all(0), line, border, &[fill]);
            });
            let font = if row == 0 { fonts.strong } else { text };
            self.write(&[(name, font, theme.text)], x + 10, y, CELL[1], x + CELL[0]);
            if is_edited {
                let caret = self.scale(x + 10) + self.width(name, font) + line;
                let area = RECT { left: caret, right: caret + line.max(2), ..self.area(x, y + 6, 0, CELL[1] - 12) };
                self.dialog.fill(self.dc, area, theme.text);
            }
        }
    }

    /// Source code with the minimap.
    fn draw_code(&self) {
        let theme = self.theme;
        self.frame(self.area(20, TOP, 476, TALL));
        for (row, line) in (0..).zip(CODE) {
            let top = FIRST + row * 18;
            let number = self.area(30, top, 20, 18);
            self.dialog.write(self.dc, &(row + 1).to_string(), number, self.fonts.code, theme.faint, DT_RIGHT);
            let words: Vec<Words> =
                line.iter().map(|(text, kind)| (*text, self.fonts.code, colour_of(*kind, theme))).collect();
            self.write(&words, 64, top, 18, 488);
        }
        let map = self.area(504, TOP, 76, TALL);
        self.frame(map);
        self.shape(inside(map, self.scale(2)), theme.editor, |canvas, whole| {
            let (step, letter) = (self.scale(4).max(3), self.scale(3));
            let shown = RECT { bottom: CODE.len() as i32 * step + step, ..whole };
            canvas.shape(shown, Round::all(self.scale(4)), &[theme.text], 28);
            for row in 0..(whole.bottom / step - 1).max(0) {
                let mut left = self.scale(5);
                for (text, kind) in CODE[row as usize % CODE.len()] {
                    let blank = (text.len() - text.trim_start().len()) as i32;
                    let wide = |letters: i32| letters * letter / 2;
                    let top = (row + 1) * step - step / 2;
                    let (from, width) = (left + wide(blank), wide(text.trim().chars().count() as i32));
                    canvas.tint(from, top, width.min(whole.right - from), step / 2, colour_of(*kind, theme), 190);
                    left += wide(text.chars().count() as i32);
                }
            }
        });
    }

    /// The files of a folder, and what was found in them.
    fn draw_folder(&self) {
        const LEFT: i32 = 236;
        let (theme, text) = (self.theme, self.dialog.look.text);
        self.frame(self.area(20, TOP, 204, TALL));
        self.frame(self.area(LEFT, TOP, 344, TALL));

        let gloss = self.dialog.look.gloss();
        let dpi = self.dialog.look.dpi;
        let files = [
            (0, icons::FOLDER_OPEN, "Holidays"), (1, icons::OPEN, "Photos"), (1, icons::MARKDOWN, "ideas.md"),
            (1, icons::MARKDOWN, "trip.md"), (1, icons::HTML, "map.html"), (1, icons::PLAIN, "packing.txt"),
        ];
        for (row, (depth, icon, name)) in (0..).zip(files) {
            let (top, left) = (TOP + 8 + row * 28, 32 + depth * 20);
            let is_open = name == "trip.md";
            if is_open {
                self.shape(self.area(26, top, 192, 28), theme.editor, |canvas, whole| {
                    gloss.lay_glass(canvas, whole, Round::all(self.scale(5)), false, false, dpi);
                });
            }
            let colour = if is_open { gloss.on_glass } else { theme.text };
            if is_open {
                let area = self.area(left, top, 20, 28);
                self.dialog.write(self.dc, icon, area, self.dialog.look.icons, colour, DT_CENTER);
            } else {
                self.icon(icon, left, top, 28);
            }
            self.write(&[(name, text, colour)], left + 28, top, 28, 216);
        }

        let field = self.area(LEFT + 12, TOP + 12, 320, FIELD);
        self.shape(field, theme.editor, |canvas, whole| {
            let fill = [theme.editor];
            let field = gloss::Field { frame: gloss.accent, has_glow: false, fill: &fill, shadow: 0 };
            gloss.draw_field(canvas, whole, field, theme, dpi);
        });
        self.icon(icons::SEARCH_FILES, LEFT + 20, TOP + 12, FIELD);
        self.write(&[("water", text, theme.text)], LEFT + 48, TOP + 12, FIELD, LEFT + 320);

        let mut top = TOP + 50;
        let found = [
            ("trip.md", &[("- [ ] ", "Water", ""), ("Take ", "water", " for two days.")][..]),
            ("ideas.md", &[("A walk along the ", "water", "")]),
        ];
        for (name, places) in found {
            let band = self.area(LEFT + 12, top, 320, 24);
            self.shape(band, theme.editor, |canvas, whole| {
                canvas.shape(whole, Round::all(self.scale(4)), &[theme.code], 256);
            });
            let count = places.len().to_string();
            let words = [(name, self.fonts.strong, theme.text), ("   ", text, theme.muted), (&count, text, theme.muted)];
            self.write(&words, LEFT + 22, top, 24, LEFT + 326);
            top += 25;
            for (before, word, after) in places {
                let from = self.scale(LEFT + 36) + self.width(before, text);
                let (line, pixel) = (self.area(0, top + 2, 0, 19), self.scale(1).max(1));
                let mark = RECT { left: from - pixel, right: from + self.width(word, text) + pixel, ..line };
                self.shape(mark, theme.editor, |canvas, whole| {
                    canvas.framed(whole, Round::all(self.scale(3)), pixel, theme.found[0], &[theme.editor]);
                });
                let words = [(*before, text, theme.muted), (*word, text, theme.text), (*after, text, theme.muted)];
                self.write(&words, LEFT + 36, top, 23, LEFT + 336);
                top += 23;
            }
            top += 4;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_starts_are_commands_with_these_keys() {
        assert_eq!(COMMANDS.len() + 1, STARTS.len());
        assert!(STARTS.iter().zip(COMMANDS).all(|((_, _, keys), _)| !keys.is_empty()));
        let guide = include_str!("../assets/help.md");
        for keys in ["Ctrl+Shift+O", "Ctrl+N", "Ctrl+Shift+F", "F1"] {
            assert!(guide.contains(keys), "{keys}");
        }
    }

    #[test]
    fn numbers_of_controls_do_not_meet() {
        for (first, count, next) in
            [(THEME, THEMES.len(), STYLE), (STYLE, STYLES.len(), SAMPLE), (SAMPLE, ACCENTS.len(), START)]
        {
            assert!(first + count as i32 <= next);
        }
    }
}
