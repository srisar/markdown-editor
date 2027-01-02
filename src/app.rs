//! The main window: toolbar, editor, preview and status bar.
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use mdcore::blocks::{self, List};
use mdcore::edit::{self, Enter};
use mdcore::emoji;
use mdcore::insert;
use mdcore::languages::{Kind, LANGUAGES, Language, kind_of, without_added};
use mdcore::links::{Target, classify};
use mdcore::model::{Document, Syntax, parse_open, unchanged};
use mdcore::pairs::{self, Typed};
use mdcore::scripts;
use mdcore::settings::{Design, Font, Mode, Settings, Side, View};
use mdcore::style::State;
use mdcore::text::{self, Encoding, Eol};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::{OleInitialize, RevokeDragDrop};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimePreciseAsFileTime};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, GetProcessTimes};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, EM_CANUNDO, EM_SETSEL, MEASUREITEMSTRUCT, NMHDR, ODT_MENU, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, PWSTR, Result, w};

mod aside;
mod blocked;
mod changes;
mod code_editing;
mod completing;
mod explorer;
mod finding;
mod hints;
mod minimap;
mod panel;
mod plain_text;
mod preview_editing;
mod replacing;
mod review;
mod searching;
mod sliding;
mod source;
mod start_page;
mod tab_bar;
mod table_editing;
mod tabs;
mod toolbar_menu;

use crate::about;
use crate::bulb::WM_BULB;
use crate::motion::WM_FRAME;
use crate::clipboard::{self, Content};
use crate::code_colours::{CHANGES, FOLD_MARGIN};
use crate::commands as cmd;
use crate::dialog::Dialog;
use crate::file_changes;
use crate::files::{self, Stamp};
use crate::find_bar::{FindBar, Shown, WM_FIELD_PAINTED};
use crate::folder;
use crate::git;
use crate::hunt;
use crate::icons;
use crate::instance::{self, Family};
use crate::link_box::{self, Answer};
use crate::menu::{self, Menu};
use crate::menu_bar::MenuBar;
use crate::sci::*;
use crate::row_list::RowList;
use crate::script_fonts::{self, ScriptFonts};
use crate::scroll_bar::{self, ScrollBar, WM_BAR_MOVED, WM_MARK_PRESSED};
use crate::settings_window;
use crate::suggestions::WM_SUGGESTED;
use crate::table_grid;
use crate::theme::{self, LIGHT, Theme, bgr};
use crate::toolbar::{self, Toolbar};
use crate::toolbar_buttons::Hidden;
use crate::ui_font;
use crate::updates;
use crate::welcome;
use crate::viewer::{
    self, Viewer, WM_VIEWER_BUTTON, WM_VIEWER_LINK, WM_VIEWER_PRESSED, WM_VIEWER_PRESSING, WM_VIEWER_SCROLLED, WM_VIEWER_TYPED, WM_VIEWER_ZOOM,
};

const NAME: &str = "Stryk";
/// The argument that shows the guide.
const GUIDE: &str = "--help";
/// The argument for an empty window.
const NEW_WINDOW: &str = "--new";
/// The argument that keeps the window on top from the start.
const ON_TOP: &str = "--on-top";
/// The window with the guide has a property of this name. A document could have the same title.
const GUIDE_MARK: PCWSTR = w!("StrykGuide");
/// `lparam` is a `Box<Parsed>`.
const WM_PARSED: u32 = WM_APP + 1;
/// `wparam` is 1 if the window came to the front.
const WM_CHECK_FILE: u32 = WM_APP + 2;
/// There may be files that other programs handed over.
const WM_OPEN_FILES: u32 = WM_APP + 3;
/// `lparam` is a `Box<folder::Read>`.
const WM_FOLDER_READ: u32 = WM_APP + 4;
const WM_FOLLOW_TABS: u32 = WM_APP + 5;
/// `lparam` is a `Box<folder::Changed>`.
const WM_FOLDER_CHANGED: u32 = WM_APP + 6;
/// `lparam` is a `Box<folder::Walked>`.
const WM_FOLDER_WALKED: u32 = WM_APP + 7;
// `WM_APP + 8` is `WM_FIELD_PAINTED`.
/// `lparam` is a `Box<hunt::Catch>`.
const WM_SEARCHED: u32 = WM_APP + 9;
/// `lparam` is a `Box<git::Answer>`.
const WM_GIT: u32 = WM_APP + 41;
/// `lparam` is a `Box<changes::Compared>`.
const WM_COMPARED: u32 = WM_APP + 42;
/// `lparam` is a `Box<git::Texts>`.
const WM_REVIEWED: u32 = WM_APP + 43;
/// `lparam` is a `Box<git::Done>`.
const WM_GIT_DONE: u32 = WM_APP + 44;
/// `lparam` is a `Box<Vec<String>>`.
const WM_BRANCHES: u32 = WM_APP + 45;
/// `lparam` is a `Box<file_changes::Done>`.
const WM_REPLACED: u32 = WM_APP + 48;
/// `lparam` is a `Box<git::aside::Looked>`.
const WM_ASIDES: u32 = WM_APP + 50;
/// Git knows about a new name.
const WM_RENAMED: u32 = WM_APP + 51;
// The next ones are those of the viewer and of scroll bars.
/// Shows the tour for new users.
const WM_SHOW_TOUR: u32 = WM_APP + 40;
/// How long to wait for others that start at the same time, in milliseconds.
const WAIT_FOR_OTHERS: u32 = 5000;

const STATUS: i32 = 26;
/// Between the toolbar and the text of the editor.
const ABOVE_TEXT: i32 = 10;
/// Which of the kinds of files in a file dialog is all of them, counted from 1. It always comes last.
const ALL_FILES: u32 = 3;
const MARKDOWN_FILES: &str = "*.md;*.markdown;*.mdown;*.mkd";
const SPLITTER: i32 = 6;
/// The folder next to a document that receives its pictures.
const PICTURES: &str = "images";
/// What the kinds of alerts are called, and how they are written.
const ALERTS: [(&str, &str); 5] = [
    ("Note", "NOTE"), ("Tip", "TIP"), ("Important", "IMPORTANT"), ("Warning", "WARNING"), ("Caution", "CAUTION"),
];
/// The preview's font unless another is chosen. The editor's depends on what is installed.
const SANS: &str = "Segoe UI";
/// The editor's font unless another is chosen. It comes with Windows.
const EDITOR_FONT: &str = "Consolas";

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

fn app() -> Option<Rc<App>> {
    APP.with_borrow(Clone::clone)
}

struct Parsed {
    /// That of the job.
    number: usize,
    doc: Arc<Document>,
    prefix: usize,
    suffix: usize,
}

struct Fonts {
    text: HFONT,
    icons: HFONT,
    small_icons: HFONT,
}

pub struct App {
    hwnd: HWND,
    sci: Sci,
    viewer: Rc<Viewer>,
    map: minimap::Minimap,
    /// The scroll bars at the side of the editor and below it.
    bars: [ScrollBar; 2],
    settings: RefCell<Settings>,
    /// What they were when they were read or saved, to notice what was changed in this window.
    saved: RefCell<Settings>,
    /// Where the program put this window beside another one.
    aside: Cell<Option<RECT>>,
    /// Whether a file was open in this window.
    had_files: Cell<bool>,
    config: Option<PathBuf>,
    family: Family,
    /// Files that other programs handed over, and that aren't open yet.
    waiting: RefCell<Vec<PathBuf>>,
    /// All documents, in the order of their tabs, and which of them is in use.
    tabs: RefCell<Vec<tabs::Tab>>,
    tab: Cell<usize>,
    tab_bar: tab_bar::TabBar,
    explorer: explorer::Explorer,
    panel: panel::Panel,
    /// Whether the document is only there because there always has to be one, and nobody asked for it.
    no_file: Cell<bool>,
    start_page: start_page::StartPage,
    path: RefCell<Option<PathBuf>>,
    encoding: Cell<Encoding>,
    /// Whether another encoding was chosen since the file was saved.
    /// The encoding of the file, which can be another one than it will be saved in.
    saved_encoding: Cell<Encoding>,
    /// Whether all line ends were changed, which can be undone.
    is_converted: Cell<bool>,
    stamp: Cell<Option<Stamp>>,
    /// Whether the user kept the text when the file was deleted and another one took its place.
    is_kept: Cell<bool>,
    /// The file in the folder of the settings that has the text from last time, until it is saved or given up.
    kept: RefCell<Option<PathBuf>>,
    theme: Cell<&'static Theme>,
    /// The default font for code in the preview.
    mono: &'static str,
    fonts: RefCell<Fonts>,
    /// Those that an open dialog still used when others were made.
    old_fonts: RefCell<Vec<HFONT>>,
    toolbar: Toolbar,
    /// The columns and rows that a new table gets.
    table_size: Cell<(usize, usize)>,
    /// A short message shown in the status bar until the next key press.
    notice: RefCell<String>,
    status: RefCell<Vec<plain_text::Part>>,
    /// The part of the status bar under the mouse, by its command.
    status_hot: Cell<Option<u16>>,
    /// Whether the small window for a line is open.
    asks_line: Cell<bool>,
    /// Whether the mouse is on the three dots of a folded block.
    on_dots: Cell<bool>,
    dragging_splitter: Cell<bool>,
    /// Whether the mouse is on the edge between editor and preview.
    is_splitter_hot: Cell<bool>,
    /// The toolbar button whose menu is open.
    open_menu: Cell<Option<u16>>,
    sliding: sliding::Sliding,
    /// While this window shows the guide, the view for documents. Nothing can be typed then.
    guide: Cell<Option<View>>,
    /// The place in the text that goes to the top of the preview when that is ready.
    wanted_top: Cell<Option<usize>>,
    changes: changes::Changes,
    completing: completing::Completing,
    hints: hints::Hints,
    parser: Sender<Job>,
    /// Counts the documents that were shown, so that what was parsed for one doesn't end up in the next.
    number: Cell<usize>,
    parsing: Cell<bool>,
    /// The text changed while the last version was still being parsed.
    stale: Cell<bool>,
    viewer_ready: Cell<bool>,
    words: Cell<usize>,
    /// Whether the preview, rather than the editor, was scrolled last.
    viewer_leads: Cell<bool>,
    /// Where the editor was put to follow the preview; that scroll must not echo back.
    followed_to: Cell<isize>,
    preview: preview_editing::PreviewEditing,
    find: FindBar,
    measure: Option<PathBuf>,
    editor_painted: Cell<Option<f64>>,
}

struct Job {
    number: usize,
    text: String,
    /// Plain text has none: its words are only counted.
    syntax: Option<Syntax>,
    /// The place from `open_place` that is shown as what it is about to be.
    open: Option<usize>,
    /// What the preview shows now, to find out what changed.
    before: Arc<Document>,
}

/// Parses on its own thread, so typing never waits for a large document.
fn start_parser(hwnd: HWND, jobs: Receiver<Job>) {
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        for Job { number, text, syntax, open, before } in jobs {
            let doc = Arc::new(match syntax {
                Some(syntax) => parse_open(&text, syntax, open),
                None => Document { words: text.split_whitespace().count(), ..Default::default() },
            });
            let (prefix, suffix) = unchanged(&before.blocks, &doc.blocks);
            let parsed = Box::into_raw(Box::new(Parsed { number, doc, prefix, suffix }));
            let window = Some(HWND(window as _));
            unsafe {
                if PostMessageW(window, WM_PARSED, WPARAM(0), LPARAM(parsed as isize)).is_err() {
                    drop(Box::from_raw(parsed));
                }
            }
        }
    });
}

pub fn run() -> Result<()> {
    let mut arguments = std::env::args_os().skip(1).peekable();
    let mut measure = None;
    if arguments.peek().is_some_and(|argument| argument == "--measure-startup") {
        arguments.next();
        measure = arguments.next().map(PathBuf::from);
    }
    let is_on_top = arguments.next_if(|argument| argument == ON_TOP).is_some();
    let is_guide = arguments.next_if(|argument| argument == GUIDE).is_some();
    let mut is_new = arguments.next_if(|argument| argument == NEW_WINDOW).is_some();
    let mut files: Vec<_> = arguments.map(|path| std::path::absolute(&path).unwrap_or(path.into())).collect();

    let config = config_folder();
    let family = Family::new(config.as_deref());
    // Neither of these takes files that are opened in Windows.
    let is_apart = is_guide || measure.is_some();
    let mut lock = None;
    if !is_apart {
        // Several files can be opened at once, each with a program of its own. The first of them opens the window.
        lock = family.lock(if is_new { 0 } else { WAIT_FOR_OTHERS });
    }
    // Without settings, this is the first start.
    let first = || Settings { tour_waits: true, ..Settings::default() };
    let settings = read_settings(config.as_deref(), family).unwrap_or_else(first);
    if !is_apart && !is_new && !files.is_empty() {
        let mut seen = HashSet::new();
        files.retain(|path| seen.insert(path.clone()));
        let folders: Vec<_> = files.iter().filter(|path| path.is_dir()).cloned().collect();
        let has_folder = !folders.is_empty();
        let wants_own = if has_folder { settings.folders_in_new_window } else { settings.files_in_new_window };
        if wants_own && folders.len() > 1 {
            // A window has one folder.
            files.retain(|path| !folders[1..].contains(path));
            for folder in &folders[1..] {
                start_another([folder])?;
            }
        }
        if family.hand_over(&files, has_folder, wants_own) {
            return Ok(());
        }
        is_new = wants_own && family.has_window();
    }

    unsafe {
        OleInitialize(None)?;
        icons::load();
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: w!("Stryk"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("Stryk"), &HSTRING::from(NAME),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1200, 800,
            None, None, Some(instance), None,
        )?;
        set_window_icons(hwnd, GetDpiForWindow(hwnd));

        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mono = viewer::mono_font(&dwrite);
        let (parser, jobs) = channel();
        start_parser(hwnd, jobs);
        let state = toolbar::State {
            view: settings.view,
            heading: 0,
            has_text: true,
            typing: settings.view != View::Preview,
            in_table: false,
            in_code: false,
            undo: false,
            redo: false,
            second: settings.toolbar,
            kind: Kind::Markdown,
            comments: false,
            wrap: settings.wrap,
            numbers: settings.line_numbers,
            spaces: settings.spaces,
            map: settings.minimap,
            explorer: Some(false),
            design: settings.design,
            group_names: settings.group_names,
            coloured: settings.coloured_icons,
            hidden: Hidden::read(&settings.hidden_buttons),
            on_top: false,
            asks_line: false,
            searches: false,
            find: Shown::Closed,
            case: false,
            word: false,
            found: false,
        };
        let sci = Sci::new(hwnd, instance)?;
        scroll_bar::hide_windows_bars(sci.hwnd);
        let bar = |is_across| ScrollBar::new(hwnd, sci.hwnd, hwnd, is_across);
        let app = Rc::new(App {
            hwnd,
            bars: [bar(false)?, bar(true)?],
            sci,
            viewer: Viewer::new(hwnd, instance, dwrite, viewer_fonts(&settings, mono), code_look(&settings))?,
            map: minimap::Minimap::new(hwnd, instance)?,
            config,
            family,
            waiting: RefCell::default(),
            tabs: RefCell::default(),
            tab: Cell::new(0),
            tab_bar: tab_bar::TabBar::new(hwnd, instance)?,
            explorer: explorer::Explorer::new(hwnd, instance)?,
            panel: panel::Panel::new(hwnd, instance)?,
            no_file: Cell::new(true),
            start_page: Default::default(),
            sliding: Default::default(),
            path: RefCell::new(None),
            encoding: Cell::new(Encoding::Utf8),
            stamp: Cell::new(None),
            is_kept: Cell::default(),
            kept: RefCell::default(),
            theme: Cell::new(&LIGHT),
            mono,
            old_fonts: RefCell::default(),
            fonts: RefCell::new(create_fonts(&settings.ui_font, GetDpiForWindow(hwnd) as i32)),
            toolbar: Toolbar::new(hwnd, state),
            table_size: Cell::new(table_grid::USUAL),
            notice: RefCell::default(),
            status: RefCell::default(),
            status_hot: Cell::new(None),
            asks_line: Cell::new(false),
            on_dots: Cell::new(false),
            saved_encoding: Cell::new(Encoding::Utf8),
            is_converted: Cell::new(false),
            dragging_splitter: Cell::new(false),
            is_splitter_hot: Cell::new(false),
            open_menu: Cell::new(None),
            guide: Cell::new(None),
            wanted_top: Cell::default(),
            changes: Default::default(),
            completing: Default::default(),
            hints: Default::default(),
            parser,
            number: Cell::new(0),
            parsing: Cell::new(false),
            stale: Cell::new(false),
            viewer_ready: Cell::new(false),
            words: Cell::new(0),
            viewer_leads: Cell::new(false),
            followed_to: Cell::new(-1),
            preview: Default::default(),
            find: FindBar::new(hwnd, instance)?,
            measure,
            editor_painted: Cell::new(None),
            saved: RefCell::new(settings.clone()),
            settings: RefCell::new(settings),
            aside: Cell::new(None),
            had_files: Cell::new(false),
        });
        APP.set(Some(app.clone()));
        save_text_on_crash();
        if is_guide {
            app.guide.set(Some(app.view()));
            SetPropW(hwnd, GUIDE_MARK, Some(HANDLE(1 as _)))?;
        }
        // Another window may have the files from last time.
        let is_first = !is_apart && !family.has_window();
        let reopens = is_first && !is_new;
        if !is_apart {
            // Before the files are read: that can end in a message, and then others can already bring theirs.
            family.join(hwnd);
        }
        app.start(&files, is_new, is_first, reopens)?;
        drop(lock);
        if is_on_top {
            app.switch_on_top();
        }
        if app.settings.borrow().tour_waits && !is_apart && !is_new && files.is_empty() {
            // Once the window is there. Whoever opens a file wants to see that.
            PostMessageW(Some(hwnd), WM_SHOW_TOUR, WPARAM(0), LPARAM(0))?;
        }

        let (accelerators, searching) = (cmd::accelerators(true)?, cmd::accelerators(false)?);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            if message.message == WM_DROPFILES {
                app.dropped(HDROP(message.wParam.0 as _));
                continue;
            }
            let window = message.hwnd;
            let is_elsewhere =
                app.find.is_field(window) || app.explorer.is_part(window) || app.panel.is_part(window);
            let accelerators = if is_elsewhere { searching } else { accelerators };
            if app.find_key(&message)
                || TranslateAcceleratorW(hwnd, accelerators, &message) != 0
                || app.key_pressed(&message)
                || app.dots_pressed(&message)
                || app.preview_key(&message)
                || app.typed(&message)
            {
                continue;
            }
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    // Release the drawing surfaces now: Direct2D crashes if that is left until the process ends.
    let app = APP.take();
    // Files that arrived during the last question, to which the answer was to close.
    let files = app.map(|app| app.waiting.take()).unwrap_or_default();
    if !files.is_empty() {
        start_another(files)?;
    }
    Ok(())
}

impl App {
    fn start(&self, files: &[PathBuf], is_new: bool, is_first: bool, reopens: bool) -> Result<()> {
        unsafe {
            // Accept files dropped anywhere, including on the editor.
            let _ = RevokeDragDrop(self.sci.hwnd);
            self.sci.send(SCI_SETDRAGDROPENABLED, 0, 0);
            let search = &self.panel.search;
            for window in [
                self.hwnd, self.sci.hwnd, self.viewer.hwnd, self.map.hwnd, self.tab_bar.hwnd, self.explorer.hwnd,
                self.explorer.list.hwnd, self.panel.hwnd, search.list.hwnd, search.edit, self.panel.review.list.hwnd,
                self.panel.review.hwnd, self.panel.review.edit, self.panel.replace.edit, self.panel.aside.list.hwnd,
            ] {
                DragAcceptFiles(window, true);
            }
        }
        self.stack_parts();
        self.tabs.borrow_mut().push(tabs::Tab::new(self.sci.text()));
        self.sci.send(SCI_SETEOLMODE, eol_mode(self.settings.borrow().new_eol) as usize, 0);
        self.apply_look();
        self.apply_editor_options();
        if let Some(view) = self.guide.take() {
            self.show_text(include_str!("../assets/help.md"), Encoding::Utf8, None);
            self.set_kind(Kind::Markdown);
            self.sci.send(SCI_SETREADONLY, 1, 0);
            self.guide.set(Some(view));
            self.settings.borrow_mut().view = View::Preview;
            self.update_status();
        } else {
            if is_first {
                self.reopen(reopens && self.settings.borrow().reopen, files.is_empty());
            }
            for file in files {
                self.open_file(file);
            }
            self.drop_first_if_empty();
            if reopens && files.is_empty() {
                self.reopen_folder();
                self.update_status();
            }
            if self.is_untouched() {
                self.set_kind(Kind::Plain);
            }
        }
        self.update_title();

        let (window, maximized) = {
            let settings = self.settings.borrow();
            (settings.window, settings.maximized && !self.shows_guide())
        };
        unsafe {
            if let Some([x, y, width, height]) = window {
                // These are beside the windows that are there, and not exactly on top of one.
                let is_beside = self.shows_guide() || is_new;
                let places = if is_beside { self.family.places() } else { Vec::new() };
                let mut steps = (1..9).map(|step| self.scale(40 * step));
                let free = steps.find(|aside| !places.contains(&(x + aside, y + aside)));
                let aside = if is_beside { free.unwrap_or(self.scale(40)) } else { 0 };
                let (x, y) = (x + aside, y + aside);
                let area = RECT { left: x, top: y, right: x + width, bottom: y + height };
                // The monitor it was on may be gone.
                if !MonitorFromRect(&area, MONITOR_DEFAULTTONULL).is_invalid() {
                    let mut placement = WINDOWPLACEMENT {
                        length: size_of::<WINDOWPLACEMENT>() as u32,
                        rcNormalPosition: area,
                        ..Default::default()
                    };
                    placement.showCmd = SW_HIDE.0 as u32;
                    SetWindowPlacement(self.hwnd, &placement)?;
                    self.aside.set((aside > 0).then_some(area));
                }
            }
            self.arrange();
            let _ = ShowWindow(self.hwnd, if maximized { SW_SHOWMAXIMIZED } else { SW_SHOW });
            let _ = UpdateWindow(self.hwnd);
            let _ = UpdateWindow(self.sci.hwnd);
            self.focus_document();
        }
        self.text_changed();
        Ok(())
    }

    fn scale(&self, size: i32) -> i32 {
        size * unsafe { GetDpiForWindow(self.hwnd) } as i32 / 96
    }

    fn view(&self) -> View {
        if self.is_plain() { View::Editor } else { self.settings.borrow().view }
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        client
    }

    /// From where to where the text and the tabs go, beside the files of a folder.
    fn text_area(&self) -> std::ops::Range<i32> {
        self.beside_explorer(self.explorer_room())
    }

    fn beside_explorer(&self, explorer: i32) -> std::ops::Range<i32> {
        let right = self.client().right;
        if self.is_explorer_right() { 0..right - explorer } else { explorer..right }
    }

    /// Left edge of the divider between editor and preview.
    fn splitter_x(&self) -> i32 {
        self.splitter_in(&self.text_area())
    }

    fn splitter_in(&self, area: &std::ops::Range<i32>) -> i32 {
        let width = area.end - area.start;
        let least = self.scale(120).min(width / 2);
        area.start + ((width as f32 * self.settings.borrow().split) as i32).clamp(least, (width - least).max(least))
    }

    /// Where the text starts, below the toolbar and the tabs.
    fn top(&self) -> i32 {
        self.toolbar.height(self.client().right, &self.menu_look()) + self.tab_bar_height()
    }

    /// Positions the tabs, the editor and the preview.
    fn arrange(&self) {
        self.arrange_text();
        self.arrange_find();
        self.redraw();
    }

    /// The same while the mouse drags an edge between them. Windows only paints when no message from the mouse is
    /// waiting, so without this, nothing could be seen until it rests.
    fn arrange_for_drag(&self) {
        self.hide_words();
        self.arrange_text();
        let client = self.client();
        let top = self.top() - self.tab_bar_height();
        let below = RECT { top, bottom: client.bottom - self.scale(STATUS), ..client };
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(&below), false);
            // In this order nothing is painted twice. The last one is for all that is left, such as the scroll bars.
            for window in [self.hwnd, self.sci.hwnd, self.map.hwnd] {
                let _ = RedrawWindow(Some(window), None, None, RDW_UPDATENOW | RDW_NOCHILDREN);
            }
            let _ = RedrawWindow(Some(self.hwnd), None, None, RDW_UPDATENOW | RDW_ALLCHILDREN);
        }
    }

    fn arrange_text(&self) {
        let client = self.client();
        let (top, tabs) = (self.top(), self.tab_bar_height());
        let (area, before) = (self.text_area(), self.tab_bar.size().0);
        let (left, width) = (area.start, area.end - area.start);
        // The panel with the search can go below the explorer too.
        let is_full = self.settings.borrow().panel_full_width;
        let lowest = client.bottom - self.scale(STATUS);
        let is_covered = self.sliding.panel.get().is_some();
        self.arrange_explorer(top - tabs, if is_full && !is_covered { self.text_bottom() } else { lowest });
        unsafe {
            let shown = if tabs > 0 { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = SetWindowPos(
                self.tab_bar.hwnd, None, left, top - tabs, width, tabs, SWP_NOZORDER | SWP_NOACTIVATE | shown,
            );
        }
        if tabs > 0 && !(self.sliding.is_frame.get() && before == width) {
            self.place_row((before != width).then(|| self.tab.get()));
        }
        self.arrange_panel();
        let seen = (self.text_bottom() - top).max(0);
        // The panel covers the rest while it slides.
        let height = if is_covered { (lowest - top).max(0) } else { seen };
        let sides = |area: &std::ops::Range<i32>| match self.view() {
            _ if self.is_blank() => (None, None),
            View::Editor => (Some((area.start, area.end - area.start)), None),
            View::Preview => (None, Some((area.start, area.end - area.start))),
            View::Split => {
                let divider = self.splitter_in(area);
                let right = divider + self.scale(SPLITTER);
                (Some((area.start, divider - area.start)), Some((right, (area.end - right).max(0))))
            }
        };
        let (editor, preview) = sides(&area);
        // How wide they are, which is more than can be seen while the explorer slides.
        let is_moving = self.sliding.explorer.get().is_some();
        let (editor_size, preview_size) = if is_moving { sides(&self.beside_explorer(0)) } else { (editor, preview) };
        let width_of = |size: Option<(i32, i32)>| size.map_or(0, |(_, width)| width);
        // Without wrapping, there is room for a bar below, even while all lines are short.
        let bar = self.scale(scroll_bar::ROOM);
        let below = if self.settings.borrow().wrap { 0 } else { bar };
        let place = |window: HWND, area: Option<(i32, i32)>, above: i32, below: i32| unsafe {
            let _ = match area {
                Some((x, width)) => {
                    SetWindowPos(
                        window, None, x, top + above, width, (height - above - below).max(0),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                }
                None => SetWindowPos(
                    window, None, 0, 0, 0, 0,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
                ),
            };
        };
        let above = self.scale(ABOVE_TEXT);
        let place_bar = |bar: &ScrollBar, area: Option<(i32, i32)>, above: i32| {
            let (top, bottom) = (top + above, top + height);
            bar.place(area.map(|(x, width)| RECT { left: x, top, right: x + width, bottom }));
        };
        let (last, _) = sides(&self.beside_explorer(self.explorer_width()));
        let map = last.map_or(0, |(_, width)| self.give_map_room(width));
        // The map has its own bar.
        let side = if map > 0 { map } else { bar };
        let [text, beside] = match editor {
            Some((x, width)) => {
                let is_left = map > 0 && self.settings.borrow().minimap_side == Side::Left;
                let (text, beside) = if is_left { (x + side, x) } else { (x, x + width - side) };
                [Some((text, (width - side).max(0))), Some((beside, side))]
            }
            None => [None, None],
        };
        self.cut_editor(text.filter(|_| is_moving && preview.is_some()).map(|(_, width)| (width, height)));
        place(self.sci.hwnd, text.map(|(x, _)| (x, (width_of(editor_size) - side).max(0))), above, below);
        place(self.map.hwnd, beside.filter(|_| map > 0), above, 0);
        place_bar(&self.bars[0], beside.filter(|_| map == 0), above);
        let across = text.filter(|_| below > 0).map(|(x, width)| {
            let bottom = top + seen;
            RECT { left: x, top: (bottom - below).max(top), right: x + width, bottom }
        });
        self.bars[1].place(across);
        // Until there is something to show, the window's own background looks calmer.
        let preview = preview.filter(|_| self.viewer_ready.get());
        place(self.viewer.hwnd, preview.map(|(x, _)| (x, (width_of(preview_size) - bar).max(0))), 0, 0);
        place_bar(&self.viewer.bar, preview.map(|(x, width)| (x + width - bar, bar)), 0);
    }

    /// Positions the fields of the bar for Find and Replace.
    fn arrange_find(&self) {
        let look = self.menu_look();
        self.find.arrange(self.toolbar.find_places(self.client().right, &look).as_ref(), &look);
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    /// Gives the keyboard to the text, or to the files while none of them is open.
    fn focus_document(&self) {
        if self.is_blank() {
            if !self.focus_files() {
                let _ = unsafe { SetFocus(Some(self.hwnd)) };
            }
            return;
        }
        let window = if self.view() == View::Preview || self.in_preview() { self.viewer.hwnd } else { self.sci.hwnd };
        unsafe {
            let _ = SetFocus(Some(window));
        }
    }

    // ---- Appearance

    fn apply_look(&self) {
        let theme = theme::of(self.settings.borrow().mode);
        let dark = theme.dark;
        self.theme.set(theme);
        let Font { name, size } = self.settings.borrow().editor_font.clone();
        script_fonts::set_editor(ScriptFonts::new(&self.settings.borrow()));
        self.sci.set_look(theme, if name.is_empty() { EDITOR_FONT } else { &name }, size);
        self.sci.set_found_look(theme, self.settings.borrow().found_style);
        self.place_marks();
        self.apply_zoom();
        unsafe {
            let value = windows::core::BOOL::from(dark);
            let _ = DwmSetWindowAttribute(
                self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const value).cast(), size_of_val(&value) as u32,
            );
            set_menu_theme(dark);
        }
        for bar in &self.bars {
            bar.set_look(theme, theme.editor);
        }
        self.give_look();
        self.map_changed();
        self.redraw();
    }

    /// Tells all parts of the window what they look like.
    fn give_look(&self) {
        self.hide_words();
        self.hide_bulb();
        let look = self.menu_look();
        self.toolbar.set_look(&look);
        self.tab_bar.set_look(&look);
        self.explorer.set_look(&look);
        self.set_panel_look();
        self.find.set_look(&look);
    }

    /// The icons stay, as the settings are open and show some of them.
    fn change_ui_font(&self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        let font = ui_font::create(&self.settings.borrow().ui_font, dpi);
        let old = std::mem::replace(&mut self.fonts.borrow_mut().text, font);
        self.give_look();
        let _ = unsafe { DeleteObject(old.into()) };
        self.arrange();
        self.redraw();
    }

    /// Makes the fonts for menus, buttons and icons anew.
    fn renew_fonts(&self, dpi: i32) {
        let fonts = create_fonts(&self.settings.borrow().ui_font, dpi);
        let old = self.fonts.replace(fonts);
        self.give_look();
        let mut old_fonts = self.old_fonts.borrow_mut();
        old_fonts.extend([old.text, old.icons, old.small_icons]);
        if !self.is_asking() {
            // An open dialog still uses them.
            for font in old_fonts.drain(..) {
                let _ = unsafe { DeleteObject(font.into()) };
            }
        }
    }

    fn apply_editor_options(&self) {
        let wrap = if self.settings.borrow().wrap { SC_WRAP_WORD } else { SC_WRAP_NONE };
        self.sci.send(SCI_SETWRAPMODE, wrap as usize, 0);
        let (indent, typewriter, past_end) = {
            let settings = self.settings.borrow();
            (settings.indent, settings.typewriter, settings.scroll_past_end)
        };
        self.sci.send(SCI_SETTABWIDTH, indent as usize, 0);
        self.set_indent(self.kind());
        let spaces = self.settings.borrow().spaces;
        let shown = if spaces { SCWS_VISIBLEALWAYS } else { SCWS_VISIBLEINSELECTION };
        self.sci.send(SCI_SETVIEWWS, shown as usize, 0);
        self.sci.send(SCI_SETVIEWEOL, spaces as usize, 0);
        let policy = if typewriter { CARET_STRICT | CARET_EVEN } else { CARET_EVEN };
        self.sci.send(SCI_SETYCARETPOLICY, policy as usize, 0);
        // The last line can only be in the middle if there may be nothing below it.
        self.sci.send(SCI_SETENDATLASTLINE, !(typewriter || past_end) as usize, 0);
        self.size_margins();
    }

    fn size_margins(&self) {
        let numbers = self.settings.borrow().line_numbers;
        let digits = self.sci.send(SCI_GETLINECOUNT, 0, 0).max(100).ilog10() as usize + 1;
        let width = if numbers {
            let text = self.sci.send_str(SCI_TEXTWIDTH, STYLE_LINENUMBER as usize, &"9".repeat(digits));
            text as i32 + self.scale(10)
        } else {
            0
        };
        self.sci.send(SCI_SETMARGINWIDTHN, 0, width as isize);
        // There is also room for them before Git has answered, so that the text doesn't move to the side later.
        let changes = if self.has_change_margin() { self.scale(12) } else { 0 };
        if changes > 0 {
            self.sci.set_change_look(self.theme.get(), changes);
        }
        self.sci.send(SCI_SETMARGINWIDTHN, CHANGES, changes as isize);
        self.sci.send(SCI_SETMARGINWIDTHN, FOLD_MARGIN, self.fold_margin() as isize);
        let side = self.scale(if numbers { 8 } else { 18 }) as isize;
        self.sci.send(SCI_SETMARGINLEFT, 0, side);
        self.sci.send(SCI_SETMARGINRIGHT, 0, self.scale(12) as isize);
    }

    fn zoom(&self, change: Option<i32>) {
        {
            let mut settings = self.settings.borrow_mut();
            settings.zoom = change.map_or(0, |change| (settings.zoom + change).clamp(-6, 30));
        }
        self.apply_zoom();
        self.sync_viewer();
        self.update_status();
    }

    fn apply_zoom(&self) {
        let zoom = self.settings.borrow().zoom;
        self.sci.send(SCI_SETZOOM, zoom as usize, 0);
        self.give_lines_room();
        let (fonts, code) = {
            let settings = self.settings.borrow();
            (viewer_fonts(&settings, self.mono), code_look(&settings))
        };
        self.viewer.set_look(self.theme.get(), fonts, code, self.zoom_factor());
        self.size_margins();
    }

    /// Makes the lines of the editor high enough for the fonts of other languages.
    fn give_lines_room(&self) {
        let settings = self.settings.borrow();
        let Font { name, size } = &settings.editor_font;
        let dpi = unsafe { GetDpiForWindow(self.sci.hwnd) } as f32;
        let pixels = (size + settings.zoom).max(2) as f32 * dpi / 72.0;
        let name = if name.is_empty() { EDITOR_FONT } else { name };
        let room = ScriptFonts::new(&settings).line_room(name, pixels);
        drop(settings);
        self.sci.set_line_room(room);
    }

    /// Zooming adds points to the editor's text; the preview grows by the same factor.
    fn zoom_factor(&self) -> f32 {
        let settings = self.settings.borrow();
        let size = settings.editor_font.size;
        (size + settings.zoom).max(2) as f32 / size as f32
    }

    /// `page` is the one to show first.
    fn show_settings(&self, page: usize) {
        self.follow_saved();
        let field = self.find.focused();
        let shown = viewer::font_families("").and_then(|families| {
            let settings = self.settings.borrow().clone();
            let defaults = [EDITOR_FONT, SANS, self.mono];
            // The language that is in the text is probably the one that needs another font.
            let script = self.sci.with_text(scripts::first_in);
            let apply = |settings: &Settings| self.apply_settings(settings);
            settings_window::show(self.hwnd, self.menu_look(), &settings, &families, defaults, script, page, &apply)
        });
        match field {
            Some(field) => self.find.focus(field),
            None => self.focus_document(),
        }
        match shown {
            Ok(wants_tour) => {
                self.save_settings();
                if wants_tour {
                    self.show_tour();
                }
            }
            Err(error) => self.notify(&format!("Can't show the settings: {error}")),
        }
    }

    /// Shows what the program can do. A new user sees that once by itself.
    fn show_tour(&self) {
        self.follow_saved();
        self.settings.borrow_mut().tour_waits = false;
        // Another window that opens meanwhile doesn't show it too.
        self.save_settings();
        let field = self.find.focused();
        let settings = self.settings.borrow().clone();
        let apply = |settings: &Settings| self.apply_settings(settings);
        let shown = welcome::show(self.hwnd, self.menu_look(), &settings, self.mono, &apply);
        match field {
            Some(field) => self.find.focus(field),
            None => self.focus_document(),
        }
        self.save_settings();
        match shown {
            Ok(Some(command)) => self.command(command),
            Ok(None) => {}
            Err(error) => self.notify(&format!("Can't show the tour: {error}")),
        }
    }

    /// Shows a window that has to be closed before going on.
    fn show_window(&self, what: &str, show: fn(HWND, menu::Look) -> Result<()>) {
        let field = self.find.focused();
        let shown = show(self.hwnd, self.menu_look());
        match field {
            Some(field) => self.find.focus(field),
            None => self.focus_document(),
        }
        if let Err(error) = shown {
            self.notify(&format!("Can't {what}: {error}"));
        }
    }

    fn apply_settings(&self, settings: &Settings) {
        let before = self.settings.replace(settings.clone());
        let fonts = |settings: &Settings| {
            [&settings.editor_font, &settings.preview_font, &settings.code_font].map(Font::clone)
        };
        let has_new_fonts = fonts(&before) != fonts(settings) || before.script_fonts != settings.script_fonts;
        if has_new_fonts || before.mode != settings.mode {
            self.apply_look();
        } else if code_look(&before) != code_look(settings) {
            self.apply_zoom();
        }
        if before.ui_font != settings.ui_font {
            self.change_ui_font();
        }
        if before.git != settings.git {
            self.ask_git();
        }
        if before.light_bulb != settings.light_bulb {
            self.hide_bulb();
        }
        if before.same_word != settings.same_word {
            self.look_up();
        }
        if before.found_style != settings.found_style {
            self.sci.set_found_look(self.theme.get(), settings.found_style);
        }
        if before.syntax != settings.syntax {
            self.text_changed();
        }
        self.apply_editor_options();
        if before.typewriter != settings.typewriter {
            self.sci.send(SCI_SCROLLCARET, 0, 0);
        }
        // Text without a line break yet has no line endings of its own to keep.
        if self.sci.send(SCI_GETLINECOUNT, 0, 0) == 1 {
            self.sci.send(SCI_SETEOLMODE, eol_mode(settings.new_eol) as usize, 0);
        }
        self.sync_viewer();
        self.update_status();
        let places = |settings: &Settings| {
            let map = (settings.minimap, settings.minimap_width, settings.minimap_bar, settings.minimap_side);
            let sides = (settings.explorer_side, settings.panel_full_width);
            let toolbar = (settings.toolbar, settings.design, settings.group_names);
            (toolbar, settings.wrap, map, sides)
        };
        if places(&before) != places(settings) {
            self.arrange();
        }
        if before.explorer_hidden != settings.explorer_hidden {
            self.follow_hidden_setting();
        }
        if before.accent() != settings.accent() {
            self.redraw();
            self.tab_bar.redraw();
        }
        if (before.accent(), before.coloured_icons) != (settings.accent(), settings.coloured_icons) {
            self.explorer.redraw();
            self.panel.redraw();
        }
        let look = |settings: &Settings| (settings.minimap_side, settings.minimap_colour, settings.minimap_background);
        if look(&before) != look(settings) {
            self.map_changed();
            self.redraw();
        }
    }

    fn update_title(&self) {
        self.ask_git_soon();
        let path = self.path.borrow();
        self.had_files.set(self.had_files.get() || path.is_some());
        let name = path.as_deref().and_then(Path::file_name).map_or("Untitled".into(), |n| n.to_string_lossy());
        let name = if self.shows_guide() { "Help".into() } else { name };
        let mark = if self.modified() { "● " } else { "" };
        let title = window_title(mark, self.folder_name().as_deref(), (!self.is_blank()).then_some(&name));
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(title));
        }
        self.tab_bar.redraw();
        self.follow_tabs_later();
    }

    fn shows_guide(&self) -> bool {
        self.guide.get().is_some()
    }

    /// Whether the caret is where text can be typed.
    fn can_type(&self) -> bool {
        !self.shows_guide() && !self.is_blank() && (self.view() != View::Preview || self.in_preview())
    }

    /// Opens the guide in a window of its own, or goes to that if it is open.
    fn open_guide(&self) {
        if self.shows_guide() {
            return;
        }
        unsafe {
            let mut last = None;
            while let Ok(window) = FindWindowExW(None, last, w!("Stryk"), None) {
                if !GetPropW(window, GUIDE_MARK).is_invalid() {
                    if IsIconic(window).as_bool() {
                        let _ = ShowWindow(window, SW_RESTORE);
                    }
                    if self.is_on_top() {
                        // It would open behind this one.
                        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
                        let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
                    }
                    let _ = SetForegroundWindow(window);
                    return;
                }
                last = Some(window);
            }
        }
        if let Err(error) = self.open_another([GUIDE]) {
            self.notify(&format!("Can't open the guide: {error}"));
        }
    }

    fn notify(&self, message: &str) {
        *self.notice.borrow_mut() = message.to_string();
        self.redraw_status();
    }

    fn redraw_status(&self) {
        let mut area = self.client();
        area.top = area.bottom - self.scale(STATUS);
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(&area), false);
        }
    }

    /// Whether the window stays in front of those of other programs.
    fn is_on_top(&self) -> bool {
        let style = unsafe { GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) };
        style as u32 & WS_EX_TOPMOST.0 != 0
    }

    /// Opens another window, which would be behind this one if only this one stayed on top.
    fn open_another(&self, arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> io::Result<()> {
        let mut all: Vec<OsString> = self.is_on_top().then(|| ON_TOP.into()).into_iter().collect();
        all.extend(arguments.into_iter().map(|argument| argument.as_ref().to_os_string()));
        start_another(all)
    }

    /// Only for this window, and until it is closed.
    fn switch_on_top(&self) {
        let wanted = !self.is_on_top();
        let put = |place| {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            unsafe { SetWindowPos(self.hwnd, Some(place), 0, 0, 0, 0, flags) }
        };
        // The window of the toolbar's tips is always on top. While it is, Windows can do nothing and call it a success,
        // so this takes it down first.
        let mut done = put(HWND_NOTOPMOST);
        if wanted {
            done = done.and_then(|()| put(HWND_TOPMOST));
        }
        self.update_status();
        if let Err(error) = done {
            self.notify(&format!("Can't keep the window on top: {error}"));
        }
    }

    /// Shows on the toolbar what can be done at the caret, which is in a line with this heading level.
    fn update_toolbar(&self, heading: usize) {
        let can = |question| self.sci.send(question, 0, 0) != 0;
        let settings = self.settings.borrow();
        let state = toolbar::State {
            view: self.view(),
            heading,
            has_text: !self.is_blank(),
            typing: self.can_type(),
            in_table: self.in_table(),
            in_code: self.in_code(),
            undo: can(SCI_CANUNDO),
            redo: can(SCI_CANREDO),
            second: settings.toolbar,
            kind: self.kind(),
            comments: self.has_comments(),
            wrap: settings.wrap,
            numbers: settings.line_numbers,
            spaces: settings.spaces,
            map: settings.minimap,
            explorer: self.explorer_state(),
            design: settings.design,
            group_names: settings.group_names,
            coloured: settings.coloured_icons,
            hidden: Hidden::read(&settings.hidden_buttons),
            on_top: self.is_on_top(),
            asks_line: self.asks_line.get(),
            find: self.find.shown.get(),
            searches: self.is_opener_open(panel::Page::Search),
            case: self.find.case.get(),
            word: self.find.word.get(),
            found: !self.find.matches.borrow().is_empty(),
        };
        drop(settings);
        let had_second = self.toolbar.has_second();
        if self.toolbar.set_state(state) {
            if self.toolbar.has_second() == had_second {
                self.redraw();
            } else {
                // The row comes or goes, because all buttons for one kind of file are hidden.
                self.arrange();
            }
        }
    }

    fn update_status(&self) {
        let caret = self.sci.send(SCI_GETCURRENTPOS, 0, 0) as usize;
        let line = self.sci.line_at(caret);
        let start = self.sci.line_range(line);
        // Only the start of the line matters, and lines can be very long.
        let heading = insert::heading_level(&self.sci.text_in(start.start..start.end.min(start.start + 7)));
        self.update_toolbar(heading);
        let status = self.status_parts();
        if *self.status.borrow() != status {
            *self.status.borrow_mut() = status;
            self.redraw_status();
        }
    }

    fn paint(&self) {
        let theme = self.theme.get();
        let client = self.client();
        let look = self.menu_look();
        let (bar, status) = (self.top(), client.bottom - self.scale(STATUS));
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.hwnd, &mut paint);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            let RECT { left, top, right, bottom } = paint.rcPaint;
            // Nothing else is shown at the end, and it takes less time without it.
            IntersectClipRect(dc, left, top, right, bottom);
            let fill = |area: RECT, colour: u32| {
                let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                FillRect(dc, &area, brush);
                let _ = DeleteObject(brush.into());
            };
            let area = |left, top, right, bottom| RECT { left, top, right, bottom };
            let pixel = self.scale(1).max(1);
            fill(client, theme.page);
            if let Some(above) = self.above_map() {
                fill(above, self.map_background());
            }
            // It takes the longest, and dragging an edge doesn't change it.
            if paint.rcPaint.top < bar - self.tab_bar_height() {
                self.toolbar.draw(dc, client.right, &look);
            }
            if let Some(places) = self.toolbar.find_places(client.right, &look) {
                self.find.draw(dc, &places, &look);
            }
            fill(area(0, status, client.right, client.bottom), theme.bar);
            fill(area(0, status, client.right, status + pixel), theme.border);
            if self.is_blank() {
                self.draw_start_page(dc, &look);
            } else if self.view() == View::Split {
                let x = self.splitter_x();
                fill(area(x, bar, x + self.scale(SPLITTER), self.text_bottom()), theme.bar);
                if self.is_splitter_hot.get() || self.dragging_splitter.get() {
                    let x = x + (self.scale(SPLITTER) - look.held_edge()) / 2;
                    fill(area(x, bar, x + look.held_edge(), self.text_bottom()), look.accent());
                }
            }

            let fonts_text = self.fonts.borrow().text;
            let write = |text: &str, mut area: RECT, colour: u32, font: HFONT, format| {
                if text.is_empty() {
                    return; // `DrawTextW` crashes on empty text.
                }
                let mut units: Vec<u16> = text.encode_utf16().collect();
                SelectObject(dc, font.into());
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                DrawTextW(dc, &mut units, &mut area, format | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            };
            let pad = self.scale(12);
            self.draw_openers(dc, self.status_hot.get());
            self.draw_branch(dc);
            let parts = self.branch_parts();
            let start = parts.last().map_or(self.end_of_openers(), |(_, _, area)| area.right) + pad;
            let end = self.status_places().last().map_or(client.right - pad, |(_, part)| part.left);
            let line = area(start, status + pixel, end.max(start), client.bottom);
            self.draw_status(dc, |text, area, colour, align| write(text, area, colour, fonts_text, align));
            write(&self.notice.borrow(), line, theme.text, fonts_text, DT_LEFT | DT_END_ELLIPSIS);

            let _ = BitBlt(screen, 0, 0, client.right, client.bottom, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, before);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(self.hwnd, &paint);
        }
    }

    // ---- Keeping the preview up to date

    fn text_changed(&self) {
        if self.parsing.get() || self.is_changing() {
            self.stale.set(true);
            return;
        }
        self.parsing.set(true);
        self.stale.set(false);
        let open = self.open_line();
        let _ = self.parser.send(Job {
            number: self.number.get(),
            text: self.sci.with_text(str::to_string),
            syntax: self.syntax(),
            open,
            before: self.viewer.document(),
        });
    }

    /// What the document is parsed with.
    fn syntax(&self) -> Option<Syntax> {
        (!self.is_plain()).then(|| self.settings.borrow().syntax)
    }

    fn parsed(&self, parsed: Parsed) {
        if parsed.number != self.number.get() {
            return;
        }
        self.words.set(parsed.doc.words);
        let empty = parsed.doc.blocks.is_empty();
        self.viewer.set_document(parsed.doc, parsed.prefix, parsed.suffix);
        self.parsing.set(false);
        if !self.viewer_ready.replace(true) {
            self.arrange();
        }
        if let Some(top) = self.wanted_top.take() {
            self.viewer.show_source(top, 0.0);
        }
        if self.in_preview() {
            self.show_preview_caret();
        } else if !self.viewer_leads.get() {
            self.sync_viewer();
        }
        self.update_status();
        if self.stale.get() {
            self.text_changed();
        }
        if self.measure.is_some() {
            self.viewer.paint_now();
            self.report_startup(empty);
        }
    }

    /// The first line on the screen, and which part of it if it is wrapped. Folding doesn't change what it means.
    fn top_line(&self) -> (usize, isize) {
        let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        let line = self.sci.send(SCI_DOCLINEFROMVISIBLE, first as usize, 0) as usize;
        (line, first - self.sci.send(SCI_VISIBLEFROMDOCLINE, line, 0))
    }

    fn show_at_top(&self, (line, part): (usize, isize)) {
        let first = self.sci.send(SCI_VISIBLEFROMDOCLINE, line, 0) + part;
        self.sci.send(SCI_SETFIRSTVISIBLELINE, first.max(0) as usize, 0);
    }

    /// Number of screen lines in the document, counting wrapped lines.
    fn screen_lines(&self) -> isize {
        // The line after the last one starts where they all end.
        self.sci.send(SCI_VISIBLEFROMDOCLINE, self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize, 0)
    }

    /// Scrolls the preview to match the editor. The point that is matched moves from the
    /// top of the pane to the bottom as you scroll, so both reach their ends together.
    fn sync_viewer(&self) {
        if self.view() != View::Split {
            return;
        }
        let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        let most = (self.screen_lines() - self.sci.send(SCI_LINESONSCREEN, 0, 0)).max(1);
        let fraction = (first as f32 / most as f32).clamp(0.0, 1.0);
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.sci.hwnd, &mut client);
        }
        let y = (client.bottom as f32 * fraction) as isize;
        let byte = self.sci.send(SCI_CHARPOSITIONFROMPOINT, self.scale(2) as usize, y);
        self.viewer.show_source(byte.max(0) as usize, fraction);
    }

    fn sync_editor(&self) {
        self.viewer_leads.set(true);
        let Some((byte, fraction)) = self.viewer.source_position() else { return };
        let line = self.sci.line_at(byte.min(self.sci.len()));
        let range = self.sci.line_range(line);
        let rows = self.sci.send(SCI_WRAPCOUNT, line, 0).max(1);
        let row = rows * byte.saturating_sub(range.start) as isize / (range.len() as isize + 1);
        let screen = self.sci.send(SCI_LINESONSCREEN, 0, 0) as f32;
        let target = self.sci.send(SCI_VISIBLEFROMDOCLINE, line, 0) + row.min(rows - 1);
        let first = (target as f32 - fraction * screen).round().max(0.0);
        self.sci.send(SCI_SETFIRSTVISIBLELINE, first as usize, 0);
        self.followed_to.set(self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0));
    }

    // ---- Files

    fn modified(&self) -> bool {
        let is_changed = || self.sci.send(SCI_GETMODIFY, 0, 0) != 0;
        self.encoding.get() != self.saved_encoding.get() || self.is_kept.get() || is_changed()
    }

    /// Whether a dialog or a message is open that has to be closed before going on.
    fn is_asking(&self) -> bool {
        !unsafe { IsWindowEnabled(self.hwnd) }.as_bool()
    }

    fn ask(&self, text: &str, buttons: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        unsafe { MessageBoxW(Some(self.hwnd), &HSTRING::from(text), &HSTRING::from(NAME), buttons) }
    }

    fn name(&self) -> String {
        let path = self.path.borrow();
        path.as_deref().and_then(Path::file_name).map_or("Untitled".into(), |n| n.to_string_lossy().into())
    }

    /// Offers to save the text, which has changes or whose file is lost. Returns false if the user wants to stay.
    fn may_discard(&self, is_lost: bool) -> bool {
        let name = self.name();
        let question = if is_lost {
            format!("The file {name} was deleted or renamed by another program.\n\nSave its text again before closing?")
        } else {
            format!("Save changes to {name}?")
        };
        match self.ask(&question, MB_YESNOCANCEL | MB_ICONWARNING) {
            IDYES => self.save(),
            IDNO => true,
            _ => false,
        }
    }

    fn read(&self, path: &Path) -> Option<(String, Encoding)> {
        match std::fs::read(path) {
            Ok(bytes) => Some(text::decode(&bytes)),
            // Opening a name that doesn't exist yet starts a new file there.
            Err(error) if error.kind() == io::ErrorKind::NotFound && !path.is_dir() => {
                Some((String::new(), Encoding::Utf8))
            }
            Err(error) => {
                self.ask(&format!("Can't open {}.\n\n{error}", path.display()), MB_ICONERROR);
                None
            }
        }
    }

    fn show_text(&self, content: &str, encoding: Encoding, path: Option<&Path>) {
        self.show_text_from(content, encoding, path, path.and_then(files::stamp));
    }

    fn show_text_from(&self, content: &str, encoding: Encoding, path: Option<&Path>, stamp: Option<Stamp>) {
        if let Some(view) = self.guide.take() {
            self.sci.send(SCI_SETREADONLY, 0, 0);
            self.set_view(view);
            let _ = unsafe { RemovePropW(self.hwnd, GUIDE_MARK) };
            self.family.join(self.hwnd);
        }
        self.leave_preview();
        // The text that was here is given up.
        self.forget_kept();
        let kind = match path {
            None => Kind::Plain,
            // It is only read again.
            Some(path) if self.path.borrow().as_deref() == Some(path) => self.kind(),
            Some(path) => kind_of(path, content),
        };
        let eol = eol_mode(text::detect_eol(content).unwrap_or(self.settings.borrow().new_eol));
        self.keep_result(|| self.sci.load(content));
        self.sci.send(SCI_SETEOLMODE, eol as usize, 0);
        self.set_kind(kind);
        self.map_changed();
        self.encoding.set(encoding);
        self.saved_encoding.set(encoding);
        self.is_converted.set(false);
        self.is_kept.set(false);
        self.stamp.set(stamp);
        *self.path.borrow_mut() = path.map(Path::to_path_buf);
        self.viewer_leads.set(false);
        self.viewer.reset(path.and_then(Path::parent).map(Path::to_path_buf));
        self.size_margins();
        self.update_title();
        self.update_status();
        if path.is_some() {
            self.set_no_file(false);
        }
    }

    fn open(&self) {
        for path in self.choose_files() {
            self.open_file(&path);
        }
    }

    fn save(&self) -> bool {
        let path = self.path.borrow().clone();
        let Some(path) = path else { return self.save_as() };
        let now = files::stamp(&path);
        if now.is_some() && now != self.stamp.get() {
            let question = format!(
                "{} was changed by another program since you opened it.\n\nReplace it with your version?",
                self.name()
            );
            if self.ask(&question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
                return false;
            }
        }
        if now.is_none() && path.parent().is_some_and(files::is_gone) {
            self.notify(&format!("The folder of {} isn't there any more", self.name()));
            return self.save_as();
        }
        self.write(&path)
    }

    fn save_as(&self) -> bool {
        let Some(path) = self.choose_file() else { return false };
        if self.tab_of(&path).is_some_and(|tab| tab != self.tab.get()) {
            self.ask(&format!("{} is open in another tab.\n\nClose it first, or choose another name.", path.display()), MB_ICONERROR);
            return false;
        }
        if !self.write(&path) {
            return false;
        }
        if self.shows_guide() {
            // That was a copy. The guide itself isn't a file.
            return true;
        }
        let before = self.path.replace(Some(path.clone()));
        self.set_no_file(false);
        self.follow_name(before.as_deref(), &path);
        // Pictures are found relative to the file.
        self.viewer.reset(path.parent().map(Path::to_path_buf));
        self.sync_viewer();
        self.settings.borrow_mut().add_recent(&path.to_string_lossy());
        self.update_title();
        true
    }

    fn write(&self, path: &Path) -> bool {
        let before = self.encoding.get();
        let (bytes, encoding) = self.sci.with_text(|content| text::encode(content, before));
        if let Err(error) = files::save(path, &bytes) {
            self.ask(&format!("Can't save {}.\n\n{error}", path.display()), MB_ICONERROR);
            return false;
        }
        self.encoding.set(encoding);
        self.saved_encoding.set(encoding);
        self.stamp.set(files::stamp(path));
        self.is_kept.set(false);
        self.forget_kept();
        self.sci.send(SCI_SETSAVEPOINT, 0, 0);
        self.update_title();
        self.update_status();
        self.notify(if encoding == before { "Saved" } else { "Saved as UTF-8, because the old encoding can't hold this text" });
        true
    }

    /// Notices when another program changed the open file.
    fn check_file(&self) {
        let path = self.path.borrow().clone();
        let Some(path) = path else { return };
        // Another computer may not be there. This is done each time the window comes to the front.
        let now = files::soon(&path, files::stamp);
        let has_text = self.stamp.get().is_some() && self.sci.len() > 0;
        if now.is_none() && has_text && files::soon(&path, files::is_gone) {
            // From now on, this is the only copy of the text.
            self.stamp.set(Some(files::LOST));
        }
        if now.is_none() || now == self.stamp.get() {
            return;
        }
        // Ask only once per change.
        let was_lost = self.stamp.replace(now) == Some(files::LOST);
        let is_no = |question: String| self.ask(&question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES;
        let name = self.name();
        if self.modified()
            && is_no(format!("{name} was changed by another program.\n\nLoad the new version and lose your changes?"))
        {
            // It stays unsaved, even if all changes are undone.
            self.is_kept.set(true);
            return self.update_title();
        }
        let Some((content, encoding)) = self.read(&path) else {
            self.is_kept.set(was_lost);
            return self.update_title();
        };
        if was_lost && !self.modified() {
            if self.sci.with_text(|text| text == content) {
                return;
            }
            let question = format!(
                "{name} was deleted, and now there is another file with this name.\n\nLoad that one and lose the text \
                 that is here?"
            );
            if is_no(question) {
                self.is_kept.set(true);
                return self.update_title();
            }
        }
        self.show_again(&path, &content, encoding);
        self.notify("Reloaded: the file was changed by another program");
    }

    /// Shows what the file in use has now, at the same place.
    fn show_again(&self, path: &Path, content: &str, encoding: Encoding) {
        let (top, caret) = (self.top_line(), self.sci.selection().start);
        self.show_text(content, encoding, Some(path));
        let caret = caret.min(self.sci.len());
        self.sci.select(caret..caret);
        self.show_at_top(top);
    }

    /// Asks for the files to open.
    fn choose_files(&self) -> Vec<PathBuf> {
        let code: Vec<_> = LANGUAGES.iter().map(patterns).collect();
        let every = format!("{MARKDOWN_FILES};*.txt;*.log;{}", code.join(";"));
        let kinds = [("Markdown, text and source code", every), ("Markdown", MARKDOWN_FILES.into()), all_files()];
        let mut buffer = vec![0u16; 65536];
        let flags = OFN_ALLOWMULTISELECT | OFN_EXPLORER;
        if self.file_dialog(PCWSTR(filters(&kinds).as_ptr()), false, flags, &mut buffer).is_none() {
            return Vec::new();
        }
        // The folder, and then the names in it. A single file is one path.
        let mut parts = buffer.split(|unit| *unit == 0).take_while(|part| !part.is_empty()).map(String::from_utf16_lossy);
        let first = PathBuf::from(parts.next().unwrap_or_default());
        let names: Vec<_> = parts.map(|name| first.join(name)).collect();
        if names.is_empty() { vec![first] } else { names }
    }

    /// Asks where to save the document.
    fn choose_file(&self) -> Option<PathBuf> {
        let mut buffer = [0u16; 32768];
        {
            let suggested = match &*self.path.borrow() {
                Some(path) if path.parent().is_some_and(files::is_gone) => self.name(),
                Some(path) => path.to_string_lossy().into_owned(),
                None => match self.kind() {
                    Kind::Markdown => "Untitled.md".into(),
                    Kind::Plain => "Untitled.txt".into(),
                    Kind::Code(language) if has_own_name(language) => language.name.into(),
                    Kind::Code(language) => format!("Untitled.{}", language.ends[0]),
                },
            };
            for (slot, unit) in buffer.iter_mut().zip(suggested.encode_utf16().take(32000)) {
                *slot = unit;
            }
        }
        let (markdown, text) = (("Markdown", MARKDOWN_FILES.to_string()), ("Text", "*.txt".to_string()));
        let kinds = match self.kind() {
            Kind::Markdown => [markdown, text, all_files()],
            Kind::Plain => [text, markdown, all_files()],
            Kind::Code(language) => [(language.name, patterns(language)), text, all_files()],
        };
        self.file_dialog(PCWSTR(filters(&kinds).as_ptr()), true, OPEN_FILENAME_FLAGS(0), &mut buffer)
    }

    /// What is added to the name of a file that is saved without an ending. Some do without one, such as a Makefile.
    fn ending(&self) -> Option<&'static str> {
        if self.path.borrow().as_ref().is_some_and(|path| path.extension().is_none()) {
            return None;
        }
        match self.kind() {
            Kind::Markdown => Some("md"),
            Kind::Plain => Some("txt"),
            Kind::Code(language) => (!has_own_name(language)).then_some(language.ends[0]),
        }
    }

    fn choose_open(&self, filter: PCWSTR) -> Option<PathBuf> {
        self.file_dialog(filter, false, OPEN_FILENAME_FLAGS(0), &mut [0u16; 32768])
    }

    fn file_dialog(
        &self, filter: PCWSTR, save: bool, more: OPEN_FILENAME_FLAGS, buffer: &mut [u16],
    ) -> Option<PathBuf> {
        let flags = if save {
            OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST
        } else {
            OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST
        };
        let ending = self.ending();
        // Windows adds the ending of the chosen kind of files by itself, so that has to be "All files" for no ending.
        let default = HSTRING::from(ending.unwrap_or_default());
        let mut request = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: filter,
            nFilterIndex: if save && ending.is_none() { ALL_FILES } else { 1 },
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrDefExt: if save && ending.is_some() { PCWSTR(default.as_ptr()) } else { PCWSTR::null() },
            Flags: flags | more | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
            ..Default::default()
        };
        let chosen = unsafe {
            if save { GetSaveFileNameW(&mut request) } else { GetOpenFileNameW(&mut request) }
        };
        let end = buffer.iter().position(|&unit| unit == 0)?;
        let path = chosen.as_bool().then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..end])))?;
        // One that is there already was picked with its ending.
        let without = ending.filter(|_| save && !path.exists()).and_then(|ending| without_added(&path, ending));
        let Some(without) = without else { return Some(path) };
        let question = format!("{} already exists.\n\nReplace it?", without.display());
        let is_free = !without.exists();
        (is_free || self.ask(&question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) == IDYES).then_some(without)
    }

    /// Pictures dropped on the window are added to the document; other files are opened.
    fn dropped(&self, drop: HDROP) {
        let paths = clipboard::files(drop);
        unsafe { DragFinish(drop) };
        let (pictures, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| insert::is_picture(path));
        if !others.is_empty() {
            let files: Vec<_> = others.iter().filter(|path| path.is_file()).cloned().collect();
            // There is room for one.
            if let Some(folder) = others.iter().find(|path| path.is_dir()) {
                unsafe {
                    // There can be a question, and the program that they came from is still in front.
                    let _ = SetForegroundWindow(self.hwnd);
                }
                self.open_wanted_folder(folder, &files);
            } else {
                files.iter().for_each(|file| self.open_file(file));
            }
        } else if self.is_blank() {
            self.notify("Open the text first that the picture should go into");
        } else if self.is_plain() {
            self.notify("Pictures can only go into markdown");
        } else if self.in_code() || (self.view() == View::Preview && !self.in_preview()) {
            self.notify("Click where the picture should go, then drop it again");
        } else if !pictures.is_empty()
            && let Some(base) = self.picture_base()
        {
            self.insert_pictures(&base, &pictures);
        }
    }

    fn follow_link(&self, href: &str) {
        let base = self.path.borrow().as_deref().and_then(Path::parent).map(Path::to_path_buf);
        match classify(base.as_deref(), href) {
            Target::Anchor(name) => {
                if !self.viewer.go_to_anchor(&name) {
                    self.notify("There is no heading with that name");
                }
            }
            Target::Web(address) => unsafe {
                ShellExecuteW(Some(self.hwnd), w!("open"), &HSTRING::from(address), None, None, SW_SHOWNORMAL);
            },
            Target::Document(path) if path.is_file() => self.open_file(&path),
            Target::Document(path) => self.notify(&format!("{} doesn't exist", path.display())),
            Target::Blocked => self.notify("For safety, this kind of link isn't opened"),
        }
    }

    /// Takes over what other windows have saved: the last files and folders, and which windows open new ones.
    fn follow_saved(&self) {
        let Some(saved) = read_settings(self.config.as_deref(), self.family) else { return };
        let (own, before) = (&mut *self.settings.borrow_mut(), &mut *self.saved.borrow_mut());
        let all = own.merged(before, &saved);
        for (settings, from) in [(own, &all), (before, &saved)] {
            settings.recent.clone_from(&from.recent);
            settings.recent_folders.clone_from(&from.recent_folders);
            settings.git_folders.clone_from(&from.git_folders);
            settings.files_in_new_window = from.files_in_new_window;
            settings.folders_in_new_window = from.folders_in_new_window;
        }
    }

    fn save_settings(&self) {
        let mut placement =
            WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        // This asks for the view in the settings.
        let spots = self.open_spots();
        let mut settings = self.settings.borrow_mut();
        let guide = self.guide.get();
        let is_known = unsafe { GetWindowPlacement(self.hwnd, &mut placement) }.is_ok();
        if guide.is_none() && is_known {
            let RECT { left, top, right, bottom } = placement.rcNormalPosition;
            // Where the program put it beside another one is no place to keep.
            if self.aside.get() != Some(placement.rcNormalPosition) {
                settings.window = Some([left, top, right - left, bottom - top]);
            }
            settings.maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32;
        }
        if guide.is_none() {
            (settings.open, settings.front) = self.open_files();
            settings.spots = spots;
            self.keep_folder(&mut settings);
        }
        if let Some(folder) = &self.config {
            // Losing settings is not worth interrupting anyone for.
            let _ = std::fs::create_dir_all(folder);
            let view = guide.unwrap_or(settings.view);
            let own = Settings { view, ..settings.clone() };
            // Several windows can be closed at once.
            let _lock = self.family.lock_settings();
            let saved = files::read_settings(folder).filter(|text| !text.trim().is_empty());
            let saved = saved.map(|text| Settings::parse(&text));
            let mut all = saved.as_ref().map_or(own.clone(), |saved| own.merged(&self.saved.borrow(), saved));
            if guide.is_none() {
                // One that only had a folder leaves the files of the others.
                if self.had_files.get() {
                    (all.open, all.front, all.spots) = (own.open.clone(), own.front, own.spots.clone());
                } else if let Some(saved) = &saved {
                    (all.open, all.front, all.spots) = (saved.open.clone(), saved.front, saved.spots.clone());
                }
                if self.has_folder() {
                    (all.explorer, all.folder, all.folders) = (own.explorer, own.folder.clone(), own.folders.clone());
                }
            }
            let _ = files::save(&folder.join("settings.txt"), all.serialize().as_bytes());
            self.saved.replace(own);
        }
    }

    // ---- Editing

    /// Handles keys the editor should treat specially. Returns true if it did.
    fn key_pressed(&self, message: &MSG) -> bool {
        if message.message != WM_KEYDOWN || message.hwnd != self.sci.hwnd {
            return false;
        }
        if !self.notice.borrow().is_empty() {
            self.notify("");
        }
        let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
        let key = VIRTUAL_KEY(message.wParam.0 as u16);
        let paste = (down(VK_CONTROL) && key == VK_V) || (down(VK_SHIFT) && key == VK_INSERT);
        if paste && !down(VK_MENU) {
            return self.paste_files_or_picture();
        }
        if self.sci.send(SCI_AUTOCACTIVE, 0, 0) != 0 {
            return false;
        }
        if self.key_for_words(key) {
            return true;
        }
        if key == VK_ESCAPE && self.find.is_open() {
            self.hide_find();
            return true;
        }
        let selection = self.sci.selection();
        let line = self.sci.line_at(selection.start);
        let is_plain = self.is_plain();
        if key == VK_TAB && !is_plain && !down(VK_CONTROL) && !down(VK_MENU) && self.state_before(line).in_code() {
            self.indent_code(down(VK_SHIFT));
            return true;
        }
        let (copy, cut) = (key == VK_C || key == VK_INSERT, key == VK_X);
        if (copy || cut) && down(VK_CONTROL) && !down(VK_SHIFT) && !down(VK_MENU) && selection.is_empty() {
            self.copy(cut);
            return true;
        }
        if down(VK_CONTROL) || down(VK_MENU) || !selection.is_empty() || self.sci.send(SCI_GETSELECTIONS, 0, 0) != 1 {
            return false;
        }
        let caret = selection.start;
        let line = self.sci.line_at(caret);
        let range = self.sci.line_range(line);
        let before = self.sci.text_in(range.start..caret);
        let after = self.sci.text_in(caret..range.end);
        match key {
            VK_BACK if pairs::erases_pair(&before, &after, self.pairs(line)) => {
                self.change(caret - 1..caret + 1, "", caret - 1..caret - 1);
            }
            VK_RETURN if matches!(self.kind(), Kind::Code(_)) => self.enter_in_code(caret, &before, &after),
            VK_RETURN if is_plain => {
                // The next line starts below the text of this one.
                let indent = &before[..before.len() - before.trim_start_matches([' ', '\t']).len()];
                let inserted = format!("{}{indent}", self.eol());
                self.change(caret..caret, &inserted, caret + inserted.len()..caret + inserted.len());
                self.sci.send(SCI_SCROLLCARET, 0, 0);
            }
            _ if is_plain => return false,
            VK_RETURN if !down(VK_SHIFT) => match edit::enter(&before, &after) {
                Enter::Plain => return false,
                Enter::Continue(prefix) => {
                    let eol = self.eol();
                    let inserted = format!("{eol}{prefix}");
                    self.change(caret..caret, &inserted, caret + inserted.len()..caret + inserted.len());
                }
                Enter::EndList(len) => {
                    self.change(range.start..range.start + len, "", range.start..range.start);
                }
                Enter::EndQuote(len) => {
                    let eol = self.eol();
                    let caret = range.start + eol.len();
                    self.change(range.start..range.start + len, eol, caret..caret);
                }
            },
            VK_TAB => {
                let is_item = !matches!(edit::enter(&format!("{before}{after}x"), ""), Enter::Plain);
                if !is_item {
                    return false;
                }
                let indent = self.settings.borrow().indent as isize;
                let step = if down(VK_SHIFT) { -indent } else { indent };
                let indent = (self.sci.send(SCI_GETLINEINDENTATION, line, 0) + step).max(0);
                let from_end = range.end - caret;
                self.sci.send(SCI_SETLINEINDENTATION, line, indent);
                let caret = self.sci.line_range(line).end - from_end;
                self.sci.select(caret..caret);
            }
            _ => return false,
        }
        true
    }

    /// Handles characters that close themselves or finish an emoji's name. Returns true if it did.
    fn typed(&self, message: &MSG) -> bool {
        if message.message != WM_CHAR || message.hwnd != self.sci.hwnd {
            return false;
        }
        let Some(c) = char::from_u32(message.wParam.0 as u32).filter(char::is_ascii_punctuation) else {
            return false;
        };
        let asks = |question| self.sci.send(question, 0, 0);
        if asks(SCI_GETSELECTIONS) != 1 || asks(SCI_GETOVERTYPE) != 0 {
            return false;
        }
        let std::ops::Range { start, end } = self.sci.selection();
        let line = self.sci.line_at(start);
        let before = self.sci.text_in(self.sci.line_range(line).start..start);
        if c == ':'
            && start == end
            && self.suggests_emoji(line)
            && let Some(name) = emoji::query(&before)
            && let Some(found) = emoji::find(name)
        {
            self.insert_emoji(start - name.len() - 1, found);
            return true;
        }
        let selected = self.sci.text_in(start..end);
        let after = self.sci.text_in(end..self.sci.line_range(self.sci.line_at(end)).end);
        match pairs::typed(c, &before, &selected, &after, self.pairs(line)) {
            Typed::Plain => {
                let is_first = start == end && before.chars().all(|c| matches!(c, ' ' | '\t'));
                if !(is_first && matches!(c, ')' | ']' | '}') && matches!(self.kind(), Kind::Code(_))) {
                    return false;
                }
                self.close_block(start, &before, c);
            }
            Typed::Skip => self.sci.select(start + 1..start + 1),
            Typed::Pair(close) => self.change(start..end, &format!("{c}{close}"), start + 1..start + 1),
            Typed::Surround(open, close) => {
                self.change(start..end, &format!("{open}{selected}{close}"), start + 1..end + 1);
            }
        }
        true
    }

    /// Indents code, which can have a width of its own.
    fn indent_code(&self, back: bool) {
        let (indent, code) = {
            let settings = self.settings.borrow();
            (settings.indent, code_indent(&settings))
        };
        // The width is the same for the whole document, so change it only for a moment.
        self.sci.send(SCI_SETTABWIDTH, code as usize, 0);
        self.sci.send(if back { SCI_BACKTAB } else { SCI_TAB }, 0, 0);
        self.sci.send(SCI_SETTABWIDTH, indent as usize, 0);
    }

    /// What carries over from the line before.
    fn state_before(&self, line: usize) -> State {
        if line == 0 { State::NORMAL } else { State(self.sci.send(SCI_GETLINESTATE, line - 1, 0) as i32) }
    }

    /// Whether a line is inside a code block, front matter or a comment.
    fn is_special(&self, line: usize) -> bool {
        self.state_before(line) != State::NORMAL
    }

    /// Which characters close themselves on this line.
    fn pairs(&self, line: usize) -> pairs::On {
        let settings = self.settings.borrow();
        pairs::On {
            brackets: settings.close_brackets,
            apostrophes: !matches!(self.kind(), Kind::Code(language) if language.has_lone_quotes()),
            marks: settings.close_marks && !self.is_plain() && !self.is_special(line),
        }
    }

    fn suggests_emoji(&self, line: usize) -> bool {
        self.settings.borrow().emoji && !self.is_plain() && !self.is_special(line)
    }

    /// Lists the emoji whose names start with what is before the caret.
    fn suggest_emoji(&self) {
        let caret = self.sci.selection().end;
        let line = self.sci.line_at(caret);
        if self.suggests_emoji(line) && self.sci.send(SCI_GETSELECTIONS, 0, 0) == 1 {
            // Names are short, so there is no need to read a long line.
            let start = self.sci.line_range(line).start.max(caret.saturating_sub(64));
            let before = self.sci.text_in(start..caret);
            if let Some(name) = emoji::query(&before) {
                let list: Vec<_> = emoji::suggestions(name).map(|(name, emoji)| format!("{name} {emoji}")).collect();
                if !list.is_empty() {
                    self.sci.send_str(SCI_AUTOCSHOW, name.len(), &list.join("\n"));
                    return;
                }
            }
        }
        self.sci.send(SCI_AUTOCCANCEL, 0, 0);
    }

    /// Replaces an emoji's name, which starts at `start` with its colon and ends at the caret.
    fn insert_emoji(&self, start: usize, emoji: &str) {
        self.sci.send(SCI_AUTOCCANCEL, 0, 0);
        let end = start + emoji.len();
        self.change(start..self.sci.selection().end, emoji, end..end);
    }

    /// Copies or cuts the selection, or the whole line if that is what the user wants.
    fn copy(&self, cut: bool) {
        let message = match (self.settings.borrow().copy_line, cut) {
            (true, true) => SCI_CUTALLOWLINE,
            (true, false) => SCI_COPYALLOWLINE,
            (false, true) => SCI_CUT,
            (false, false) => SCI_COPY,
        };
        self.sci.send(message, 0, 0);
    }

    fn change(&self, range: std::ops::Range<usize>, text: &str, select: std::ops::Range<usize>) {
        self.sci.replace(range, text);
        self.sci.select(select);
        self.sci.send(SCI_CHOOSECARETX, 0, 0);
    }

    /// The whole lines touched by the selection.
    fn selected_lines(&self) -> std::ops::Range<usize> {
        let selection = self.sci.selection();
        let first = self.sci.line_at(selection.start);
        let mut last = self.sci.line_at(selection.end);
        // A selection ending at the start of a line doesn't really include that line.
        if last > first && self.sci.line_range(last).start == selection.end {
            last -= 1;
        }
        self.sci.line_range(first).start..self.sci.line_range(last).end
    }

    fn toggle_mark(&self, mark: &str) {
        let selection = self.sci.selection();
        let start = self.sci.line_range(self.sci.line_at(selection.start)).start;
        let end = self.sci.line_range(self.sci.line_at(selection.end)).end;
        let text = self.sci.text_in(start..end);
        let change = edit::toggle_mark(&text, selection.start - start..selection.end - start, mark);
        let shift = |range: std::ops::Range<usize>| range.start + start..range.end + start;
        self.change(shift(change.range), &change.text, shift(change.select));
    }

    /// Replaces the lines touched by the selection with what `convert` makes of them. Within a
    /// line, the same text stays selected; otherwise the lines are.
    fn convert_lines(&self, convert: impl FnOnce(&str) -> String) {
        let selection = self.sci.selection();
        let range = self.selected_lines();
        let text = convert(&self.sci.text_in(range.clone()));
        let end = range.start + text.len();
        let one_line = self.sci.line_at(selection.start) == self.sci.line_at(selection.end);
        let from_end = |position: usize| end.saturating_sub(range.end - position).max(range.start);
        let select = if one_line { from_end(selection.start)..from_end(selection.end) } else { range.start..end };
        self.change(range, &text, select);
    }

    fn make_alert(&self, label: &str) {
        let (lines, selection) = (self.selected_lines(), self.sci.selection());
        let change = self.sci.with_text(|text| blocks::make_alert(text, lines, selection, label, self.eol()));
        self.change(change.range, &change.text, change.select);
    }

    fn convert_to_list(&self, list: List) {
        let style = self.settings.borrow().lists;
        self.convert_lines(|lines| blocks::set_list(lines, list, style));
    }

    fn toggle_code_block(&self) {
        let range = self.selected_lines();
        let language = self.settings.borrow().code_language.clone();
        let syntax = self.settings.borrow().syntax;
        let quotes = self.sci.with_text(|source| blocks::quotes_around(source, range.clone(), syntax));
        let lines = self.sci.text_in(range.clone());
        let (text, caret) = blocks::toggle_code_block(&lines, self.eol(), &language, quotes);
        let caret = range.start + caret;
        self.change(range, &text, caret..caret);
    }

    /// Adds a block of its own after the selected lines, and selects `select` in it.
    fn insert_block(&self, block: &str, select: std::ops::Range<usize>) {
        let line = self.sci.line_at(self.selected_lines().end);
        let read = |line: usize| self.sci.text_in(self.sci.line_range(line));
        let previous = line.checked_sub(1).map(read).unwrap_or_default();
        let is_last = line + 1 >= self.sci.send(SCI_GETLINECOUNT, 0, 0) as usize;
        let next = (!is_last).then(|| read(line + 1));
        let (text, start) = blocks::place(&previous, &read(line), next.as_deref(), block, self.eol());
        let range = self.sci.line_range(line);
        let start = range.start + start;
        self.change(range, &text, start + select.start..start + select.end);
    }

    /// Adds a footnote's number at the caret, and goes to the end to write its text.
    fn insert_footnote(&self) {
        let caret = self.sci.selection().end;
        let number = self.sci.with_text(blocks::next_footnote);
        self.sci.send(SCI_BEGINUNDOACTION, 0, 0);
        self.sci.replace(caret..caret, &format!("[^{number}]"));
        let gap = self.sci.with_text(|text| blocks::footnote_gap(text, self.eol()));
        let end = self.sci.len();
        self.sci.replace(end..end, &format!("{gap}[^{number}]: "));
        self.sci.send(SCI_ENDUNDOACTION, 0, 0);
        let end = self.sci.len();
        self.sci.select(end..end);
        self.sci.send(SCI_CHOOSECARETX, 0, 0);
    }

    fn convert_line_endings(&self, eol: Eol) {
        let mode = eol_mode(eol) as usize;
        self.sci.send(SCI_CONVERTEOLS, mode, 0);
        self.sci.send(SCI_SETEOLMODE, mode, 0);
        self.is_converted.set(true);
        self.update_status();
    }

    /// Undoes or redoes the last change, or takes back all of them.
    fn go_back(&self, command: u16) {
        match command {
            cmd::UNDO => self.sci.send(SCI_UNDO, 0, 0),
            cmd::REDO => self.sci.send(SCI_REDO, 0, 0),
            _ => return self.revert(),
        };
        self.follow_line_ends();
    }

    /// Brings back the text as it was when the file was opened. That is one step, which can be undone like others.
    fn revert(&self) {
        if self.sci.send(SCI_CANUNDO, 0, 0) == 0 {
            return;
        }
        let Some((first, was_saved)) = self.sci.first_text() else {
            return self.notify("Can't bring back the text as it was when you opened the file");
        };
        let is_saved = was_saved || self.is_in_file(&first);
        let len = self.sci.len();
        let part = self.sci.with_text(|text| match text {
            _ if text == first => None,
            // Damaged text has other places.
            _ if text.len() != len => Some((0..len, 0..first.len())),
            _ => Some(mdcore::changes::different_part(text, &first)),
        });
        let Some((place, with)) = part else {
            if is_saved {
                self.sci.send(SCI_SETSAVEPOINT, 0, 0);
            }
            return self.notify("The text is as it was when you opened the file");
        };
        self.sci.replace(place, &first[with]);
        if is_saved {
            self.sci.send(SCI_SETSAVEPOINT, 0, 0);
        }
        let caret = self.sci.selection().end;
        self.sci.select(caret..caret);
        self.follow_line_ends();
        self.notify("The text is as it was when you opened the file. Undo brings your changes back");
    }

    /// Whether the file in use has this text, as far as that can be read now.
    fn is_in_file(&self, text: &str) -> bool {
        let path = self.path.borrow().clone();
        let (Some(path), Some(stamp)) = (path, self.stamp.get()) else { return text.is_empty() };
        files::soon(&path, files::stamp) == Some(stamp)
            && std::fs::read(&path).is_ok_and(|bytes| text::decode(&bytes).0 == text)
    }

    fn follow_line_ends(&self) {
        // The line ends come back, but not which ones new lines get.
        if self.is_converted.get()
            && let Some(eol) = self.sci.with_text(text::detect_eol)
        {
            self.sci.send(SCI_SETEOLMODE, eol_mode(eol) as usize, 0);
            self.update_status();
        }
    }

    /// Adds a link, or changes the one at the caret.
    fn edit_link(&self) {
        let selection = self.sci.selection();
        // In the preview, a link is only looked for in the paragraph or cell with the caret.
        let line = if self.in_preview() { self.source_of_text() } else { None };
        let needs_line = self.in_preview() && self.needs_alert_line();
        let line = line.unwrap_or_else(|| self.sci.line_range(self.sci.line_at(selection.start)));
        let found = if !needs_line && line.start <= selection.start && selection.end <= line.end {
            let inside = selection.start - line.start..selection.end - line.start;
            insert::link_at(&self.sci.text_in(line.clone()), inside)
        } else {
            None
        };
        let editing = found.is_some();
        let (range, label, address, rest) = match found {
            Some(link) => {
                (link.range.start + line.start..link.range.end + line.start, link.label, link.address, link.rest)
            }
            None => {
                let text = insert::unescape(&self.sci.text_in(selection.clone()));
                let is_address = matches!(classify(None, text.trim()), Target::Web(_));
                let (label, address) = if is_address { (String::new(), text) } else { (text, String::new()) };
                (selection, label, address, String::new())
            }
        };
        let answer = link_box::ask(self.hwnd, self.menu_look(), &label, &address, editing);
        self.focus_document();
        let text = match answer {
            Ok(Some(Answer::Set { label, address })) => insert::write_link(&label, &address, &rest),
            Ok(Some(Answer::Remove)) => label,
            Ok(None) => return,
            Err(error) => return self.notify(&format!("Can't show the link box: {error}")),
        };
        if needs_line {
            return self.as_one_step(|| {
                self.add_alert_line();
                self.replace_in_preview(self.sci.selection(), &text);
            });
        }
        if self.in_preview() {
            return self.replace_in_preview(range, &text);
        }
        let end = range.start + text.len();
        self.change(range, &text, end..end);
    }

    /// The folder of the current document. Pictures are found relative to it, so a new
    /// document has to be saved first.
    fn picture_base(&self) -> Option<PathBuf> {
        if self.shows_guide() {
            return None;
        }
        if self.path.borrow().is_none() {
            let question = "Save this document first, so that pictures can be kept next to it.";
            if self.ask(question, MB_OKCANCEL | MB_ICONINFORMATION) != IDOK || !self.save_as() {
                return None;
            }
        }
        self.path.borrow().as_deref().and_then(Path::parent).map(Path::to_path_buf)
    }

    fn choose_picture(&self) {
        let filter = w!("Pictures\0*.png;*.jpg;*.jpeg;*.gif;*.webp;*.bmp;*.tif;*.tiff;*.ico\0All files\0*.*\0");
        if let Some(base) = self.picture_base()
            && let Some(path) = self.choose_open(filter)
        {
            self.insert_pictures(&base, &[path]);
        }
    }

    /// Links to pictures. Those outside the document's folder are copied into it, so that
    /// the document and its pictures can be moved together.
    fn insert_pictures(&self, base: &Path, paths: &[PathBuf]) {
        let mut texts = Vec::new();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let address = match insert::address_within(base, path) {
                Some(address) => Ok(address),
                None => std::fs::read(path).and_then(|bytes| files::add_picture(&base.join(PICTURES), &name, &bytes))
                    .map(|added| insert::address_within(base, &added).unwrap_or_default()),
            };
            match address {
                Ok(address) => texts.push(insert::write_image(&name, &address)),
                Err(error) => {
                    self.ask(&format!("Can't add {}.\n\n{error}", path.display()), MB_ICONERROR);
                }
            }
        }
        if !texts.is_empty() {
            self.insert_text(&texts.join("\n"));
        }
    }

    /// The document's line ending.
    fn eol(&self) -> &'static str {
        ["\r\n", "\r", "\n"][self.sci.send(SCI_GETEOLMODE, 0, 0) as usize % 3]
    }

    /// Replaces the selection, using the document's own line endings.
    fn insert_text(&self, text: &str) {
        let eol = self.eol();
        if self.in_preview() {
            return self.insert_in_preview(text);
        }
        let text = text.replace('\n', eol);
        let selection = self.sci.selection();
        let end = selection.start + text.len();
        self.change(selection, &text, end..end);
    }

    /// Pastes copied picture files or a screenshot. Returns false if there are none, so
    /// that text is pasted as usual.
    fn paste_files_or_picture(&self) -> bool {
        if self.is_plain() {
            return false;
        }
        match clipboard::read(self.hwnd) {
            Some(Content::Files(mut paths)) => {
                paths.retain(|path| insert::is_picture(path));
                if paths.is_empty() {
                    return false;
                }
                if let Some(base) = self.picture_base() {
                    self.insert_pictures(&base, &paths);
                }
            }
            Some(Content::Picture(png)) => {
                let Some(base) = self.picture_base() else { return true };
                let now = unsafe { GetLocalTime() };
                let name = format!(
                    "pasted-{}-{:02}-{:02}-{:02}{:02}{:02}.png",
                    now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
                );
                match files::add_picture(&base.join(PICTURES), &name, &png) {
                    Ok(path) => self.insert_pictures(&base, &[path]),
                    Err(error) => {
                        self.ask(&format!("Can't save the pasted picture.\n\n{error}"), MB_ICONERROR);
                    }
                }
            }
            None => return false,
        }
        true
    }

    // ---- Commands

    fn set_view(&self, view: View) {
        if view == View::Editor {
            self.leave_preview();
        }
        if view == View::Preview && self.find.is_open() {
            self.hide_find();
        }
        self.settings.borrow_mut().view = view;
        self.arrange();
        if self.in_preview() {
            self.show_preview_caret();
        } else {
            self.viewer_leads.set(false);
            self.sync_viewer();
        }
        if self.find.focused().is_none() {
            self.focus_document();
        }
        self.update_status();
    }

    fn menu_look(&self) -> menu::Look {
        let fonts = self.fonts.borrow();
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        menu::Look {
            shown: Cell::new(self.theme.get()),
            text: Cell::new(fonts.text),
            icons: fonts.icons,
            small_icons: fonts.small_icons,
            dpi,
            design: Cell::new(self.settings.borrow().design),
            colour: Cell::new(self.settings.borrow().accent()),
            coloured: Cell::new(self.settings.borrow().coloured_icons),
        }
    }

    fn add_headings(&self, menu: &mut Menu) {
        for (level, name) in toolbar::HEADINGS.iter().enumerate() {
            let shortcut = if level > 0 { format!("\tCtrl+{level}") } else { String::new() };
            let command = cmd::HEADING + level as u16;
            menu.heading(command, &format!("{name}{shortcut}"), level, self.toolbar.heading() == level);
        }
    }

    /// Undo, the clipboard and selecting, for the pane that has the focus.
    fn add_clipboard(&self, menu: &mut Menu, with_undo: bool) -> Result<()> {
        let in_preview = self.in_preview();
        let editing = self.can_type();
        let in_viewer = unsafe { GetFocus() } == self.viewer.hwnd;
        // These are for the text box with the keyboard, such as those of the bar for Find and Replace.
        let field = self.text_box().filter(|_| with_undo);
        let in_field = field.is_some();
        // That also works where there is no document.
        let is_textless = menu.is_textless;
        menu.is_textless &= !in_field;
        let can = |message| self.sci.send(message, 0, 0) != 0;
        let selected = if in_viewer { self.viewer.has_selection() } else { !self.sci.selection().is_empty() };
        let can_cut = !self.sci.selection().is_empty() || (self.settings.borrow().copy_line && !in_preview);
        if with_undo {
            let can_undo = match field {
                Some(field) => unsafe { SendMessageW(field, EM_CANUNDO, None, None) }.0 != 0,
                None => can(SCI_CANUNDO),
            };
            menu.item(cmd::UNDO, "Undo\tCtrl+Z", can_undo, false);
            menu.item(cmd::REDO, "Redo\tCtrl+Y", !in_field && can(SCI_CANREDO), false);
            menu.item(cmd::REVERT, "Revert to the opened text", !in_field && can_undo, false);
            menu.separator();
            menu.item(cmd::CUT, "Cut\tCtrl+X", in_field || (editing && can_cut), false);
        }
        menu.item(cmd::COPY, "Copy\tCtrl+C", in_field || selected || (!in_viewer && can_cut), false);
        if with_undo {
            menu.item(cmd::PASTE, "Paste\tCtrl+V", (in_field || editing) && clipboard::can_paste(), false);
            menu.item(cmd::DELETE, "Delete\tDel", in_field || (editing && !self.sci.selection().is_empty()), false);
        }
        menu.item(cmd::SELECT_ALL, "Select all\tCtrl+A", true, false);
        if !in_viewer {
            let is_quoted = !in_field && self.may_be_quoted();
            menu.item(cmd::SELECT_QUOTED, "Select text in quotes\tCtrl+'", is_quoted, false);
        }
        menu.is_textless = is_textless;
        Ok(())
    }

    /// Everything that turns whole lines into something else.
    fn add_blocks(&self, menu: &mut Menu, editing: bool) -> Result<()> {
        let mut headings = Menu::new()?;
        self.add_headings(&mut headings);
        menu.submenu(icons::HEADING, "Heading", headings, editing);
        menu.item(cmd::BULLETS, "Bulleted list\tCtrl+Shift+8", editing, false);
        menu.item(cmd::NUMBERS, "Numbered list\tCtrl+Shift+7", editing, false);
        menu.item(cmd::TASKS, "Task list\tCtrl+Shift+T", editing, false);
        menu.item(cmd::QUOTE, "Quote\tCtrl+Shift+9", editing, false);
        let mut alerts = Menu::new()?;
        add_alerts(&mut alerts);
        menu.submenu(icons::ALERT, "Alert", alerts, editing);
        menu.item(cmd::CODE_BLOCK, "Code block\tCtrl+Shift+E", editing, false);
        Ok(())
    }

    /// Shows the right-click menu of the editor or the preview. Returns false for other places.
    fn show_context_menu(&self, window: HWND, lparam: LPARAM) -> Result<bool> {
        let in_viewer = window == self.viewer.hwnd;
        if !in_viewer && window != self.sci.hwnd {
            return Ok(false);
        }
        let mut client = RECT::default();
        let mut point = POINT { x: self.scale(24), y: self.scale(24) };
        unsafe {
            GetClientRect(window, &mut client)?;
            if let Some(mut clicked) = menu::clicked(lparam) {
                let _ = ScreenToClient(window, &mut clicked);
                // Scroll bars have a menu of their own.
                if clicked.x >= client.right || clicked.y >= client.bottom {
                    return Ok(false);
                }
                point = clicked;
            } else if let Some(caret) = self.viewer.caret_place().filter(|_| in_viewer) {
                point = POINT { x: caret.left, y: caret.bottom };
            } else if !in_viewer {
                // Opened with the keyboard: show it under the caret.
                let caret = self.sci.send(SCI_GETCURRENTPOS, 0, 0);
                let line = self.sci.send(SCI_TEXTHEIGHT, 0, 0);
                let at = |question| self.sci.send(question, 0, caret);
                point = POINT {
                    x: (at(SCI_POINTXFROMPOSITION) as i32).clamp(0, client.right),
                    y: ((at(SCI_POINTYFROMPOSITION) + line) as i32).clamp(0, client.bottom),
                };
            }
            let _ = ClientToScreen(window, &mut point);
            // Copying takes the text from the pane that has the focus.
            let _ = SetFocus(Some(window));
        }
        let mut menu = Menu::new()?;
        self.add_clipboard(&mut menu, !in_viewer || self.in_preview())?;
        if in_viewer && self.in_table() {
            menu.separator();
            self.add_table_items(&mut menu);
        } else if in_viewer && self.in_code() {
            menu.separator();
            menu.item(cmd::CODE_LANGUAGE, "Language…", true, false);
            menu.item(cmd::CODE_COPY, "Copy all of the code", true, false);
            menu.item(cmd::CODE_BLOCK, "Turn into text\tCtrl+Shift+E", true, false);
        } else if self.is_plain() {
            menu.separator();
            self.add_text_tools(&mut menu, true)?;
        } else if !in_viewer || self.in_preview() {
            menu.separator();
            self.add_blocks(&mut menu, true)?;
            menu.separator();
            let mut styles = Menu::new()?;
            add_styles(&mut styles, true);
            menu.submenu(icons::TEXT_STYLE, "Text style", styles, true);
            menu.item(cmd::LINK, "Link…\tCtrl+K", true, false);
            menu.item(cmd::IMAGE, "Picture…\tCtrl+Shift+I", true, false);
            menu.item(cmd::TABLE_SIZE, "Table…", true, false);
            menu.item(cmd::RULE, "Horizontal line", true, false);
            menu.item(cmd::FOOTNOTE, "Footnote", true, false);
        }
        if let Some(command) = menu.show(self.hwnd, point.x, point.y, &self.menu_look()) {
            self.command(command);
        }
        Ok(true)
    }

    /// Shows the menu of a toolbar button, and then others that the mouse or the arrow keys go to from there.
    fn show_menu(&self, which: u16) -> Result<()> {
        let menus = [cmd::FILE_MENU, cmd::EDIT_MENU, cmd::VIEW_MENU, cmd::APPEARANCE_MENU, cmd::HELP_MENU];
        let bar = MenuBar::new(menus.map(|command| (command, self.toolbar_place(command))).to_vec());
        let mut which = which;
        loop {
            let mut menu = self.menu_of(which)?;
            let area = self.toolbar_place(which);
            self.open_menu.set(Some(which));
            self.set_hot(Some(which));
            let (chosen, next) = bar.show(which, menu.handle(), || {
                menu.show(self.hwnd, area.left, area.bottom + self.scale(2), &self.menu_look())
            });
            self.open_menu.set(None);
            if let Some(next) = next {
                which = next;
                continue;
            }
            self.set_hot(None);
            match chosen {
                // The Edit menu is about the field with the keyboard, but the button in the toolbar isn't.
                Some(cmd::UNDO) if which == cmd::EDIT_MENU && let Some(field) = self.text_box() => {
                    unsafe { SendMessageW(field, WM_UNDO, None, None) };
                }
                Some(command) => {
                    if !cmd::is_for_boxes(command) {
                        self.end_naming();
                    }
                    self.command(command);
                }
                None => {}
            }
            return Ok(());
        }
    }

    fn menu_of(&self, which: u16) -> Result<Menu> {
        let mut menu = Menu::new()?;
        menu.is_textless = self.is_blank();
        let in_table = self.in_table();
        // Whether text can be changed, whole paragraphs, and lines of the source.
        let editing = self.can_type();
        let paragraphs = editing && !in_table;
        let lines = editing && !self.in_preview();
        match which {
            cmd::FILE_MENU => {
                self.follow_saved();
                menu.item(cmd::NEW, "New\tCtrl+N", true, false);
                menu.item(cmd::NEW_WINDOW, "New window", true, false);
                menu.item(cmd::OPEN, "Open…\tCtrl+O", true, false);
                menu.item(cmd::OPEN_FOLDER, "Open folder…\tCtrl+Shift+O", true, false);
                let has_folder = self.has_folder() && !self.shows_guide();
                menu.item(cmd::FIND_FILE, "Find a file…\tCtrl+Shift+P", has_folder, false);
                let mut recent = Menu::new()?;
                let paths = self.settings.borrow().recent.clone();
                for (index, path) in paths.iter().enumerate() {
                    recent.item(cmd::RECENT + index as u16, path, true, false);
                }
                menu.submenu(icons::HISTORY, "Recent files", recent, !paths.is_empty());
                let mut recent = Menu::new()?;
                let paths = self.settings.borrow().recent_folders.clone();
                for (index, path) in paths.iter().enumerate() {
                    recent.folder(cmd::RECENT_FOLDER + index as u16, path, self.is_open_folder(Path::new(path)));
                }
                menu.submenu(icons::FOLDER, "Recent folders", recent, !paths.is_empty());
                menu.separator();
                menu.item(cmd::SAVE, "Save\tCtrl+S", true, false);
                menu.item(cmd::SAVE_AS, "Save as…\tCtrl+Shift+S", true, false);
                menu.item(cmd::TAB_CLOSE, "Close\tCtrl+W", true, false);
                menu.item(cmd::CLOSE_FOLDER, "Close folder", has_folder, false);
                menu.separator();
                menu.item(cmd::PRINT, "Print…\tCtrl+P", true, false);
                menu.separator();
                menu.item(cmd::SETTINGS, "Settings…\tCtrl+,", !self.shows_guide(), false);
                menu.separator();
                menu.item(cmd::EXIT, "Exit\tAlt+F4", true, false);
            }
            cmd::HEADING_MENU => self.add_headings(&mut menu),
            cmd::ALERT_MENU => add_alerts(&mut menu),
            cmd::MORE_MENU | cmd::MORE_INSERT_MENU => {
                for (index, button) in self.toolbar.hidden(which).iter().enumerate() {
                    if button.starts && index > 0 {
                        menu.separator();
                    }
                    match button.command {
                        // The whole menu, if the window is too narrow for its name.
                        inner @ (cmd::EDIT_MENU | cmd::VIEW_MENU | cmd::APPEARANCE_MENU | cmd::HELP_MENU) => {
                            let icon = match inner {
                                cmd::APPEARANCE_MENU => icons::COLOURS,
                                cmd::HELP_MENU => icons::HELP,
                                _ => icons::MORE,
                            };
                            menu.submenu(icon, button.name.trim_end_matches(" menu"), self.menu_of(inner)?, true);
                        }
                        cmd::HEADING_MENU => {
                            let mut headings = Menu::new()?;
                            self.add_headings(&mut headings);
                            menu.submenu(icons::HEADING, button.name, headings, button.enabled);
                        }
                        cmd::ALERT_MENU => {
                            let mut alerts = Menu::new()?;
                            add_alerts(&mut alerts);
                            menu.submenu(icons::ALERT, button.name, alerts, button.enabled);
                        }
                        command => menu.item(command, &button.label(), button.enabled, button.active),
                    }
                }
            }
            cmd::EDIT_MENU => {
                self.add_clipboard(&mut menu, true)?;
                menu.separator();
                menu.item(cmd::DUPLICATE, "Duplicate\tCtrl+D", lines, false);
                menu.item(cmd::MOVE_UP, "Move line up\tAlt+Up", lines, false);
                menu.item(cmd::MOVE_DOWN, "Move line down\tAlt+Down", lines, false);
                self.add_text_tools(&mut menu, lines)?;
                menu.item(cmd::COMMENT, "Comment lines\tCtrl+/", lines && self.has_comments(), false);
                menu.item(cmd::SUGGEST, "Suggest words\tCtrl+Space", editing && !self.in_preview(), false);
                let mut endings = Menu::new()?;
                self.add_line_endings(&mut endings);
                let has_endings = self.view() != View::Preview && !self.is_blank();
                menu.submenu(icons::LINE_ENDS, "Line endings", endings, has_endings);
                menu.separator();
                menu.item(cmd::FIND, "Find…\tCtrl+F", true, false);
                menu.item(cmd::FIND_NEXT, "Find next\tF3", true, false);
                menu.item(cmd::FIND_PREVIOUS, "Find previous\tShift+F3", true, false);
                menu.item(cmd::REPLACE, "Replace…\tCtrl+H", true, false);
                menu.item(cmd::SEARCH_FILES, "Find in files…\tCtrl+Shift+F", self.has_folder(), false);
                menu.item(cmd::REPLACE_FILES, "Replace in files…\tCtrl+Shift+H", self.has_folder(), false);
                menu.item(cmd::GO_TO, "Go to…\tCtrl+G", !self.is_blank(), false);
                let has_changes = self.has_changes() && self.view() != View::Preview;
                menu.item(cmd::NEXT_CHANGE, "Next change\tAlt+F5", has_changes, false);
                menu.item(cmd::PREVIOUS_CHANGE, "Previous change\tShift+Alt+F5", has_changes, false);
                menu.item(cmd::PARTNER, "Go to matching bracket\tCtrl+M", self.has_brackets(), false);
                menu.separator();
                menu.item(cmd::DATE, "Date and time\tF5", editing, false);
            }
            cmd::INSERT_MENU => {
                self.add_blocks(&mut menu, paragraphs)?;
                menu.separator();
                add_styles(&mut menu, editing);
                menu.separator();
                menu.item(cmd::LINK, "Link…\tCtrl+K", editing, false);
                menu.item(cmd::IMAGE, "Picture…\tCtrl+Shift+I", editing, false);
                menu.item(cmd::TABLE_SIZE, "Table…", editing, false);
                menu.item(cmd::RULE, "Horizontal line", paragraphs, false);
                menu.item(cmd::FOOTNOTE, "Footnote", paragraphs, false);
            }
            cmd::APPEARANCE_MENU => {
                let mode = self.settings.borrow().mode;
                self.add_themes(&mut menu)?;
                menu.separator();
                menu.item(cmd::THEME_SYSTEM, "Match Windows", true, mode == Mode::System);
                menu.item(cmd::THEME_LIGHT, "Light", true, mode == Mode::Light);
                menu.item(cmd::THEME_DARK, "Dark", true, mode == Mode::Dark);
                menu.separator();
                self.add_group_names(&mut menu);
                self.add_coloured_icons(&mut menu);
                menu.item(cmd::CHOOSE_BUTTONS, "Choose toolbar buttons…", true, false);
            }
            cmd::HELP_MENU => {
                menu.item(cmd::HELP, "Help\tF1", true, false);
                menu.item(cmd::TOUR, "Welcome tour", !self.shows_guide(), false);
                menu.separator();
                menu.item(cmd::UPDATES, "Check for updates…", true, false);
                menu.item(cmd::ABOUT, "About Stryk", true, false);
            }
            _ => {
                let settings = self.settings.borrow().clone();
                let (view, has_views) = (self.view(), !self.is_plain());
                self.add_modes(&mut menu);
                menu.separator();
                menu.item(cmd::VIEW_EDITOR, "Editor only\tCtrl+Shift+1", has_views, view == View::Editor);
                menu.item(cmd::VIEW_SPLIT, "Editor and preview\tCtrl+Shift+2", has_views, view == View::Split);
                menu.item(cmd::VIEW_PREVIEW, "Preview only\tCtrl+Shift+3", has_views, view == View::Preview);
                menu.separator();
                let files = self.explorer_state();
                menu.item(cmd::EXPLORER, "Explorer\tCtrl+Shift+B", files.is_some(), files == Some(true));
                let shows_changes = self.is_page_shown(panel::Page::Changes);
                menu.item(cmd::SHOW_CHANGES, "Changed files\tCtrl+Shift+G", self.has_repository(), shows_changes);
                let shows_asides = self.is_page_shown(panel::Page::Aside);
                menu.item(cmd::ASIDES, "Put aside…", self.aside_count() > 0, shows_asides);
                let has_branches = self.has_repository() && !self.may_trust_git();
                menu.item(cmd::BRANCHES, "Branches…", has_branches, false);
                menu.item(cmd::TOOLBAR, "Row with tools", self.toolbar.has_tools(), settings.toolbar);
                menu.item(cmd::ON_TOP, "Always on top", true, self.is_on_top());
                menu.item(cmd::WRAP, "Wrap long lines\tAlt+Z", true, settings.wrap);
                menu.item(cmd::LINE_NUMBERS, "Line numbers", true, settings.line_numbers);
                menu.item(cmd::SPACES, "Spaces and line ends", true, settings.spaces);
                menu.item(cmd::INDENT_LINES, "Indent lines", self.code().is_some(), settings.indent_lines);
                menu.item(cmd::MINIMAP, "Minimap", view == View::Editor, settings.minimap);
                self.add_folding(&mut menu)?;
                menu.separator();
                menu.item(cmd::ZOOM_IN, "Zoom in\tCtrl++", true, false);
                menu.item(cmd::ZOOM_OUT, "Zoom out\tCtrl+-", true, false);
                menu.item(cmd::ZOOM_RESET, "Normal size\tCtrl+0", true, false);
            }
        }
        Ok(menu)
    }

    /// Where on the screen a toolbar button is. For others, the left end of the toolbar.
    fn toolbar_place(&self, command: u16) -> RECT {
        let bottom = self.toolbar.height(self.client().right, &self.menu_look());
        let start = RECT { left: self.scale(6), top: 0, right: self.scale(40), bottom };
        let mut area = self.toolbar.place_of(command).unwrap_or(start);
        unsafe {
            MapWindowPoints(Some(self.hwnd), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        area
    }

    /// Where on the screen the caret is, or `None` if it isn't in sight.
    fn caret_area(&self) -> Option<RECT> {
        let (window, mut area) = if self.in_preview() {
            (self.viewer.hwnd, self.viewer.caret_place()?)
        } else {
            let caret = self.sci.send(SCI_GETCURRENTPOS, 0, 0);
            let at = |message| self.sci.send(message, 0, caret) as i32;
            let (left, top) = (at(SCI_POINTXFROMPOSITION), at(SCI_POINTYFROMPOSITION));
            let bottom = top + self.sci.send(SCI_TEXTHEIGHT, 0, 0) as i32;
            (self.sci.hwnd, RECT { left, top, right: left + 1, bottom })
        };
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(window, &mut client);
            let is_inside = area.top >= 0 && area.bottom <= client.bottom && (0..client.right).contains(&area.left);
            if !is_inside || !IsWindowVisible(window).as_bool() {
                return None;
            }
            MapWindowPoints(Some(window), None, std::slice::from_raw_parts_mut((&raw mut area).cast(), 2));
        }
        Some(area)
    }

    /// Asks how large the table should be and inserts it.
    fn ask_table_size(&self) {
        let has_button = self.toolbar.place_of(cmd::TABLE_SIZE).is_some();
        let caret = if has_button { None } else { self.caret_area() };
        let place = caret.unwrap_or_else(|| self.toolbar_place(cmd::TABLE_SIZE));
        let picked = table_grid::pick(self.hwnd, place, &self.menu_look());
        // The click that closed the grid can have chosen the other pane.
        let focus = unsafe { GetFocus() };
        if focus != self.sci.hwnd && focus != self.viewer.hwnd {
            self.focus_document();
        }
        match picked {
            Ok(Some(size)) => {
                self.table_size.set(size);
                self.command(cmd::TABLE);
                self.table_size.set(table_grid::USUAL);
            }
            Ok(None) => {}
            Err(error) => self.notify(&format!("Can't show the table sizes: {error}")),
        }
    }

    fn new_table(&self) -> String {
        let (columns, rows) = self.table_size.get();
        blocks::new_table(columns, rows, self.eol())
    }

    fn command(&self, command: u16) {
        self.hide_words();
        self.hide_bulb();
        let in_viewer = unsafe { GetFocus() } == self.viewer.hwnd;
        let send = |message| {
            self.sci.send(message, 0, 0);
        };
        // A document's window wouldn't know about settings from here, and would write its own over them. How the
        // guide itself looks can be changed, but isn't kept.
        if self.shows_guide() && (cmd::writes(command) || command == cmd::SETTINGS) {
            return;
        }
        // Before the rest, as there are text boxes where no document is.
        if self.field_command(command) {
            return;
        }
        if self.is_plain() && cmd::formats(command) || self.is_blank() && cmd::needs_text(command) {
            return;
        }
        if command == cmd::TABLE_SIZE {
            if self.can_type() {
                self.ask_table_size();
            }
            return;
        }
        if self.preview_command(command) || self.text_command(command) {
            return;
        }
        match command {
            cmd::FILE_MENU..=cmd::APPEARANCE_MENU => {
                let _ = self.show_menu(command);
            }
            cmd::NEW_WINDOW => {
                if let Err(error) = self.open_another([NEW_WINDOW]) {
                    self.notify(&format!("Can't open a window: {error}"));
                }
            }
            cmd::NEW => {
                // Behind the start page there is an empty one.
                if !self.is_blank() {
                    self.add_tab();
                    self.show_text("", Encoding::Utf8, None);
                }
                self.set_kind(Kind::Plain);
                self.set_no_file(false);
                self.focus_document();
            }
            cmd::TAB_NEXT => self.go_to_neighbour(true),
            cmd::TAB_PREVIOUS => self.go_to_neighbour(false),
            cmd::TAB_CLOSE if self.shows_guide() => self.command(cmd::EXIT),
            cmd::TAB_CLOSE => self.close_tab(self.tab.get()),
            cmd::OPEN => self.open(),
            cmd::OPEN_FOLDER => self.choose_folder(),
            cmd::CLOSE_FOLDER => self.close_folder(),
            cmd::CLOSE_FOLDERS => self.close_folders(),
            cmd::EXPLORER => self.switch_explorer(),
            cmd::ON_TOP => self.switch_on_top(),
            cmd::SAVE => {
                self.save();
            }
            cmd::SAVE_AS => {
                self.save_as();
            }
            cmd::PRINT => self.print(),
            cmd::HELP => self.open_guide(),
            cmd::TOUR => self.show_tour(),
            cmd::UPDATES => self.show_window("look for updates", updates::show),
            cmd::ABOUT => self.show_window("show the window", about::show),
            cmd::SETTINGS => self.show_settings(0),
            cmd::EXPLORER_SETTINGS => self.show_settings(settings_window::EXPLORER_PAGE),
            cmd::EXPLORER_SIDE => self.switch_explorer_side(),
            cmd::FIND_FILE => self.start_finding(),
            cmd::SEARCH_FILES => self.search_files(),
            cmd::REPLACE_FILES => self.ask_what_to_replace(),
            cmd::REVERT => self.go_back(command),
            cmd::PANEL_FULL_WIDTH | cmd::PANEL_TEXT_WIDTH => {
                self.set_panel_width(command == cmd::PANEL_FULL_WIDTH);
            }
            cmd::SEARCH_IGNORED => self.switch_search_ignored(),
            cmd::RESULT_NEXT => self.next_result(true),
            cmd::RESULT_PREVIOUS => self.next_result(false),
            cmd::EXIT => unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            cmd::COPY if in_viewer => clipboard::copy(self.hwnd, &self.viewer.selected_text()),
            cmd::SELECT_ALL if in_viewer => self.viewer.select_all(),
            cmd::COPY => self.copy(false),
            cmd::SELECT_ALL => send(SCI_SELECTALL),
            cmd::FIND => self.show_find(false),
            cmd::REPLACE => self.show_find(true),
            cmd::FIND_NEXT => self.find_next(true),
            cmd::FIND_PREVIOUS => self.find_next(false),
            cmd::FIND_CASE | cmd::FIND_WORD => self.switch_option(command),
            cmd::FIND_CLOSE => self.hide_find(),
            cmd::REPLACE_ONE => self.replace_one(),
            cmd::REPLACE_ALL => self.replace_all(),
            cmd::VIEW_EDITOR => self.set_view(View::Editor),
            cmd::VIEW_SPLIT => self.set_view(View::Split),
            cmd::VIEW_PREVIEW => self.set_view(View::Preview),
            cmd::WRAP | cmd::LINE_NUMBERS | cmd::SPACES | cmd::INDENT_LINES => {
                {
                    let mut settings = self.settings.borrow_mut();
                    match command {
                        cmd::WRAP => settings.wrap = !settings.wrap,
                        cmd::SPACES => settings.spaces = !settings.spaces,
                        cmd::INDENT_LINES => settings.indent_lines = !settings.indent_lines,
                        _ => settings.line_numbers = !settings.line_numbers,
                    }
                }
                self.apply_editor_options();
                if command == cmd::WRAP {
                    self.arrange();
                }
                self.update_status();
            }
            cmd::MINIMAP => {
                {
                    let mut settings = self.settings.borrow_mut();
                    settings.minimap = !settings.minimap;
                }
                self.update_status();
                self.arrange();
            }
            cmd::TOOLBAR | cmd::GROUP_NAMES | cmd::COLOURED_ICONS | cmd::GLOSSY | cmd::MATTE => {
                {
                    let mut settings = self.settings.borrow_mut();
                    match command {
                        cmd::TOOLBAR => settings.toolbar = !settings.toolbar,
                        cmd::COLOURED_ICONS => settings.coloured_icons = !settings.coloured_icons,
                        cmd::GROUP_NAMES => settings.group_names = !settings.group_names,
                        cmd::GLOSSY => settings.design = Design::Glossy,
                        _ => settings.design = Design::Matte,
                    }
                }
                self.update_status();
                self.arrange();
            }
            cmd::CHOOSE_BUTTONS => self.choose_buttons(false),
            cmd::ZOOM_IN => self.zoom(Some(1)),
            cmd::ZOOM_OUT => self.zoom(Some(-1)),
            cmd::ZOOM_RESET => self.zoom(None),
            cmd::THEME_SYSTEM | cmd::THEME_LIGHT | cmd::THEME_DARK => {
                self.settings.borrow_mut().mode = match command {
                    cmd::THEME_LIGHT => Mode::Light,
                    cmd::THEME_DARK => Mode::Dark,
                    _ => Mode::System,
                };
                self.apply_look();
                self.sync_viewer();
            }
            cmd::RECENT_FOLDER..cmd::TAB => {
                let index = (command - cmd::RECENT_FOLDER) as usize;
                let path = self.settings.borrow().recent_folders.get(index).cloned();
                match path {
                    Some(path) if Path::new(&path).is_dir() => {
                        self.open_wanted_folder(Path::new(&path), &[]);
                    }
                    Some(path) => self.notify(&format!("{path} can't be found")),
                    None => {}
                }
            }
            cmd::RECENT.. => {
                let path = self.settings.borrow().recent.get((command - cmd::RECENT) as usize).cloned();
                if let Some(path) = path.map(PathBuf::from) {
                    if !path.is_file() {
                        self.notify(&format!("{} doesn't exist any more", path.display()));
                    } else {
                        self.open_file(&path);
                    }
                }
            }
            // The rest change the text, which must not happen while it is hidden.
            _ if self.view() == View::Preview => {}
            cmd::UNDO | cmd::REDO => self.go_back(command),
            cmd::CUT => self.copy(true),
            cmd::PASTE => {
                if !self.paste_files_or_picture() {
                    send(SCI_PASTE);
                }
            }
            cmd::BOLD => self.toggle_mark("**"),
            cmd::ITALIC => self.toggle_mark("*"),
            cmd::STRIKE => self.toggle_mark("~~"),
            cmd::CODE => self.toggle_mark("`"),
            cmd::LINK => self.edit_link(),
            cmd::IMAGE => self.choose_picture(),
            cmd::BULLETS => self.convert_to_list(List::Bullets),
            cmd::NUMBERS => self.convert_to_list(List::Numbers),
            cmd::TASKS => self.convert_to_list(List::Tasks),
            cmd::QUOTE => self.convert_lines(|lines| edit::toggle_prefix(lines, "> ")),
            cmd::CODE_BLOCK => self.toggle_code_block(),
            cmd::TABLE => self.insert_block(&self.new_table(), blocks::TABLE_TITLE),
            cmd::RULE => self.insert_block("---", 3..3),
            cmd::FOOTNOTE => self.insert_footnote(),
            cmd::DELETE => send(SCI_CLEAR),
            cmd::DUPLICATE => send(SCI_SELECTIONDUPLICATE),
            cmd::MOVE_UP => send(SCI_MOVESELECTEDLINESUP),
            cmd::MOVE_DOWN => send(SCI_MOVESELECTEDLINESDOWN),
            cmd::EOL_CRLF => self.convert_line_endings(Eol::CrLf),
            cmd::EOL_LF => self.convert_line_endings(Eol::Lf),
            level if (cmd::HEADING..=cmd::HEADING + 6).contains(&level) => {
                self.convert_lines(|lines| blocks::set_heading(lines, (level - cmd::HEADING) as usize));
            }
            alert if (cmd::ALERT..cmd::ALERT + ALERTS.len() as u16).contains(&alert) => {
                self.make_alert(ALERTS[(alert - cmd::ALERT) as usize].1);
            }
            _ => {}
        }
    }

    // ---- Messages

    fn notified(&self, notification: &Notification) {
        match notification.header.code {
            SCN_STYLENEEDED => self.sci.style_to(notification.position as usize),
            SCN_FOCUSIN => {
                self.light_bulb_later();
                self.find.from_preview.set(false);
                self.leave_preview();
            }
            SCN_MODIFIED => {
                if self.sci.len() > 0 && !self.is_blank() {
                    // Without the explorer, one can simply begin to write.
                    self.no_file.set(false);
                    self.explorer.want_focus(false);
                }
                self.viewer_leads.set(self.in_preview());
                self.text_changed();
                self.typed_at_bulb();
                self.map_typed();
                self.matches_changed();
                self.compare_later();
                self.searched_text_changed(notification.position as usize, notification.lines_added);
                if notification.lines_added != 0 {
                    self.size_margins();
                }
            }
            SCN_CHARADDED => {
                self.suggest_emoji();
                self.suggest_while_writing();
            }
            SCN_AUTOCCHARDELETED => self.suggest_emoji(),
            SCN_FOCUSOUT => {
                self.hide_words();
                self.hide_bulb();
            }
            SCN_AUTOCSELECTION => {
                // The text is "name emoji"; `position` is where the name starts.
                let text = unsafe { std::ffi::CStr::from_ptr(notification.text.cast()) }.to_string_lossy();
                if let Some((_, found)) = text.split_once(' ') {
                    self.insert_emoji(notification.position as usize - 1, found);
                }
            }
            SCN_SAVEPOINTREACHED | SCN_SAVEPOINTLEFT => self.update_title(),
            SCN_UPDATEUI => {
                self.update_status();
                self.show_current();
                self.follow_bulb();
                self.follow_words(notification.updated as u32 & SC_UPDATE_CONTENT != 0);
                if notification.updated as u32 & (SC_UPDATE_CONTENT | SC_UPDATE_SELECTION) != 0 {
                    self.show_brackets();
                    self.selection_changed();
                }
                if notification.updated as u32 & SC_UPDATE_V_SCROLL != 0 {
                    let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
                    if self.followed_to.replace(-1) != first {
                        self.viewer_leads.set(false);
                        self.sync_viewer();
                    }
                }
            }
            SCN_MARGINCLICK => self.margin_clicked(notification.margin, notification.position as usize),
            SCN_ZOOM => {
                // Ctrl+wheel over the editor: apply the same size to the preview.
                let zoom = self.sci.send(SCI_GETZOOM, 0, 0) as i32;
                if zoom != self.settings.borrow().zoom {
                    let change = zoom - self.settings.borrow().zoom;
                    self.zoom(Some(change));
                }
            }
            SCN_PAINTED => {
                if self.editor_painted.get().is_none() {
                    self.editor_painted.set(Some(process_age_ms()));
                }
                self.follow_editor();
                self.place_bulb();
            }
            _ => {}
        }
    }

    fn set_splitter_hot(&self, is_hot: bool) {
        if self.is_splitter_hot.replace(is_hot) != is_hot {
            self.redraw_splitter();
        }
    }

    fn redraw_splitter(&self) {
        let left = self.splitter_x();
        let area = RECT { left, top: self.top(), right: left + self.scale(SPLITTER), bottom: self.text_bottom() };
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), Some(&area), false);
        }
    }

    fn on_splitter(&self, x: i32, y: i32) -> bool {
        let left = self.splitter_x();
        self.view() == View::Split
            && !self.is_blank()
            && (left..left + self.scale(SPLITTER)).contains(&x)
            && y >= self.top()
            && y < self.text_bottom()
    }

    fn set_hot(&self, command: Option<u16>) {
        // The button of an open menu stays lit.
        let command = self.open_menu.get().or(command);
        if self.toolbar.set_hot(command) {
            self.redraw();
        }
    }

    fn message(&self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let point = || (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        match message {
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(LRESULT(1)),
            WM_MEASUREITEM => unsafe {
                let item = &mut *(lparam.0 as *mut MEASUREITEMSTRUCT);
                if item.CtlType != ODT_MENU {
                    return None;
                }
                menu::measure(item, &self.menu_look());
                return Some(LRESULT(1));
            },
            WM_DRAWITEM => unsafe {
                let item = &*(lparam.0 as *const DRAWITEMSTRUCT);
                if item.CtlType != ODT_MENU {
                    return None;
                }
                menu::draw(item, &self.menu_look());
                return Some(LRESULT(1));
            },
            WM_SIZE if wparam.0 as u32 != SIZE_MINIMIZED => {
                self.hide_words();
                self.arrange();
            }
            WM_MOVE => self.hide_words(),
            WM_SUGGESTED => self.take_word(Some(wparam.0)),
            WM_BULB => self.open_bulb(false),
            WM_GETMINMAXINFO => unsafe {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT { x: self.scale(420), y: self.scale(260) };
            },
            WM_DPICHANGED => {
                self.renew_fonts((wparam.0 & 0xFFFF) as i32);
                self.sci.set_found_look(self.theme.get(), self.settings.borrow().found_style);
                self.sci.set_code_marks(self.theme.get());
                unsafe {
                    let area = *(lparam.0 as *const RECT);
                    let (width, height) = (area.right - area.left, area.bottom - area.top);
                    let _ = SetWindowPos(
                        self.hwnd, None, area.left, area.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                set_window_icons(self.hwnd, (wparam.0 & 0xFFFF) as u32);
                self.give_lines_room();
                self.size_margins();
            }
            WM_SETFOCUS => {
                if !self.find.restore_focus() && !self.explorer.restore_focus() && !self.panel.restore_focus() {
                    self.focus_document();
                }
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                self.find.remember_focus();
                self.explorer.remember_focus();
                self.panel.remember_focus();
                return None;
            }
            WM_ACTIVATE if wparam.0 & 0xFFFF != 0 => unsafe {
                instance::was_used(self.hwnd);
                // Asking a question from here would interfere with activation.
                let _ = PostMessageW(Some(self.hwnd), WM_CHECK_FILE, WPARAM(1), LPARAM(0));
                return None;
            },
            WM_CTLCOLOREDIT if self.find.is_field(HWND(lparam.0 as _)) => {
                return Some(self.find.colours(HDC(wparam.0 as _), &self.menu_look()));
            }
            WM_CONTEXTMENU if self.find.is_field(HWND(wparam.0 as _)) => {
                let _ = menu::show_for_text_box(HWND(wparam.0 as _), self.hwnd, &self.menu_look(), lparam);
            }
            WM_CONTEXTMENU if wparam.0 == self.hwnd.0 as usize => {
                if !self.show_toolbar_menu(lparam).unwrap_or(false) {
                    return None;
                }
            }
            WM_CONTEXTMENU => {
                if !self.show_context_menu(HWND(wparam.0 as _), lparam).unwrap_or(false) {
                    return None;
                }
            }
            // The message about an error is open, and after it this program ends.
            WM_COPYDATA if std::thread::panicking() => {}
            WM_COPYDATA => match instance::received(lparam) {
                Some(files) => {
                    let is_refused = match wparam.0 {
                        instance::IF_OPEN => !self.has_all(&files),
                        instance::IF_EMPTY => !self.is_empty_window(),
                        _ => false,
                    };
                    if is_refused {
                        return Some(LRESULT(instance::REFUSED));
                    }
                    // An older program, such as the installed one, doesn't know the settings for this. A new one does.
                    if wparam.0 != instance::FROM_OLDER || start_another(&files).is_err() {
                        self.waiting.borrow_mut().extend(files);
                        self.open_waiting_later();
                    }
                    return Some(LRESULT(instance::TAKEN));
                }
                None => return None,
            },
            WM_OPEN_FILES => self.open_waiting(),
            // A dialog or a menu was closed.
            WM_ENABLE | WM_EXITMENULOOP => {
                self.open_waiting_later();
                return None;
            }
            // Not during another question. When that is closed, this window becomes active, and this comes again.
            WM_CHECK_FILE => {
                if wparam.0 == 1 {
                    self.check_folder();
                    self.ask_git_soon();
                }
                if !self.is_asking() {
                    self.check_file();
                }
            }
            WM_NOTIFY => unsafe {
                if (*(lparam.0 as *const NMHDR)).hwndFrom == self.sci.hwnd {
                    self.notified(&*(lparam.0 as *const Notification));
                }
            },
            WM_COMMAND if self.find.is_field(HWND(lparam.0 as _)) => match (wparam.0 >> 16) as u32 {
                EN_CHANGE if lparam.0 == self.find.replacement.0 as isize => self.find.replacement_typed(),
                EN_CHANGE if lparam.0 == self.find.needle.0 as isize && !self.find.is_filling() => self.search_changed(),
                EN_SETFOCUS | EN_KILLFOCUS => self.redraw(),
                _ => {}
            },
            WM_TIMER if wparam.0 == changes::ASK => self.ask_git(),
            WM_TIMER if wparam.0 == changes::COMPARE => self.compare(),
            WM_TIMER if wparam.0 == finding::LOOK_UP => {
                self.look_up();
            }
            WM_TIMER if wparam.0 == searching::FOLLOW => self.follow_text(),
            WM_TIMER if wparam.0 == hints::LIGHT_UP => self.light_bulb(),
            WM_COMMAND if lparam.0 == 0 => self.command((wparam.0 & 0xFFFF) as u16),
            WM_MOUSEMOVE => {
                let (x, y) = point();
                if self.dragging_splitter.get() {
                    let area = self.text_area();
                    let width = (area.end - area.start).max(1);
                    self.settings.borrow_mut().split = ((x - area.start) as f32 / width as f32).clamp(0.1, 0.9);
                    self.arrange_for_drag();
                } else {
                    self.set_hot(self.toolbar.button_at(x, y));
                    self.set_status_hot(self.status_at(x, y));
                    self.set_start_hot(self.start_hint_at(x, y));
                    self.set_splitter_hot(self.on_splitter(x, y));
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe {
                        let _ = TrackMouseEvent(&mut track);
                    }
                }
            }
            WM_MOUSELEAVE => {
                self.set_hot(None);
                self.set_status_hot(None);
                self.set_start_hot(None);
                self.set_splitter_hot(false);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                // The clipboard can be for the name of a file that is being written.
                let is_menu = |command| (cmd::FILE_MENU..=cmd::APPEARANCE_MENU).contains(&command);
                let keeps = |command| cmd::is_for_boxes(command) || is_menu(command);
                if !self.toolbar.command_at(x, y).is_some_and(keeps) {
                    self.end_naming();
                }
                if self.on_splitter(x, y) {
                    self.dragging_splitter.set(true);
                    unsafe { SetCapture(self.hwnd) };
                    self.redraw_splitter();
                } else if let Some(command) = self.toolbar.command_at(x, y) {
                    // The button that opened the bar for Find and Replace closes it again.
                    let closes = matches!(command, cmd::FIND | cmd::REPLACE) && self.toolbar.is_active(command);
                    match command {
                        _ if closes => self.command(cmd::FIND_CLOSE),
                        cmd::SEARCH_FILES => self.use_opener(panel::Page::Search),
                        _ => self.command(command),
                    }
                } else if let Some(command) = self.status_at(x, y) {
                    match command {
                        cmd::SEARCH_FILES => self.use_opener(panel::Page::Search),
                        cmd::SHOW_CHANGES => self.use_opener(panel::Page::Changes),
                        _ => self.command(command),
                    }
                } else if let Some(command) = self.start_hint_at(x, y) {
                    self.command(command);
                }
            }
            WM_LBUTTONUP => {
                if self.dragging_splitter.replace(false) {
                    let (x, y) = point();
                    self.set_splitter_hot(self.on_splitter(x, y));
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.sync_viewer();
                }
            }
            WM_CAPTURECHANGED => {
                self.dragging_splitter.set(false);
                self.redraw_splitter();
            }
            WM_SETCURSOR => {
                let mut at = POINT::default();
                unsafe {
                    let _ = GetCursorPos(&mut at);
                    let _ = ScreenToClient(self.hwnd, &mut at);
                    if wparam.0 != self.hwnd.0 as usize || !self.on_splitter(at.x, at.y) {
                        return None;
                    }
                    SetCursor(LoadCursorW(None, IDC_SIZEWE).ok());
                }
                return Some(LRESULT(1));
            }
            WM_SETTINGCHANGE => {
                let dark = theme::of(Mode::System).dark;
                if self.settings.borrow().mode == Mode::System && dark != self.theme.get().dark {
                    self.apply_look();
                }
                return None;
            }
            WM_PARSED => self.parsed(*unsafe { Box::from_raw(lparam.0 as *mut Parsed) }),
            WM_FOLDER_READ => self.folder_was_read(*unsafe { Box::from_raw(lparam.0 as *mut folder::Read) }),
            WM_FOLDER_CHANGED => self.folder_changed(*unsafe { Box::from_raw(lparam.0 as *mut folder::Changed) }),
            WM_FIELD_PAINTED => self.find.draw_hint(HWND(wparam.0 as _), &self.menu_look()),
            WM_FOLDER_WALKED => self.folder_was_walked(*unsafe { Box::from_raw(lparam.0 as *mut folder::Walked) }),
            WM_SEARCHED => self.files_were_searched(*unsafe { Box::from_raw(lparam.0 as *mut hunt::Catch) }),
            WM_FOLLOW_TABS => self.follow_tabs(),
            WM_FRAME => self.next_frame(),
            WM_GIT => self.git_answered(*unsafe { Box::from_raw(lparam.0 as *mut git::Answer) }),
            WM_GIT_DONE => self.git_done(*unsafe { Box::from_raw(lparam.0 as *mut git::Done) }),
            WM_BRANCHES => self.choose_branch(*unsafe { Box::from_raw(lparam.0 as *mut git::branches::Branches) }),
            WM_REPLACED => self.files_were_changed(*unsafe { Box::from_raw(lparam.0 as *mut file_changes::Done) }),
            WM_REVIEWED => self.reviewed(*unsafe { Box::from_raw(lparam.0 as *mut git::Texts) }),
            WM_RENAMED => {
                let told = *unsafe { Box::from_raw(lparam.0 as *mut std::result::Result<(), String>) };
                if let Err(why) = told {
                    self.notify(&format!("Git doesn't know about the new name: {}", mdcore::git::plain_answer(&why)));
                }
                self.ask_git_soon();
            }
            WM_ASIDES => self.asides_looked_at(*unsafe { Box::from_raw(lparam.0 as *mut git::aside::Looked) }),
            WM_COMPARED => self.compared(*unsafe { Box::from_raw(lparam.0 as *mut changes::Compared) }),
            WM_SHOW_TOUR => self.show_tour(),
            WM_BAR_MOVED => self.bar_moved(wparam.0, lparam),
            WM_MARK_PRESSED => self.go_to_match(wparam.0),
            WM_VIEWER_SCROLLED => {
                if self.view() == View::Split {
                    self.sync_editor();
                }
            }
            WM_VIEWER_LINK => self.follow_link(&unsafe { Box::from_raw(lparam.0 as *mut String) }),
            WM_VIEWER_PRESSING => self.prepare_press(),
            WM_VIEWER_PRESSED => self.preview_pressed(wparam.0),
            WM_VIEWER_BUTTON if self.in_code() => self.code_button(wparam.0),
            WM_VIEWER_BUTTON => self.table_button(wparam.0),
            WM_VIEWER_TYPED => self.typed_in_preview(wparam.0 as u16),
            WM_VIEWER_ZOOM => self.zoom(Some(if wparam.0 == 1 { 1 } else { -1 })),
            // What is being asked is about the document in use, and so that one has to stay.
            WM_QUERYENDSESSION if self.is_asking() => {
                return Some(LRESULT((!self.is_any_unsaved() || self.keep_texts(true)) as isize));
            }
            WM_CLOSE if self.is_asking() => {}
            WM_QUERYENDSESSION => return Some(LRESULT(self.may_close(true) as isize)),
            // Windows is shutting down, or an installer wants to update this program. The question
            // about unsaved changes was already asked by the message above.
            WM_ENDSESSION if wparam.0 != 0 => {
                self.waiting.take();
                if !self.shows_guide() {
                    self.save_settings();
                }
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            WM_CLOSE => {
                if self.may_close(false) {
                    // Its view and its place are not those of documents.
                    if !self.shows_guide() {
                        self.save_settings();
                    }
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                }
            }
            WM_DESTROY => {
                // No file is left out because the program ends.
                self.panel.replace.wait();
                git::renames::wait();
                unsafe { PostQuitMessage(0) }
            }
            _ => return None,
        }
        Some(LRESULT(0))
    }

    /// Writes how long start-up took, then closes. Used by `--measure-startup`.
    fn report_startup(&self, empty: bool) {
        let Some(file) = &self.measure else { return };
        if !self.viewer.painted.get() && !empty {
            return;
        }
        let editor = self.editor_painted.get().unwrap_or(-1.0);
        let _ = std::fs::write(file, format!("{editor:.1} {:.1}\n", process_age_ms()));
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

fn add_alerts(menu: &mut Menu) {
    for (index, (name, _)) in ALERTS.iter().enumerate() {
        menu.item(cmd::ALERT + index as u16, name, true, false);
    }
}

fn add_styles(menu: &mut Menu, editing: bool) {
    menu.item(cmd::BOLD, "Bold\tCtrl+B", editing, false);
    menu.item(cmd::ITALIC, "Italic\tCtrl+I", editing, false);
    menu.item(cmd::STRIKE, "Strikethrough\tCtrl+Shift+X", editing, false);
    menu.item(cmd::CODE, "Inline code\tCtrl+E", editing, false);
}

/// The kinds of files that a file dialog offers. The last of them is `ALL_FILES`.
fn filters(kinds: &[(&str, String); ALL_FILES as usize]) -> HSTRING {
    HSTRING::from(kinds.iter().map(|(name, patterns)| format!("{name}\0{patterns}\0")).collect::<String>())
}

fn all_files() -> (&'static str, String) {
    ("All files", "*.*".to_string())
}

/// Which files are in a language, for a file dialog.
fn patterns(language: &Language) -> String {
    let ends = language.ends.iter().map(|end| format!("*.{end}"));
    ends.chain(language.names.iter().map(|name| name.to_string())).collect::<Vec<_>>().join(";")
}

/// Whether files are called like the language, without an ending.
fn has_own_name(language: &Language) -> bool {
    language.names.contains(&language.name.to_lowercase().as_str())
}

fn eol_mode(eol: Eol) -> u32 {
    match eol {
        Eol::CrLf => SC_EOL_CRLF,
        Eol::Lf => SC_EOL_LF,
        Eol::Cr => SC_EOL_CR,
    }
}

fn code_look(settings: &Settings) -> viewer::CodeLook {
    viewer::CodeLook {
        numbers: settings.code_numbers,
        wrap: settings.code_wrap,
        indent: code_indent(settings),
    }
}

fn code_indent(settings: &Settings) -> i32 {
    if settings.code_indent == 0 { settings.indent } else { settings.code_indent }
}

fn viewer_fonts(settings: &Settings, mono: &str) -> viewer::Fonts {
    let name = |font: &Font, default: &str| HSTRING::from(if font.name.is_empty() { default } else { &font.name });
    // Points to pixels, whole ones for sharp text.
    let pixels = |font: &Font| (font.size as f32 * 96.0 / 72.0).round();
    let (text, code) = (&settings.preview_font, &settings.code_font);
    viewer::Fonts {
        text: name(text, SANS),
        text_size: pixels(text),
        code: name(code, mono),
        code_size: pixels(code),
        scripts: ScriptFonts::new(settings),
    }
}

/// Milliseconds since Windows created this process.
fn process_age_ms() -> f64 {
    let ticks = |time: FILETIME| (time.dwHighDateTime as u64) << 32 | time.dwLowDateTime as u64;
    let mut times = [FILETIME::default(); 4];
    let [created, exited, kernel, user] = &mut times;
    unsafe {
        let _ = GetProcessTimes(GetCurrentProcess(), created, exited, kernel, user);
        ticks(GetSystemTimePreciseAsFileTime()).saturating_sub(ticks(*created)) as f64 / 10_000.0
    }
}

/// Starts this program once more.
fn start_another(arguments: impl IntoIterator<Item = impl AsRef<OsStr>>) -> io::Result<()> {
    std::process::Command::new(std::env::current_exe()?).args(arguments).spawn().map(drop)
}

/// What is saved, but not while another window is saving.
fn read_settings(config: Option<&Path>, family: Family) -> Option<Settings> {
    let _lock = family.lock_settings();
    let text = files::read_settings(config?).filter(|text| !text.trim().is_empty())?;
    Some(Settings::parse(&text))
}

fn config_folder() -> Option<PathBuf> {
    match std::env::var_os("STRYK_CONFIG") {
        Some(folder) => Some(folder.into()),
        None => std::env::var_os("APPDATA").map(|folder| Path::new(&folder).join(NAME)),
    }
}

/// If the program ever crashes, unsaved text is written next to the settings.
fn save_text_on_crash() {
    std::panic::set_hook(Box::new(|info| {
        let Some(app) = app() else { return };
        let mut message = format!("{NAME} has to close because of an error.\n\n{info}");
        if let Some(folder) = &app.config {
            let _ = std::fs::create_dir_all(folder);
            let files: Vec<_> = app.rescue(folder).iter().map(|file| file.display().to_string()).collect();
            if !files.is_empty() {
                message += &format!("\n\nText that wasn't saved is now in\n{}", files.join("\n"));
            }
        }
        app.ask(&message, MB_ICONERROR);
    }));
}

/// What the title bar and the taskbar say: the open folder, the file in use, and the program.
fn window_title(mark: &str, folder: Option<&str>, file: Option<&str>) -> String {
    let parts: Vec<_> = [folder, file, Some(NAME)].into_iter().flatten().collect();
    format!("{mark}{}", parts.join(" — "))
}

/// Shows the program's icon in the title bar and the taskbar, in the sizes for the screen the window is on.
fn set_window_icons(hwnd: HWND, dpi: u32) {
    for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
        unsafe {
            let Ok(icon) = icons::program(GetSystemMetricsForDpi(metric, dpi)) else { continue };
            let old = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as *mut _));
            }
        }
    }
}

fn create_fonts(name: &str, dpi: i32) -> Fonts {
    let icons = |size: i32| icons::font(size * dpi / 96);
    Fonts { text: ui_font::create(name, dpi), icons: icons(18), small_icons: icons(icons::SMALL) }
}

/// Makes popup menus dark. Windows has no documented way to ask for this, so the function
/// is looked up by number; where it doesn't exist, menus simply stay light.
fn set_menu_theme(dark: bool) {
    unsafe {
        let Ok(library) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(set_mode) = GetProcAddress(library, PCSTR(135 as _)) {
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(if dark { 2 } else { 3 });
        }
        if let Some(flush) = GetProcAddress(library, PCSTR(136 as _)) {
            let flush: extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

extern "system" fn window_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    app()
        .filter(|app| app.hwnd == hwnd)
        .and_then(|app| app.message(message, wparam, lparam))
        .unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, message, wparam, lparam) })
}
