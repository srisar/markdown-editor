//! The settings window. Every change is applied at once, so there is nothing to confirm.
use std::cell::{Cell, RefCell};

use mdcore::blocks::ListStyle;
use mdcore::code::LANGUAGES;
use mdcore::scripts::{self, SCRIPTS};
use mdcore::settings::{Font, Settings, ToolbarStyle};
use mdcore::text::Eol;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{HDC, InvalidateRect};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Result, w};

use crate::dialog::{Content, Dialog, FIELD, Role};
use crate::menu::Look;
use crate::default_app;
use crate::gloss::Gloss;
use crate::picker::{self, List, Picked};
use crate::viewer;

const WIDTH: i32 = 610;
const HEIGHT: i32 = 360;
const SIDE: i32 = 140;
const PAD: i32 = 20;
const ROW: i32 = 40;
const LEFT: i32 = SIDE + PAD;
const NAME: i32 = 130;

const PAGES: [&str; 6] = ["Fonts", "Editor", "Markdown", "Code blocks", "Toolbar", "Files"];
/// Control numbers. `PAGE + index` for pages; `FONT + 2 * index` for fonts, plus 1 for their sizes.
const PAGE: i32 = 20;
const FONT: i32 = 30;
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
/// `CHECK + index` into `CHECKS`.
const CHECK: i32 = 50;

/// If no font is chosen for a language.
const AUTOMATIC: &str = "Chosen by Windows";

const SIZES: [i32; 14] = [8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28];
const INDENTS: std::ops::RangeInclusive<i32> = 1..=8;
const BULLETS: [(&str, char); 3] = [("-  Dash", '-'), ("*  Star", '*'), ("+  Plus", '+')];
const NUMBERS: [(&str, char); 2] = [("1.  Dot", '.'), ("1)  Bracket", ')')];

const STYLES: [(&str, ToolbarStyle); 2] =
    [("Glossy buttons", ToolbarStyle::Glossy), ("Labelled groups", ToolbarStyle::Groups)];

type Get<T> = fn(&mut Settings) -> &mut T;

const FONTS: [(&str, Get<Font>); 3] = [
    ("Editor", |settings| &mut settings.editor_font),
    ("Preview", |settings| &mut settings.preview_font),
    ("Code in preview", |settings| &mut settings.code_font),
];
const CHECKS: [(&str, Get<bool>); 15] = [
    ("Close brackets and quotes as I type", |settings| &mut settings.close_brackets),
    ("Close markdown marks as I type, such as ** and `", |settings| &mut settings.close_marks),
    ("Suggest emoji after a colon, such as :smile", |settings| &mut settings.emoji),
    ("Copy or cut the whole line when nothing is selected", |settings| &mut settings.copy_line),
    ("Keep the line I'm writing in the middle", |settings| &mut settings.typewriter),
    ("Turn web addresses into links", |settings| &mut settings.syntax.links),
    ("Subscript, such as H~2~O", |settings| &mut settings.syntax.subscript),
    ("Superscript, such as x^2^", |settings| &mut settings.syntax.superscript),
    ("Highlight, such as ==important==", |settings| &mut settings.syntax.highlight),
    ("Alerts, such as > [!NOTE]", |settings| &mut settings.syntax.alerts),
    ("Show straight quotes and -- as “ ” and –", |settings| &mut settings.syntax.smart),
    ("Number the lines in the preview", |settings| &mut settings.code_numbers),
    ("Wrap long lines in the preview", |settings| &mut settings.code_wrap),
    ("Coloured icons", |settings| &mut settings.coloured_icons),
    ("Show the row for formatting", |settings| &mut settings.toolbar),
];
/// Which of them are on the pages for the editor, markdown, code and the toolbar.
const EDITOR: std::ops::Range<usize> = 0..5;
const MARKDOWN: std::ops::Range<usize> = 5..11;
const CODE: std::ops::Range<usize> = 11..13;
const TOOLBAR: std::ops::Range<usize> = 13..15;

struct SettingsWindow<'a> {
    settings: RefCell<Settings>,
    apply: &'a dyn Fn(&Settings),
    /// The choices for each font: its default first, then the installed fonts.
    choices: [List; 3],
    sizes: [Vec<i32>; 3],
    /// The language whose font is shown, as a place in `SCRIPTS`.
    script: Cell<usize>,
    /// Says which fonts are chosen for other languages.
    chosen_scripts: HWND,
    page: Cell<usize>,
    /// What is written for each choice of a language.
    languages: Vec<String>,
    /// Shows which program opens each kind of file.
    openers: Vec<HWND>,
    controls: [Vec<HWND>; PAGES.len()],
}

/// Shows the settings until the window is closed. `families` are the installed fonts, and
/// `defaults` the names of the fonts used for the editor, the preview and code by default. `script` is the
/// language to choose a font for first.
pub fn show(
    owner: HWND, look: Look, settings: &Settings, families: &[String], defaults: [&str; 3],
    script: Option<usize>, apply: &dyn Fn(&Settings),
) -> Result<()> {
    let dialog = Dialog::new(owner, look, "Settings", WIDTH, HEIGHT)?;
    let mut settings = settings.clone();
    let mut first = HWND::default();
    for (index, name) in PAGES.iter().enumerate() {
        let button = dialog.button(PAGE + index as i32, name, 10, PAD - 6 + index as i32 * 34, SIDE - 20)?;
        if index == 0 {
            first = button;
        }
    }

    let mut fonts = Vec::new();
    let mut sizes = [const { Vec::new() }; 3];
    let choices = defaults.map(|default| {
        let with = |first: String| std::iter::once(first).chain(families.iter().cloned()).collect();
        List {
            title: "fonts",
            names: with(format!("Default ({default})")),
            fonts: with(default.to_string()),
            sample: "",
            words: Vec::new(),
            can_type: false,
        }
    });
    for (index, (name, font)) in FONTS.iter().enumerate() {
        let font = font(&mut settings);
        let top = PAD + index as i32 * ROW;
        let id = FONT + 2 * index as i32;
        // This also shows a font that isn't installed here.
        let family = if font.name.is_empty() { &choices[index].names[0] } else { &font.name };
        sizes[index] = SIZES.to_vec();
        if let Err(place) = SIZES.binary_search(&font.size) {
            sizes[index].insert(place, font.size);
        }
        let size = sizes[index].iter().position(|size| *size == font.size).unwrap_or(0);
        let points: Vec<_> = sizes[index].iter().map(i32::to_string).collect();
        fonts.push(dialog.label(name, LEFT, top, NAME)?);
        let size_left = WIDTH - PAD - 66;
        fonts.push(dialog.button(id, family, LEFT + NAME, top, size_left - 8 - LEFT - NAME)?);
        fonts.push(dialog.list(id + 1, &points, size, size_left, top, 66)?);
    }

    let first_chosen = || settings.script_fonts.first().and_then(|(key, _)| scripts::find(key));
    let script = script.or_else(first_chosen).unwrap_or(0);
    let names = SCRIPTS.each_ref().map(|script| format!("{}   {}", script.name, script.sample));
    let (top, width) = (PAD + 3 * ROW + 8, 208);
    fonts.push(dialog.label("Fonts for other languages", LEFT, top, WIDTH - PAD - LEFT)?);
    fonts.push(dialog.list(SCRIPT, &names, script, LEFT, top + 32, width)?);
    let left = LEFT + width + 8;
    fonts.push(dialog.button(SCRIPT_FONT, "", left, top + 32, WIDTH - PAD - left)?);
    let chosen_scripts = dialog.note("", LEFT, top + 72, WIDTH - PAD - LEFT, 56)?;
    fonts.push(chosen_scripts);

    let mut editor = Vec::new();
    let widths = INDENTS.map(|width| format!("{width} space{}", if width == 1 { "" } else { "s" }));
    let mut widths: Vec<_> = widths.collect();
    let chosen = (settings.indent - INDENTS.start()) as usize;
    editor.push(dialog.label("Indent", LEFT, PAD, NAME)?);
    editor.push(dialog.list(INDENT, &widths, chosen, LEFT + NAME, PAD, 220)?);
    let endings = ["Windows (CRLF)", "Linux and macOS (LF)"];
    let chosen = (settings.new_eol == Eol::Lf) as usize;
    editor.push(dialog.label("New file line endings", LEFT, PAD + ROW, NAME)?);
    editor.push(dialog.list(NEW_EOL, &endings, chosen, LEFT + NAME, PAD + ROW, 220)?);
    let (mut markdown, mut code) = (Vec::new(), Vec::new());
    let ListStyle { bullet, number } = settings.lists;
    let place = |choices: &[(&str, char)], mark| choices.iter().position(|choice| choice.1 == mark).unwrap_or(0);
    markdown.push(dialog.label("New bulleted lists", LEFT, PAD, NAME)?);
    markdown.push(dialog.list(BULLET, &BULLETS.map(|choice| choice.0), place(&BULLETS, bullet), LEFT + NAME, PAD, 220)?);
    markdown.push(dialog.label("New numbered lists", LEFT, PAD + ROW, NAME)?);
    let chosen = place(&NUMBERS, number);
    markdown.push(dialog.list(NUMBER, &NUMBERS.map(|choice| choice.0), chosen, LEFT + NAME, PAD + ROW, 220)?);

    widths.insert(0, "Same as the editor".into());
    code.push(dialog.label("Indent", LEFT, PAD, NAME)?);
    code.push(dialog.list(CODE_INDENT, &widths, settings.code_indent as usize, LEFT + NAME, PAD, 220)?);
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
    code.push(dialog.label("New code blocks", LEFT, PAD + ROW, NAME)?);
    code.push(dialog.list(LANGUAGE, &names, chosen, LEFT + NAME, PAD + ROW, 220)?);

    let chosen = STYLES.iter().position(|style| style.1 == settings.toolbar_style).unwrap_or(0);
    let mut toolbar = vec![
        dialog.label("Style", LEFT, PAD, NAME)?,
        dialog.list(STYLE, &STYLES.map(|style| style.0), chosen, LEFT + NAME, PAD, 220)?,
    ];

    let mut add_checks = |range: std::ops::Range<usize>, top: i32, page: &mut Vec<HWND>| -> Result<()> {
        for (row, index) in range.enumerate() {
            let (name, value) = CHECKS[index];
            let (id, top) = (CHECK + index as i32, top + row as i32 * 32);
            page.push(dialog.check_box(id, name, *value(&mut settings), LEFT - 6, top, WIDTH - PAD - LEFT)?);
        }
        Ok(())
    };
    let below_lists = PAD + 2 * ROW + 4;
    add_checks(EDITOR, below_lists, &mut editor)?;
    add_checks(MARKDOWN, below_lists, &mut markdown)?;
    add_checks(CODE, below_lists, &mut code)?;
    add_checks(TOOLBAR, PAD + ROW + 4, &mut toolbar)?;

    let (mut files, mut openers) = (Vec::new(), Vec::new());
    for (row, ending) in default_app::ENDINGS.iter().enumerate() {
        let top = PAD + row as i32 * 32;
        files.push(dialog.label(&format!("{ending} files"), LEFT, top, NAME)?);
        openers.push(dialog.label("", LEFT + NAME, top, WIDTH - PAD - LEFT - NAME)?);
    }
    files.extend(&openers);
    let below = PAD + 3 * 32 + 12;
    let lines = [
        "Only you can change this, in the settings of Windows.",
        "Pick Markdown Editor there for each kind of file.",
    ];
    for (row, line) in lines.iter().enumerate() {
        files.push(dialog.label(line, LEFT, below + row as i32 * 24, WIDTH - PAD - LEFT)?);
    }
    files.push(dialog.button(DEFAULT_APP, "Choose in Windows settings", LEFT, below + 64, 220)?);
    dialog.button(IDCANCEL.0, "Close", WIDTH - PAD - 96, HEIGHT - 14 - FIELD, 96)?;

    let window = SettingsWindow {
        settings: RefCell::new(settings),
        apply,
        choices,
        sizes,
        script: Cell::new(script),
        chosen_scripts,
        page: Cell::new(0),
        languages,
        openers,
        controls: [fonts, editor, markdown, code, toolbar, files],
    };
    window.show_page(0);
    window.show_openers();
    window.show_script(&dialog);
    dialog.run(&window, first);
    Ok(())
}

impl SettingsWindow<'_> {
    fn show_page(&self, page: usize) {
        self.page.set(page);
        for (index, controls) in self.controls.iter().enumerate() {
            for control in controls {
                unsafe {
                    let _ = ShowWindow(*control, if index == page { SW_SHOW } else { SW_HIDE });
                }
            }
        }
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
        let chosen: Vec<String> = {
            let settings = self.settings.borrow();
            let name = |key: &str| scripts::find(key).map_or("", |script| SCRIPTS[script].name);
            settings.script_fonts.iter().map(|(key, font)| format!("{}: {font}", name(key))).collect()
        };
        let chosen = match chosen.len() {
            0 => "If a font lacks the letters of a language, Windows chooses another one for them.".to_string(),
            _ => chosen.join("  ·  "),
        };
        let field = dialog.control(SCRIPT_FONT);
        unsafe {
            let _ = SetWindowTextW(field, &HSTRING::from(self.script_font().as_deref().unwrap_or(AUTOMATIC)));
            let _ = InvalidateRect(Some(field), None, false);
            let _ = SetWindowTextW(self.chosen_scripts, &HSTRING::from(chosen));
        }
    }

    fn choose_script_font(&self, dialog: &Dialog) {
        let script = &SCRIPTS[self.script.get()];
        let Ok(families) = viewer::font_families(script.sample) else { return };
        let names: Vec<String> = std::iter::once(AUTOMATIC.to_string()).chain(families).collect();
        let mut fonts = names.clone();
        fonts[0].clear();
        let choices =
            List { title: "fonts", names, fonts, sample: script.sample, words: Vec::new(), can_type: false };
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
        let field = dialog.control(FONT + 2 * index as i32);
        let choices = &self.choices[index];
        let name = FONTS[index].1(&mut self.settings.borrow_mut()).name.clone();
        let chosen = match name.as_str() {
            "" => Some(0),
            name => choices.names.iter().position(|other| other.eq_ignore_ascii_case(name)),
        };
        let Some(picked) = pick(dialog, FONT + 2 * index as i32, choices, chosen) else { return };
        unsafe {
            let _ = SetWindowTextW(field, &HSTRING::from(&choices.names[picked]));
            let _ = InvalidateRect(Some(field), None, false);
        }
        let name = if picked == 0 { String::new() } else { choices.names[picked].clone() };
        self.change(|settings| FONTS[index].1(settings).name = name);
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

impl Content for SettingsWindow<'_> {
    fn paint(&self, dialog: &Dialog, dc: HDC) {
        let (side, height) = (dialog.look.scale(SIDE), dialog.look.scale(HEIGHT));
        let line = dialog.look.scale(1).max(1);
        if dialog.look.glossy.get() {
            Gloss::of(dialog.look.theme).surface(side, height, 0, height).show(dc);
        } else {
            dialog.fill(dc, RECT { left: 0, top: 0, right: side, bottom: height }, dialog.look.theme.bar);
        }
        let edge = RECT { left: side - line, top: 0, right: side, bottom: height };
        dialog.fill(dc, edge, dialog.look.theme.border);
    }

    fn role(&self, id: i32) -> Role {
        match usize::try_from(id - PAGE) {
            Ok(page) if page < PAGES.len() => Role::Page(page == self.page.get()),
            _ if id == SCRIPT_FONT => Role::Field,
            _ if (0..FONTS.len() as i32).any(|index| id == FONT + 2 * index) => Role::Field,
            _ => Role::Normal,
        }
    }

    fn activated(&self, _dialog: &Dialog) {
        self.show_openers();
    }

    fn default_button(&self) -> i32 {
        IDCANCEL.0
    }

    fn command(&self, dialog: &Dialog, id: i32, code: u32) {
        let fonts = FONT..FONT + 2 * FONTS.len() as i32;
        let checks = CHECK..CHECK + CHECKS.len() as i32;
        let chosen = || dialog.chosen(id).filter(|_| code == CBN_SELCHANGE);
        if id == IDCANCEL.0 {
            dialog.close();
        } else if (PAGE..PAGE + PAGES.len() as i32).contains(&id) {
            self.show_page((id - PAGE) as usize);
            for page in 0..PAGES.len() as i32 {
                unsafe {
                    let _ = InvalidateRect(Some(dialog.control(PAGE + page)), None, false);
                }
            }
        } else if id == DEFAULT_APP {
            if let Err(error) = default_app::choose(dialog.window()) {
                let text = HSTRING::from(format!("Can't show the settings of Windows: {error}"));
                unsafe { MessageBoxW(Some(dialog.window()), &text, w!("Markdown Editor"), MB_ICONWARNING) };
            }
        } else if id == SCRIPT_FONT {
            self.choose_script_font(dialog);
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
        } else if let (STYLE, Some(chosen)) = (id, chosen()) {
            self.change(|settings| settings.toolbar_style = STYLES[chosen].1);
            dialog.set_glossy(STYLES[chosen].1 == ToolbarStyle::Glossy);
        }
    }
}
