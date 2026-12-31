//! The settings window. Every change is applied at once, so there is nothing to confirm.
use std::cell::{Cell, RefCell};

use mdcore::blocks::ListStyle;
use mdcore::code::LANGUAGES;
use mdcore::scripts::{self, SCRIPTS};
use mdcore::settings::{
    Accent, Font, FoundStyle, MapBackground, MapColour, Settings, Side, Theme as ThemeChoice, ToolbarStyle,
};
use mdcore::text::Eol;
use windows::Win32::Foundation::{HWND, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::canvas::{Canvas, Round};
use crate::dialog::{Content, Dialog, FIELD, REMOVE, REMOVE_WIDTH, Role};
use crate::menu::Look;
use crate::default_app;
use crate::icons;
use crate::picker::{self, Drawing, List, Picked};
use crate::theme;
use crate::ui_font;
use crate::viewer;

const WIDTH: i32 = 640;
/// As high as the highest page needs. On a small screen, it is less, and the pages scroll.
const HEIGHT: i32 = 560;
/// The names of the pages need this much.
const LEAST_HEIGHT: i32 = 410;
/// Below the buttons at the bottom, and above them, where the page ends.
const BELOW: i32 = 12;
const ABOVE: i32 = 9;
const SIDE: i32 = 156;
const PAD: i32 = 20;
const ROW: i32 = 40;
const LEFT: i32 = SIDE + PAD;
const NAME: i32 = 140;
/// The room for what is on a page.
const INNER: i32 = WIDTH - PAD - LEFT;
/// Height of a section's title, where its help is below that, and what is in it.
const TITLE: i32 = 26;
const HELP: i32 = 31;
const HELP_HEIGHT: i32 = 20;
const BELOW_TITLE: i32 = 56;
/// Two columns, and the name and the list in one of them.
const COLUMN: i32 = (INNER - 16) / 2;
const SHORT_NAME: i32 = 68;
/// Between sections.
const APART: i32 = 10;
const CHECK_ROW: i32 = 32;

/// The table of languages: its header, a row, how many rows fit, and where the font and the sample start.
const HEADER: i32 = 28;
const TABLE_ROW: i32 = 30;
const TABLE_ROWS: i32 = 4;
/// What is lit behind the cross of a row.
const REMOVE_TILE: i32 = 22;
const COLUMNS: [i32; 3] = [12, 176, 314];

const PAGES: [(&str, &str); 9] = [
    ("Theme", icons::COLOURS),
    ("Toolbar", icons::TOOLBAR),
    ("Fonts", icons::TEXT_STYLE),
    ("Editor", icons::EDITOR),
    ("Markdown", icons::MARKDOWN),
    ("Minimap", icons::MINIMAP),
    ("Explorer", icons::EXPLORER),
    ("Files", icons::FILES),
    ("Windows", icons::WINDOW),
];
/// The page with the table of languages.
const FONTS_PAGE: usize = 2;
pub const EXPLORER_PAGE: usize = 6;
/// Control numbers. `PAGE + index` for pages; `FONT + 2 * index` for fonts, plus 1 for their sizes.
const PAGE: i32 = 20;
const FONT: i32 = 30;
const MAP_WIDTH: i32 = 36;
const MAP_SIDE: i32 = 37;
const MAP_COLOUR: i32 = 38;
const MAP_BACKGROUND: i32 = 39;
const INDENT: i32 = 40;
const NEW_EOL: i32 = 41;
const BULLET: i32 = 42;
const NUMBER: i32 = 43;
const CODE_INDENT: i32 = 44;
const LANGUAGE: i32 = 45;
const STYLE: i32 = 46;
const DEFAULT_APP: i32 = 47;
const SCRIPT: i32 = 48;
const SCRIPT_FONT: i32 = 49;
const IN_MENU: i32 = 83;
const FILES_IN: i32 = 84;
const FOLDERS_IN: i32 = 85;
const UI_FONT: i32 = 89;
const FOUND: i32 = 86;
const PANEL_WIDTH: i32 = 87;
/// Closes the settings, and shows the tour for new users.
const TOUR: i32 = 88;
const PLACES: [&str; 2] = ["The window I used last", "A new window"];
/// Not next to the others, which are followed by `CHECKS`.
const SCRIPT_TABLE: i32 = 29;
/// `CHECK + index` into `CHECKS`.
const CHECK: i32 = 50;

/// `SAMPLE + index` into `Accent::ALL`.
const SAMPLE: i32 = 90;
/// The numbers before this one are for `CHECKS`.
const THEME: i32 = 80;
const _: () = assert!(PAGE as usize + PAGES.len() <= SCRIPT_TABLE as usize);
const _: () = assert!(CHECK as usize + CHECKS.len() <= THEME as usize);
const EXPLORER_SIDE: i32 = 81;
const CLICKS: i32 = 82;

/// If no font is chosen for a language.
const AUTOMATIC: &str = "Chosen by Windows";

const SIZES: [i32; 14] = [8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28];
const INDENTS: std::ops::RangeInclusive<i32> = 1..=8;
const BULLETS: [(&str, char); 3] = [("-  Dash", '-'), ("*  Star", '*'), ("+  Plus", '+')];
const NUMBERS: [(&str, char); 2] = [("1.  Dot", '.'), ("1)  Bracket", ')')];

pub const STYLES: [(&str, ToolbarStyle); 2] =
    [("Glossy buttons", ToolbarStyle::Glossy), ("Labelled groups", ToolbarStyle::Groups)];

pub const THEMES: [(&str, ThemeChoice); 3] =
    [("Match Windows theme", ThemeChoice::System), ("Light", ThemeChoice::Light), ("Dark", ThemeChoice::Dark)];

/// For `Accent::ALL`, in the same order.
pub const ACCENTS: [&str; Accent::ALL.len()] =
    ["Blue", "Teal", "Green", "Gold", "Orange", "Rose", "Purple", "Graphite"];
const SAMPLE_WIDTH: i32 = INNER / ACCENTS.len() as i32;
const SAMPLE_HEIGHT: i32 = 58;

const MAP_WIDTHS: [i32; 9] = [40, 60, 80, 100, 120, 160, 200, 250, 300];
/// For `MapColour::ALL`, in the same order.
const MAP_COLOURS: [&str; MapColour::ALL.len()] =
    ["As in the text", "Grey", "Blue", "Teal", "Green", "Orange", "Red", "Purple"];
/// The same for `FoundStyle::ALL`.
const FOUND_STYLES: [&str; FoundStyle::ALL.len()] = ["An outline", "A solid colour", "An underline"];
/// And for `MapBackground::ALL`.
const MAP_BACKGROUNDS: [&str; MapBackground::ALL.len()] = ["A bit different", "Darker", "Same as the editor"];

type Get<T> = fn(&mut Settings) -> &mut T;

const FONTS: [(&str, Get<Font>); 3] = [
    ("Editor", |settings| &mut settings.editor_font),
    ("Preview", |settings| &mut settings.preview_font),
    ("Code in preview", |settings| &mut settings.code_font),
];
const CHECKS: [(&str, Get<bool>); 27] = [
    ("Close brackets and quotes as I type", |settings| &mut settings.close_brackets),
    ("Close markdown marks as I type, such as ** and `", |settings| &mut settings.close_marks),
    ("Suggest emoji after a colon, such as :smile", |settings| &mut settings.emoji),
    ("Copy or cut the whole line when nothing is selected", |settings| &mut settings.copy_line),
    ("Keep the line I'm writing in the middle", |settings| &mut settings.typewriter),
    ("Turn web addresses into links", |settings| &mut settings.syntax.links),
    ("Subscript, such as H~2~O", |settings| &mut settings.syntax.subscript),
    ("Superscript, such as x^2^", |settings| &mut settings.syntax.superscript),
    ("Highlight, such as ==text==", |settings| &mut settings.syntax.highlight),
    ("Alerts, such as > [!NOTE]", |settings| &mut settings.syntax.alerts),
    ("Curly quotes “ ” and dashes –", |settings| &mut settings.syntax.smart),
    ("Number the lines", |settings| &mut settings.code_numbers),
    ("Wrap long lines", |settings| &mut settings.code_wrap),
    ("Coloured icons", |settings| &mut settings.coloured_icons),
    ("Show the row with tools below the menus", |settings| &mut settings.toolbar),
    ("Show the minimap", |settings| &mut settings.minimap),
    ("Show a scroll bar beside the minimap", |settings| &mut settings.minimap_bar),
    ("Open the files from last time, where I was in them", |settings| &mut settings.reopen),
    ("Show hidden files, .git and node_modules", |settings| &mut settings.explorer_hidden),
    ("Open the last folder", |settings| &mut settings.explorer_reopen),
    ("Scroll past the last line", |settings| &mut settings.scroll_past_end),
    ("Mark the same word", |settings| &mut settings.same_word),
    ("Keep text that isn't saved, and don't ask when closing", |settings| &mut settings.keep_unsaved),
    ("Show what changed since the last commit", |settings| &mut settings.git),
    ("Suggest words as I type", |settings| &mut settings.suggest_words),
    ("Show the light bulb", |settings| &mut settings.light_bulb),
    ("Also suggest words from other tabs", |settings| &mut settings.suggest_from_tabs),
];
/// Which of them are for the editor, markdown and code blocks. The last ones are for the toolbar, the minimap,
/// files, the explorer and the editor again.
const EDITOR: std::ops::Range<usize> = 0..5;
const MARKDOWN: std::ops::Range<usize> = 5..11;
const CODE: std::ops::Range<usize> = 11..13;
const TOOLBAR: std::ops::Range<usize> = 13..15;
const MAP: usize = 15;
const REOPEN: usize = 17;
const HIDDEN: usize = 18;
const LAST_FOLDER: usize = 19;
const PAST_END: usize = 20;
const SAME_WORD: usize = 21;
const KEEP: usize = 22;
const GIT: usize = 23;
const SUGGEST: usize = 24;
const BULB: usize = 25;
const FROM_TABS: usize = 26;

struct SettingsWindow<'a> {
    settings: RefCell<Settings>,
    apply: &'a dyn Fn(&Settings),
    /// The choices for each font: its default first, then the installed fonts.
    choices: [List; 3],
    sizes: [Vec<i32>; 3],
    map_widths: Vec<i32>,
    /// The language whose font is shown, as a place in `SCRIPTS`.
    script: Cell<usize>,
    /// For samples of the languages. The older text of Windows puts some letters in the wrong place.
    drawing: Option<Drawing>,
    /// Where the table of languages starts.
    table_top: i32,
    height: i32,
    page: Cell<usize>,
    wants_tour: Cell<bool>,
    /// What is written for each choice of a language.
    languages: Vec<String>,
    /// Shows which program opens each kind of file.
    openers: Vec<HWND>,
    pages: [Page; PAGES.len()],
}

/// What is on a page, and where the next thing goes.
struct Page {
    top: i32,
    controls: Vec<HWND>,
    /// The icons of the sections, and their tops.
    sections: Vec<(&'static str, i32)>,
}

impl Page {
    fn new() -> Page {
        Page { top: PAD - 4, controls: Vec::new(), sections: Vec::new() }
    }

    fn section(&mut self, dialog: &Dialog, icon: &'static str, title: &str, help: &str) -> Result<()> {
        if !self.sections.is_empty() {
            self.top += APART;
        }
        self.sections.push((icon, self.top));
        // The title comes last, as screen readers take the text before a table as its name.
        self.controls.push(dialog.help(help, LEFT, self.top + HELP, INNER, HELP_HEIGHT)?);
        self.controls.push(dialog.heading(title, LEFT + 28, self.top, INNER - 28, TITLE)?);
        self.top += BELOW_TITLE;
        Ok(())
    }

    /// Starts a row with its name. Returns its top.
    fn row(&mut self, dialog: &Dialog, name: &str) -> Result<i32> {
        let top = self.top;
        self.controls.push(dialog.label(name, LEFT, top, NAME)?);
        self.top += ROW;
        Ok(top)
    }

    fn list<T: AsRef<str>>(
        &mut self, dialog: &Dialog, id: i32, name: &str, choices: &[T], chosen: usize,
    ) -> Result<()> {
        let top = self.row(dialog, name)?;
        self.controls.push(dialog.list(id, choices, chosen, LEFT + NAME, top, 220)?);
        Ok(())
    }

    /// Two short lists in a row, each with its number, name, choices and the chosen one.
    fn two_lists<T: AsRef<str>>(&mut self, dialog: &Dialog, lists: [(i32, &str, &[T], usize); 2]) -> Result<()> {
        for ((id, name, choices, chosen), left) in lists.into_iter().zip([LEFT, LEFT + INNER - COLUMN]) {
            self.controls.push(dialog.label(name, left, self.top, SHORT_NAME)?);
            let width = COLUMN - SHORT_NAME;
            self.controls.push(dialog.list(id, choices, chosen, left + SHORT_NAME, self.top, width)?);
        }
        self.top += ROW;
        Ok(())
    }

    /// The same as `checks` in two columns, for short names.
    fn two_checks(&mut self, dialog: &Dialog, range: std::ops::Range<usize>, settings: &mut Settings) -> Result<()> {
        let (top, half) = (self.top, range.start + range.len().div_ceil(2));
        for (range, left) in [(range.start..half, LEFT), (half..range.end, LEFT + INNER - COLUMN)] {
            self.top = top;
            for index in range {
                self.check(dialog, index, left, COLUMN, settings)?;
            }
        }
        self.top = top + (half - range.start) as i32 * CHECK_ROW;
        Ok(())
    }

    fn check(&mut self, dialog: &Dialog, index: usize, left: i32, width: i32, settings: &mut Settings) -> Result<()> {
        let (name, value) = CHECKS[index];
        let id = CHECK + index as i32;
        self.controls.push(dialog.check_box(id, name, *value(settings), left - 6, self.top, width + 6)?);
        self.top += CHECK_ROW;
        Ok(())
    }

    fn checks(&mut self, dialog: &Dialog, range: std::ops::Range<usize>, settings: &mut Settings) -> Result<()> {
        for index in range {
            self.check(dialog, index, LEFT, INNER, settings)?;
        }
        Ok(())
    }
}

/// The choices with `value` among them, which can be another one in the settings file, and its place.
fn including(choices: &[i32], value: i32) -> (Vec<i32>, usize) {
    let mut choices = choices.to_vec();
    let place = choices.binary_search(&value).unwrap_or_else(|place| {
        choices.insert(place, value);
        place
    });
    (choices, place)
}

/// Shows the settings until the window is closed. `families` are the installed fonts, and
/// `defaults` the names of the fonts used for the editor, the preview and code by default. `script` is the
/// language to choose a font for first, and `page` the page to show first. Returns whether the user wants to see the
/// tour.
pub fn show(
    owner: HWND, look: Look, settings: &Settings, families: &[String], defaults: [&str; 3],
    script: Option<usize>, page: usize, apply: &dyn Fn(&Settings),
) -> Result<bool> {
    let height = HEIGHT.min(Dialog::room(owner, &look)).max(LEAST_HEIGHT);
    let bottom = height - BELOW - FIELD;
    let dialog = Dialog::new(owner, look, "Settings", WIDTH, height)?;
    let mut settings = settings.clone();
    let mut first = HWND::default();
    for (index, (name, _)) in PAGES.iter().enumerate() {
        let button = dialog.button(PAGE + index as i32, name, 10, PAD - 6 + index as i32 * 36, SIDE - 20)?;
        if index == page {
            first = button;
        }
    }
    dialog.button(TOUR, "Welcome tour", 10, bottom, SIDE - 20)?;
    dialog.start_body(SIDE, WIDTH - SIDE, bottom - ABOVE)?;

    let mut looks = Page::new();
    looks.section(&dialog, icons::LIGHT, "Look", "Light or dark, and the style of the buttons and menus.")?;
    let chosen = THEMES.iter().position(|theme| theme.1 == settings.theme).unwrap_or(0);
    looks.list(&dialog, THEME, "Theme", &THEMES.map(|theme| theme.0), chosen)?;
    let chosen = STYLES.iter().position(|style| style.1 == settings.toolbar_style).unwrap_or(0);
    looks.list(&dialog, STYLE, "Style", &STYLES.map(|style| style.0), chosen)?;
    let help = "For what is chosen or turned on. Each style keeps its own colour.";
    looks.section(&dialog, icons::GLOSSY, "Colour", help)?;
    for (index, name) in ACCENTS.iter().enumerate() {
        let area = [LEFT + index as i32 * SAMPLE_WIDTH, looks.top, SAMPLE_WIDTH, SAMPLE_HEIGHT];
        looks.controls.push(dialog.sample(SAMPLE + index as i32, name, area)?);
    }
    looks.top += SAMPLE_HEIGHT;

    let mut toolbar = Page::new();
    toolbar.section(&dialog, icons::TOOLBAR, "Buttons", "The tools beside the menus and in the row below them.")?;
    toolbar.checks(&dialog, TOOLBAR, &mut settings)?;

    let mut fonts = Page::new();
    fonts.section(&dialog, icons::TEXT_TOOLS, "Text", "The font for each part, and the size of text in points.")?;
    let mut sizes = [const { Vec::new() }; 3];
    let choices = defaults.map(|default| {
        let with = |first: String| std::iter::once(first).chain(families.iter().cloned()).collect();
        List {
            title: "fonts".into(),
            names: with(format!("Default ({default})")),
            icons: Vec::new(),
            fonts: with(default.to_string()),
            sample: "",
            words: Vec::new(),
            typed: None,
            can_search: true,
        }
    });
    for (index, (name, font)) in FONTS.iter().enumerate() {
        let font = font(&mut settings);
        let id = FONT + 2 * index as i32;
        // This also shows a font that isn't installed here.
        let family = if font.name.is_empty() { &choices[index].names[0] } else { &font.name };
        let size;
        (sizes[index], size) = including(&SIZES, font.size);
        let points: Vec<_> = sizes[index].iter().map(i32::to_string).collect();
        let size_left = WIDTH - PAD - 66;
        let top = fonts.row(&dialog, name)?;
        fonts.controls.push(dialog.button(id, family, LEFT + NAME, top, size_left - 8 - LEFT - NAME)?);
        fonts.controls.push(dialog.list(id + 1, &points, size, size_left, top, 66)?);
    }

    let usual = format!("Default ({})", ui_font::DEFAULT);
    let family = if settings.ui_font.is_empty() { &usual } else { &settings.ui_font };
    let top = fonts.row(&dialog, "Menus and buttons")?;
    fonts.controls.push(dialog.button(UI_FONT, family, LEFT + NAME, top, INNER - NAME)?);

    let first_chosen = || settings.script_fonts.first().and_then(|(key, _)| scripts::find(key));
    let script = script.or_else(first_chosen).unwrap_or(0);
    let names = SCRIPTS.each_ref().map(|script| format!("{}   {}", script.name, script.sample));
    let help = "For letters that these fonts don't have. Click a row to change its font.";
    fonts.section(&dialog, icons::LANGUAGE, "Other languages", help)?;
    let (top, half) = (fonts.top, (INNER - 8) / 2);
    fonts.controls.push(dialog.list(SCRIPT, &names, script, LEFT, top, half)?);
    fonts.controls.push(dialog.button(SCRIPT_FONT, "", LEFT + half + 8, top, half)?);
    let table_top = top + ROW;
    let area = [LEFT + 2, table_top + HEADER, INNER - 4, TABLE_ROWS * TABLE_ROW];
    let empty = "No fonts chosen: Windows finds one for each language.";
    fonts.controls.push(dialog.table(SCRIPT_TABLE, empty, area, TABLE_ROW)?);
    fonts.top = table_top + HEADER + TABLE_ROWS * TABLE_ROW + APART;

    let mut editor = Page::new();
    let widths = INDENTS.map(|width| format!("{width} space{}", if width == 1 { "" } else { "s" }));
    let mut widths: Vec<_> = widths.collect();
    let chosen = (settings.indent - INDENTS.start()) as usize;
    let help = "How far Tab moves the text, and how lines end in new files.";
    editor.section(&dialog, icons::INDENT, "Lines", help)?;
    let names: Vec<_> = widths.iter().map(String::as_str).collect();
    let indent = (INDENT, "Indent", &names[..], chosen);
    let endings = ["Windows (CRLF)", "Linux, Mac (LF)"];
    let ends = (NEW_EOL, "Line ends", &endings[..], (settings.new_eol == Eol::Lf) as usize);
    editor.two_lists(&dialog, [indent, ends])?;
    editor.section(&dialog, icons::KEYBOARD, "While writing", "What Stryk does for you as you type and copy.")?;
    editor.checks(&dialog, EDITOR, &mut settings)?;
    // Side by side, so that the page isn't higher than the others.
    editor.check(&dialog, SUGGEST, LEFT, COLUMN, &mut settings)?;
    editor.top -= CHECK_ROW;
    editor.check(&dialog, PAST_END, LEFT + INNER - COLUMN, COLUMN, &mut settings)?;
    editor.check(&dialog, FROM_TABS, LEFT, INNER, &mut settings)?;
    editor.section(&dialog, icons::FIND, "Find and select", "How your matches stand out, and help with selected text.")?;
    let chosen = FoundStyle::ALL.iter().position(|(_, style)| *style == settings.found_style).unwrap_or(0);
    editor.list(&dialog, FOUND, "Mark them with", &FOUND_STYLES, chosen)?;
    editor.check(&dialog, SAME_WORD, LEFT, COLUMN, &mut settings)?;
    editor.top -= CHECK_ROW;
    editor.check(&dialog, BULB, LEFT + INNER - COLUMN, COLUMN, &mut settings)?;

    let mut markdown = Page::new();
    let ListStyle { bullet, number } = settings.lists;
    let place = |choices: &[(&str, char)], mark| choices.iter().position(|choice| choice.1 == mark).unwrap_or(0);
    markdown.section(&dialog, icons::BULLETS, "New lists", "The marks that the toolbar and the menus write.")?;
    let (bullets, numbers) = (BULLETS.map(|choice| choice.0), NUMBERS.map(|choice| choice.0));
    let bulleted = (BULLET, "Bulleted", &bullets[..], place(&BULLETS, bullet));
    markdown.two_lists(&dialog, [bulleted, (NUMBER, "Numbered", &numbers, place(&NUMBERS, number))])?;
    markdown.section(&dialog, icons::GLOSSY, "Extras", "More than plain markdown has, for the preview.")?;
    markdown.two_checks(&dialog, MARKDOWN, &mut settings)?;
    widths.insert(0, "Same as the editor".into());
    let mut names = vec!["None"];
    let mut languages = vec![String::new()];
    for (name, tag) in LANGUAGES {
        names.push(name);
        languages.push(tag.to_string());
    }
    let language = settings.code_language.clone();
    let chosen = languages.iter().position(|tag| *tag == language).unwrap_or_else(|| {
        // Written into the settings file by hand.
        names.push(&language);
        languages.push(language.clone());
        languages.len() - 1
    });
    let help = "For writing code in markdown, and for how the preview shows it.";
    markdown.section(&dialog, icons::CODE_BLOCK, "Code blocks", help)?;
    let widths: Vec<_> = widths.iter().map(String::as_str).collect();
    let indent = (CODE_INDENT, "Indent", &widths[..], settings.code_indent as usize);
    markdown.two_lists(&dialog, [indent, (LANGUAGE, "Language", &names, chosen)])?;
    markdown.two_checks(&dialog, CODE, &mut settings)?;

    let mut map = Page::new();
    let (map_widths, chosen) = including(&MAP_WIDTHS, settings.minimap_width);
    let widths: Vec<_> = map_widths.iter().map(|width| format!("{width} pixels")).collect();
    let help = "For code and plain text, and for markdown while the preview is hidden.";
    map.section(&dialog, icons::MINIMAP, "Minimap", help)?;
    map.checks(&dialog, MAP..MAP + 2, &mut settings)?;
    map.top += 4;
    map.list(&dialog, MAP_WIDTH, "Width", &widths, chosen)?;
    map.list(&dialog, MAP_SIDE, "Side", &["Left", "Right"], (settings.minimap_side == Side::Right) as usize)?;
    let chosen = MapColour::ALL.iter().position(|(_, colour)| *colour == settings.minimap_colour).unwrap_or(0);
    map.list(&dialog, MAP_COLOUR, "Colour", &MAP_COLOURS, chosen)?;
    let place = MapBackground::ALL.iter().position(|(_, back)| *back == settings.minimap_background).unwrap_or(0);
    map.list(&dialog, MAP_BACKGROUND, "Background", &MAP_BACKGROUNDS, place)?;

    let mut explorer = Page::new();
    let help = "The files of a folder beside the text. Ctrl+Shift+B shows and hides it.";
    explorer.section(&dialog, icons::EXPLORER, "Explorer", help)?;
    let side = (settings.explorer_side == Side::Right) as usize;
    explorer.list(&dialog, EXPLORER_SIDE, "Side", &["Left", "Right"], side)?;
    let clicks = ["Double click", "Single click"];
    explorer.list(&dialog, CLICKS, "Open files with", &clicks, settings.explorer_one_click as usize)?;
    explorer.checks(&dialog, HIDDEN..HIDDEN + 1, &mut settings)?;
    let help = "For the search in all files. Ctrl+Shift+F opens it.";
    explorer.section(&dialog, icons::SEARCH_FILES, "Bottom panel", help)?;
    let widths = ["Full width", "Same as the text"];
    explorer.list(&dialog, PANEL_WIDTH, "Width", &widths, !settings.panel_full_width as usize)?;
    let help = "With the same folders open in it. Only if Stryk isn't started with a file.";
    explorer.section(&dialog, icons::HISTORY, "When Stryk starts", help)?;
    explorer.checks(&dialog, LAST_FOLDER..LAST_FOLDER + 1, &mut settings)?;

    let mut files = Page::new();
    files.section(&dialog, icons::HISTORY, "When Stryk starts", "The tabs you had open when you closed it.")?;
    files.checks(&dialog, REOPEN..REOPEN + 1, &mut settings)?;
    files.checks(&dialog, KEEP..KEEP + 1, &mut settings)?;
    let help = "With a double or right click. An empty window is used first.";
    files.section(&dialog, icons::NEW_WINDOW, "When you open something in Windows", help)?;
    files.list(&dialog, FILES_IN, "Show files in", &PLACES, settings.files_in_new_window as usize)?;
    files.list(&dialog, FOLDERS_IN, "Show folders in", &PLACES, settings.folders_in_new_window as usize)?;
    let help = "Beside the lines, in the explorer and in the status bar.";
    files.section(&dialog, icons::BRANCH, "Git", help)?;
    files.checks(&dialog, GIT..GIT + 1, &mut settings)?;

    let (mut system, mut openers) = (Page::new(), Vec::new());
    let help = "What Windows uses when you double click a file.";
    system.section(&dialog, icons::FILES, "Programs that open your files", help)?;
    for ending in default_app::ENDINGS {
        let top = system.row(&dialog, &format!("{ending} files"))?;
        openers.push(dialog.label("", LEFT + NAME, top, INNER - NAME)?);
        system.top = top + CHECK_ROW;
    }
    system.controls.extend(&openers);
    let help = "Windows lets only you change this. Pick Stryk there for each kind of file.";
    system.section(&dialog, icons::SETTINGS, "Open them with Stryk", help)?;
    system.controls.push(dialog.button(DEFAULT_APP, "Choose in Windows settings", LEFT, system.top, 220)?);
    system.top += ROW;
    let help = "For files and folders. In Windows 11, below Show more options.";
    system.section(&dialog, icons::MOUSE, "Right-click menu in Windows", help)?;
    let (name, on) = ("Open with Stryk", default_app::in_menu());
    system.controls.push(dialog.check_box(IN_MENU, name, on, LEFT - 6, system.top, INNER + 6)?);
    system.top += CHECK_ROW;
    for id in [SCRIPT, LANGUAGE] {
        dialog.add_search(id, "languages");
    }
    dialog.end_body();
    dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - 96, bottom, 96)?;

    let window = SettingsWindow {
        settings: RefCell::new(settings),
        apply,
        choices,
        sizes,
        map_widths,
        script: Cell::new(script),
        drawing: Drawing::new(&dialog.look).ok(),
        table_top,
        height,
        page: Cell::new(0),
        wants_tour: Cell::new(false),
        languages,
        openers,
        pages: [looks, toolbar, fonts, editor, markdown, map, explorer, files, system],
    };
    window.show_page(&dialog, page);
    window.show_openers();
    window.show_colours(&dialog);
    window.show_script(&dialog);
    dialog.run(&window, first);
    Ok(window.wants_tour.get())
}

impl SettingsWindow<'_> {
    fn show_page(&self, dialog: &Dialog, page: usize) {
        self.page.set(page);
        dialog.show_body(self.pages[page].top);
        for (index, Page { controls, .. }) in self.pages.iter().enumerate() {
            for control in controls {
                unsafe {
                    let _ = ShowWindow(*control, if index == page { SW_SHOW } else { SW_HIDE });
                }
            }
        }
        dialog.redraw();
    }

    /// Which colour is chosen for the style.
    fn show_colours(&self, dialog: &Dialog) {
        let accent = self.settings.borrow().accent();
        for (index, (_, other)) in Accent::ALL.iter().enumerate() {
            // For screen readers. The name alone is drawn.
            let text = if *other == accent { format!("{}, chosen", ACCENTS[index]) } else { ACCENTS[index].into() };
            unsafe {
                let _ = SetWindowTextW(dialog.control(SAMPLE + index as i32), &HSTRING::from(text));
            }
        }
        dialog.set_colour(accent);
    }

    fn show_openers(&self) {
        for (ending, label) in default_app::ENDINGS.iter().zip(&self.openers) {
            let name = default_app::current(ending).unwrap_or_else(|| "No program yet".into());
            unsafe {
                let _ = SetWindowTextW(*label, &HSTRING::from(name));
            }
        }
    }

    /// The font chosen for the language that is shown.
    fn script_font(&self) -> Option<String> {
        let key = SCRIPTS[self.script.get()].key;
        self.settings.borrow().script_fonts.iter().find(|(other, _)| other == key).map(|(_, font)| font.clone())
    }

    fn show_script(&self, dialog: &Dialog) {
        let rows: Vec<String> = {
            let settings = self.settings.borrow();
            let name = |key: &str| scripts::find(key).map_or("", |script| SCRIPTS[script].name);
            settings.script_fonts.iter().map(|(key, font)| format!("{}: {font}", name(key))).collect()
        };
        let key = SCRIPTS[self.script.get()].key;
        let chosen = self.settings.borrow().script_fonts.iter().position(|(other, _)| other == key);
        dialog.set_rows(SCRIPT_TABLE, &rows, chosen);
        self.show_script_font(dialog);
    }

    fn show_script_font(&self, dialog: &Dialog) {
        let field = dialog.control(SCRIPT_FONT);
        unsafe {
            let _ = SetWindowTextW(field, &HSTRING::from(self.script_font().as_deref().unwrap_or(AUTOMATIC)));
            let _ = InvalidateRect(Some(field), None, false);
        }
    }

    /// Shows the language of the chosen row above the table, where its font can be changed.
    fn show_row(&self, dialog: &Dialog) {
        let key = dialog.chosen_row(SCRIPT_TABLE).and_then(|row| {
            self.settings.borrow().script_fonts.get(row).map(|(key, _)| key.clone())
        });
        if let Some(script) = key.and_then(|key| scripts::find(&key)) {
            self.script.set(script);
            unsafe { SendMessageW(dialog.control(SCRIPT), CB_SETCURSEL, Some(WPARAM(script)), None) };
            self.show_script_font(dialog);
        }
    }

    fn choose_script_font(&self, dialog: &Dialog) {
        let script = &SCRIPTS[self.script.get()];
        let Ok(families) = viewer::font_families(script.sample) else { return };
        let names: Vec<String> = std::iter::once(AUTOMATIC.to_string()).chain(families).collect();
        let mut fonts = names.clone();
        fonts[0].clear();
        let choices = List {
            icons: Vec::new(),
            title: "fonts".into(),
            names,
            fonts,
            sample: script.sample,
            words: Vec::new(),
            typed: None,
            can_search: true,
        };
        let chosen = match self.script_font() {
            None => Some(0),
            Some(font) => choices.names.iter().position(|name| name.eq_ignore_ascii_case(&font)),
        };
        let Some(picked) = pick(dialog, SCRIPT_FONT, &choices, chosen) else { return };
        self.change(|settings| {
            let place = settings.script_fonts.iter().position(|(key, _)| key == script.key);
            let font = choices.names[picked].clone();
            match place {
                Some(place) if picked == 0 => drop(settings.script_fonts.remove(place)),
                Some(place) => settings.script_fonts[place].1 = font,
                None if picked == 0 => {}
                None => settings.script_fonts.push((script.key.to_string(), font)),
            }
        });
        self.show_script(dialog);
    }

    fn choose_font(&self, dialog: &Dialog, index: usize) {
        let name = FONTS[index].1(&mut self.settings.borrow_mut()).name.clone();
        if let Some(name) = self.pick_font(dialog, FONT + 2 * index as i32, &self.choices[index], &name) {
            self.change(|settings| FONTS[index].1(settings).name = name);
        }
    }

    fn choose_ui_font(&self, dialog: &Dialog) {
        // The first one is the default of the editor.
        let families = ui_font::families(&self.choices[0].names[1..]);
        let with = |first: String| std::iter::once(first).chain(families.iter().cloned()).collect();
        let choices = List {
            title: "fonts".into(),
            names: with(format!("Default ({})", ui_font::DEFAULT)),
            icons: Vec::new(),
            fonts: with(ui_font::DEFAULT.to_string()),
            sample: "",
            words: Vec::new(),
            typed: None,
            can_search: true,
        };
        let name = self.settings.borrow().ui_font.clone();
        if let Some(name) = self.pick_font(dialog, UI_FONT, &choices, &name) {
            // First here, as the other window lets go of the font that this one still has.
            dialog.set_font(&name);
            self.change(|settings| settings.ui_font = name);
        }
    }

    /// Lets the user choose one instead of `name`, which is empty for the default.
    fn pick_font(&self, dialog: &Dialog, id: i32, choices: &List, name: &str) -> Option<String> {
        let field = dialog.control(id);
        let chosen = match name {
            "" => Some(0),
            name => choices.names.iter().position(|other| other.eq_ignore_ascii_case(name)),
        };
        let picked = pick(dialog, id, choices, chosen)?;
        unsafe {
            let _ = SetWindowTextW(field, &HSTRING::from(&choices.names[picked]));
            let _ = InvalidateRect(Some(field), None, false);
        }
        Some(if picked == 0 { String::new() } else { choices.names[picked].clone() })
    }

    fn change(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.borrow().clone();
        change(&mut settings);
        if settings != *self.settings.borrow() {
            (self.apply)(&settings);
            *self.settings.borrow_mut() = settings;
        }
    }
}

/// The control numbers of the colours.
fn samples() -> std::ops::Range<i32> {
    SAMPLE..SAMPLE + ACCENTS.len() as i32
}

/// Shows a list under a field. If that isn't possible, the font stays as it is.
fn pick(dialog: &Dialog, id: i32, choices: &List, chosen: Option<usize>) -> Option<usize> {
    let field = dialog.control(id);
    let mut area = RECT::default();
    unsafe {
        let _ = GetWindowRect(field, &mut area);
    }
    match picker::pick(field, area, &dialog.look, choices, chosen) {
        Ok(Some(Picked::Item(picked))) => Some(picked),
        _ => None,
    }
}

impl SettingsWindow<'_> {
    /// The frame of the table of languages, and what its columns are called.
    fn paint_table(&self, dialog: &Dialog, dc: HDC) {
        let (theme, scale) = (dialog.look.theme(), |size| dialog.look.scale(size));
        let (top, line) = (self.table_top, scale(1).max(1));
        let bottom = top + HEADER + TABLE_ROWS * TABLE_ROW + 2;
        let frame = RECT { left: scale(LEFT), top: scale(top), right: scale(LEFT + INNER), bottom: scale(bottom) };
        dialog.look.frame(dc, frame, theme.editor, theme.border);
        let header = RECT { bottom: scale(top + HEADER), ..frame };
        let (left, right) = (frame.left + line, frame.right - line);
        dialog.fill(dc, RECT { left, top: header.bottom - line, right, ..header }, theme.border);
        for (name, left) in ["Language", "Font", "Sample"].iter().zip(COLUMNS) {
            let area = RECT { left: scale(LEFT + 2 + left), ..header };
            dialog.write(dc, name, area, dialog.look.font(), theme.muted, DT_LEFT);
        }
    }
}

impl Content for SettingsWindow<'_> {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (side, height) = (dialog.look.scale(SIDE), dialog.look.scale(self.height));
        let line = dialog.look.scale(1).max(1);
        if dialog.look.glossy.get() {
            dialog.look.gloss().surface(side, height, 0, height).show(dc);
        } else {
            dialog.fill(dc, RECT { left: 0, top: 0, right: side, bottom: height }, dialog.look.theme().bar);
        }
        let edge = RECT { left: side - line, top: 0, right: side, bottom: height };
        dialog.fill(dc, edge, dialog.look.theme().border);
        let scale = |size| dialog.look.scale(size);
        // The tour is no page like those above it.
        let top = scale(self.height - BELOW - FIELD - ABOVE);
        let apart = RECT { left: scale(10), top, right: scale(SIDE - 10), bottom: top + line };
        dialog.fill(dc, apart, dialog.look.theme().border);
        if dialog.is_body_cut() {
            let cut = RECT { left: scale(LEFT), right: scale(LEFT + INNER), ..apart };
            dialog.fill(dc, cut, dialog.look.theme().border);
        }
    }

    fn paint_body(&self, dialog: &Dialog, dc: HDC) {
        let (scale, line) = (|size| dialog.look.scale(size), dialog.look.scale(1).max(1));
        for (icon, top) in &self.pages[self.page.get()].sections {
            let left = scale(LEFT);
            let (top, bottom) = (scale(*top), scale(top + TITLE));
            dialog.icon(dc, icon, RECT { left, top, right: scale(LEFT + 20), bottom });
            let rule = RECT { left, top: bottom + line, right: scale(LEFT + INNER), bottom: bottom + 2 * line };
            dialog.fill(dc, rule, dialog.look.theme().border);
        }
        if self.page.get() == FONTS_PAGE {
            self.paint_table(dialog, dc);
        }
    }

    fn draw_item(&self, dialog: &Dialog, item: &DRAWITEMSTRUCT) {
        let settings = self.settings.borrow();
        let Some((key, font)) = settings.script_fonts.get(item.itemID as usize) else { return };
        let Some(script) = scripts::find(key).map(|script| &SCRIPTS[script]) else { return };
        let (theme, scale) = (dialog.look.theme(), |size| dialog.look.scale(size));
        let (dc, row) = (item.hDC, item.rcItem);
        let has = |state: ODS_FLAGS| item.itemState.0 & state.0 != 0;
        let fill = if has(ODS_SELECTED) { dialog.look.flat().fill } else { theme.editor };
        dialog.fill(dc, row, fill);
        let line = scale(1).max(1);
        dialog.fill(dc, RECT { top: row.bottom - line, ..row }, theme.border);
        if has(ODS_FOCUS) && !has(ODS_NOFOCUSRECT) {
            let inside = RECT { bottom: row.bottom - line, ..row };
            dialog.look.frame(dc, inside, dialog.look.flat().fill, dialog.look.accent());
        }
        let remove = RECT { left: row.right - scale(REMOVE_WIDTH), ..row };
        let [language, family, sample] = COLUMNS.map(|left| row.left + scale(left));
        let words = |left, right| RECT { left, right: right - scale(8), ..row };
        dialog.write(dc, script.name, words(language, family), dialog.look.font(), theme.text, DT_LEFT);
        dialog.write(dc, font, words(family, sample), dialog.look.font(), theme.text, DT_LEFT);
        let is_hot = dialog.is_removing(item.hwndItem, item.itemID as usize);
        if is_hot {
            let size = scale(REMOVE_TILE);
            let left = remove.left + (remove.right - remove.left - size) / 2;
            let top = row.top + (row.bottom - row.top - size) / 2;
            let whole = RECT { left: 0, top: 0, right: size, bottom: size };
            let mut tile = Canvas::new(size, size);
            tile.fill(whole, &[fill]);
            tile.shape(whole, Round::all(scale(5)), &[theme.text], 40);
            tile.show_at(dc, left, top);
        }
        let colour = if is_hot { theme.text } else { theme.muted };
        dialog.write(dc, icons::CLOSE, remove, dialog.look.small_icons, colour, DT_CENTER);
        // If the font isn't there, Windows takes another one, as in the editor.
        if let Some(drawing) = &self.drawing {
            let area = RECT { top: row.top + line, bottom: row.bottom - 2 * line, ..words(sample, remove.left) };
            // Without a sample, the row still says which font it is.
            let _ = drawing.sample(dc, area, script.sample, font, [fill, theme.text]);
        }
    }

    fn role(&self, id: i32) -> Role {
        match usize::try_from(id - PAGE) {
            Ok(page) if page < PAGES.len() => Role::Page { shown: page == self.page.get(), icon: PAGES[page].1 },
            _ if samples().contains(&id) => {
                let index = (id - SAMPLE) as usize;
                let accent = Accent::ALL[index].1;
                Role::Sample { accent, name: ACCENTS[index], shown: accent == self.settings.borrow().accent() }
            }
            _ if id == TOUR => Role::Page { shown: false, icon: icons::TIP },
            _ if id == SCRIPT_FONT || id == UI_FONT => Role::Field,
            _ if (0..FONTS.len() as i32).any(|index| id == FONT + 2 * index) => Role::Field,
            _ => Role::Normal,
        }
    }

    fn activated(&self, dialog: &Dialog) {
        self.show_openers();
        dialog.set_checked(IN_MENU, default_app::in_menu());
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        let fonts = FONT..FONT + 2 * FONTS.len() as i32;
        let checks = CHECK..CHECK + CHECKS.len() as i32;
        let chosen = || dialog.chosen(id).filter(|_| code == CBN_SELCHANGE);
        if id == IDCANCEL.0 || id == TOUR {
            self.wants_tour.set(id == TOUR);
            dialog.close();
        } else if (PAGE..PAGE + PAGES.len() as i32).contains(&id) {
            self.show_page(dialog, (id - PAGE) as usize);
        } else if id == SCRIPT_TABLE {
            match code {
                REMOVE => {
                    if let Some(row) = dialog.chosen_row(id) {
                        self.show_row(dialog);
                        self.change(|settings| drop(settings.script_fonts.remove(row)));
                        self.show_script(dialog);
                    }
                }
                LBN_SELCHANGE => self.show_row(dialog),
                LBN_DBLCLK => self.choose_script_font(dialog),
                _ => {}
            }
        } else if id == DEFAULT_APP {
            default_app::choose_or_tell(dialog.window());
        } else if id == IN_MENU {
            if let Err(error) = default_app::set_in_menu(dialog.is_checked(id)) {
                dialog.set_checked(id, default_app::in_menu());
                let text = HSTRING::from(format!("Can't change the menu of Windows: {error}"));
                unsafe { MessageBoxW(Some(dialog.window()), &text, w!("Stryk"), MB_ICONWARNING) };
            }
        } else if id == SCRIPT_FONT {
            self.choose_script_font(dialog);
        } else if id == UI_FONT {
            self.choose_ui_font(dialog);
        } else if let (SCRIPT, Some(chosen)) = (id, chosen()) {
            self.script.set(chosen);
            self.show_script(dialog);
        } else if fonts.contains(&id) {
            let index = (id - FONT) as usize / 2;
            if (id - FONT) % 2 == 0 {
                self.choose_font(dialog, index);
            } else if let Some(chosen) = chosen() {
                self.change(|settings| FONTS[index].1(settings).size = self.sizes[index][chosen]);
            }
        } else if checks.contains(&id) {
            let on = dialog.is_checked(id);
            self.change(|settings| *CHECKS[(id - CHECK) as usize].1(settings) = on);
            if id == CHECK + TOOLBAR.start as i32 {
                dialog.set_coloured(on);
            }
        } else if let (INDENT, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.indent = INDENTS.start() + chosen as i32);
        } else if let (NEW_EOL, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.new_eol = if chosen == 1 { Eol::Lf } else { Eol::CrLf });
        } else if let (BULLET, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.lists.bullet = BULLETS[chosen].1);
        } else if let (NUMBER, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.lists.number = NUMBERS[chosen].1);
        } else if let (CODE_INDENT, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.code_indent = chosen as i32);
        } else if let (LANGUAGE, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.code_language = self.languages[chosen].clone());
        } else if let (MAP_WIDTH, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.minimap_width = self.map_widths[chosen]);
        } else if let (MAP_SIDE, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.minimap_side = if chosen == 0 { Side::Left } else { Side::Right });
        } else if let (MAP_COLOUR, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.minimap_colour = MapColour::ALL[chosen].1);
        } else if let (MAP_BACKGROUND, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.minimap_background = MapBackground::ALL[chosen].1);
        } else if let (FOUND, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.found_style = FoundStyle::ALL[chosen].1);
        } else if let (EXPLORER_SIDE, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.explorer_side = if chosen == 0 { Side::Left } else { Side::Right });
        } else if let (PANEL_WIDTH, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.panel_full_width = chosen == 0);
        } else if let (CLICKS, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.explorer_one_click = chosen == 1);
        } else if let (FILES_IN, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.files_in_new_window = chosen == 1);
        } else if let (FOLDERS_IN, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.folders_in_new_window = chosen == 1);
        } else if let (STYLE, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.toolbar_style = STYLES[chosen].1);
            self.show_colours(dialog);
            dialog.set_glossy(STYLES[chosen].1 == ToolbarStyle::Glossy);
        } else if let (THEME, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.theme = THEMES[chosen].1);
            dialog.set_theme(theme::of(THEMES[chosen].1));
        } else if samples().contains(&id) {
            let accent = Accent::ALL[(id - SAMPLE) as usize].1;
            self.change(|settings| settings.set_accent(accent));
            self.show_colours(dialog);
        }
    }
}
