//! The main window: toolbar, editor, preview and status bar.
use std::cell::{Cell, RefCell};
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use mdcore::blocks::{self, List};
use mdcore::edit::{self, Enter};
use mdcore::emoji;
use mdcore::insert;
use mdcore::links::{Target, classify};
use mdcore::model::{Document, Syntax, parse_open, unchanged};
use mdcore::pairs::{self, Typed};
use mdcore::settings::{Font, Settings, Theme as ThemeChoice, View};
use mdcore::style::State;
use mdcore::text::{self, Encoding, Eol};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Ole::{OleInitialize, RevokeDragDrop};
use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTimePreciseAsFileTime};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, MEASUREITEMSTRUCT, NMHDR, ODT_MENU, SetWindowTheme, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, PWSTR, Result, w};

mod code_editing;
mod preview_editing;
mod table_editing;

use crate::clipboard::{self, Content};
use crate::commands as cmd;
use crate::files::{self, Stamp};
use crate::link_box::{self, Answer};
use crate::menu::{self, Menu};
use crate::sci::*;
use crate::settings_window;
use crate::theme::{self, DARK, LIGHT, Theme, bgr};
use crate::viewer::{
    self, Viewer, WM_VIEWER_BUTTON, WM_VIEWER_LINK, WM_VIEWER_PRESSED, WM_VIEWER_PRESSING, WM_VIEWER_SCROLLED, WM_VIEWER_TYPED, WM_VIEWER_ZOOM,
};

const NAME: &str = "Markdown Editor";
/// `lparam` is a `Box<Parsed>`.
const WM_PARSED: u32 = WM_APP + 1;
const WM_CHECK_FILE: u32 = WM_APP + 2;

const BAR: i32 = 40;
const STATUS: i32 = 26;
const SPLITTER: i32 = 6;
/// The folder next to a document that receives its pictures.
const PICTURES: &str = "images";
const HEADINGS: [&str; 7] =
    ["Normal text", "Heading 1", "Heading 2", "Heading 3", "Heading 4", "Heading 5", "Heading 6"];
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
    doc: Arc<Document>,
    prefix: usize,
    suffix: usize,
}

struct Button {
    command: u16,
    label: &'static str,
    icon: bool,
    /// Has an arrow and a fixed width, because its label changes.
    list: bool,
    active: bool,
    hint: &'static str,
    area: RECT,
}

struct Fonts {
    text: HFONT,
    icons: HFONT,
    small_icons: HFONT,
}

struct Find {
    dialog: HWND,
    request: FINDREPLACEW,
    needle: [u16; 512],
    replacement: [u16; 512],
}

pub struct App {
    hwnd: HWND,
    sci: Sci,
    viewer: Rc<Viewer>,
    settings: RefCell<Settings>,
    config: Option<PathBuf>,
    path: RefCell<Option<PathBuf>>,
    encoding: Cell<Encoding>,
    stamp: Cell<Option<Stamp>>,
    theme: Cell<&'static Theme>,
    /// The default font for code in the preview.
    mono: &'static str,
    fonts: RefCell<Fonts>,
    buttons: RefCell<Vec<Button>>,
    hot: Cell<Option<u16>>,
    /// The heading level of the line with the caret, 0 for normal text.
    heading: Cell<usize>,
    /// A short message shown in the status bar until the next key press.
    notice: RefCell<String>,
    status: RefCell<String>,
    dragging_splitter: Cell<bool>,
    parser: Sender<Job>,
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
    find: RefCell<Find>,
    /// The message number the find dialog uses.
    find_event: u32,
    measure: Option<PathBuf>,
    editor_painted: Cell<Option<f64>>,
}

/// The text to parse, and the place from `open_place` that is shown as what it is about to be.
type Job = (String, Syntax, Option<usize>);

/// Parses on its own thread, so typing never waits for a large document.
fn start_parser(hwnd: HWND, jobs: Receiver<Job>) {
    let window = hwnd.0 as isize;
    std::thread::spawn(move || {
        let mut current = Arc::new(Document::default());
        for (text, syntax, open) in jobs {
            let doc = Arc::new(parse_open(&text, syntax, open));
            let (prefix, suffix) = unchanged(&current.blocks, &doc.blocks);
            current = doc.clone();
            let parsed = Box::into_raw(Box::new(Parsed { doc, prefix, suffix }));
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
    let file = arguments.next().map(|path| std::path::absolute(&path).unwrap_or(path.into()));

    unsafe {
        OleInitialize(None)?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_procedure),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            lpszClassName: w!("MarkdownEditor"),
            ..Default::default()
        };
        RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0), w!("MarkdownEditor"), &HSTRING::from(NAME),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN, CW_USEDEFAULT, CW_USEDEFAULT, 1200, 800,
            None, None, Some(instance), None,
        )?;

        let config = config_folder();
        let settings = config
            .as_ref()
            .and_then(|folder| std::fs::read_to_string(folder.join("settings.txt")).ok())
            .map_or_else(Settings::default, |text| Settings::parse(&text));
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mono = viewer::mono_font(&dwrite);
        let (parser, jobs) = channel();
        start_parser(hwnd, jobs);
        let app = Rc::new(App {
            hwnd,
            sci: Sci::new(hwnd, instance)?,
            viewer: Viewer::new(hwnd, instance, dwrite, viewer_fonts(&settings, mono), code_look(&settings))?,
            config,
            path: RefCell::new(None),
            encoding: Cell::new(Encoding::Utf8),
            stamp: Cell::new(None),
            theme: Cell::new(&LIGHT),
            mono,
            fonts: RefCell::new(create_fonts(GetDpiForWindow(hwnd) as i32)),
            buttons: RefCell::default(),
            hot: Cell::new(None),
            heading: Cell::new(0),
            notice: RefCell::default(),
            status: RefCell::default(),
            dragging_splitter: Cell::new(false),
            parser,
            parsing: Cell::new(false),
            stale: Cell::new(false),
            viewer_ready: Cell::new(false),
            words: Cell::new(0),
            viewer_leads: Cell::new(false),
            followed_to: Cell::new(-1),
            preview: Default::default(),
            find_event: RegisterWindowMessageW(FINDMSGSTRINGW),
            find: RefCell::new(Find {
                dialog: HWND::default(),
                request: FINDREPLACEW::default(),
                needle: [0; 512],
                replacement: [0; 512],
            }),
            measure,
            editor_painted: Cell::new(None),
            settings: RefCell::new(settings),
        });
        APP.set(Some(app.clone()));
        save_text_on_crash();
        app.start(file)?;

        let accelerators = cmd::accelerators()?;
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let dialog = app.find.borrow().dialog;
            if !dialog.is_invalid() && IsDialogMessageW(dialog, &message).as_bool() {
                continue;
            }
            if message.message == WM_DROPFILES {
                app.dropped(HDROP(message.wParam.0 as _));
                continue;
            }
            if TranslateAcceleratorW(hwnd, accelerators, &message) != 0 
                || app.key_pressed(&message)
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
    APP.take();
    Ok(())
}

impl App {
    fn start(&self, file: Option<PathBuf>) -> Result<()> {
        unsafe {
            // Accept files dropped anywhere, including on the editor.
            let _ = RevokeDragDrop(self.sci.hwnd);
            self.sci.send(SCI_SETDRAGDROPENABLED, 0, 0);
            for window in [self.hwnd, self.sci.hwnd, self.viewer.hwnd] {
                DragAcceptFiles(window, true);
            }
        }
        self.sci.send(SCI_SETEOLMODE, eol_mode(self.settings.borrow().new_eol) as usize, 0);
        self.apply_look();
        self.apply_editor_options();
        if let Some(file) = file {
            self.load(&file);
        }
        self.update_title();

        let (window, maximized) = {
            let settings = self.settings.borrow();
            (settings.window, settings.maximized)
        };
        unsafe {
            if let Some([x, y, width, height]) = window {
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
        self.settings.borrow().view
    }

    fn client(&self) -> RECT {
        let mut client = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut client);
        }
        client
    }

    /// Left edge of the divider between editor and preview.
    fn splitter_x(&self) -> i32 {
        let width = self.client().right;
        let least = self.scale(120).min(width / 2);
        ((width as f32 * self.settings.borrow().split) as i32).clamp(least, (width - least).max(least))
    }

    /// Positions the editor and the preview.
    fn arrange(&self) {
        let client = self.client();
        let top = self.scale(BAR);
        let height = (client.bottom - top - self.scale(STATUS)).max(0);
        let (editor, preview) = match self.view() {
            View::Editor => (Some((0, client.right)), None),
            View::Preview => (None, Some((0, client.right))),
            View::Split => {
                let divider = self.splitter_x();
                let right = divider + self.scale(SPLITTER);
                (Some((0, divider)), Some((right, (client.right - right).max(0))))
            }
        };
        let place = |window: HWND, area: Option<(i32, i32)>, above: i32| unsafe {
            let _ = match area {
                Some((x, width)) => {
                    SetWindowPos(
                        window, None, x, top + above, width, (height - above).max(0),
                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                    )
                }
                None => SetWindowPos(
                    window, None, 0, 0, 0, 0,
                    SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_HIDEWINDOW,
                ),
            };
        };
        place(self.sci.hwnd, editor, self.scale(10));
        // Until there is something to show, the window's own background looks calmer.
        place(self.viewer.hwnd, preview.filter(|_| self.viewer_ready.get()), 0);
        self.redraw();
    }

    fn redraw(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn focus_document(&self) {
        let window = if self.view() == View::Preview || self.in_preview() { self.viewer.hwnd } else { self.sci.hwnd };
        unsafe {
            let _ = SetFocus(Some(window));
        }
    }

    // ---- Appearance

    fn apply_look(&self) {
        let dark = match self.settings.borrow().theme {
            ThemeChoice::System => theme::system_is_dark(),
            ThemeChoice::Light => false,
            ThemeChoice::Dark => true,
        };
        let theme = if dark { &DARK } else { &LIGHT };
        self.theme.set(theme);
        let Font { name, size } = self.settings.borrow().editor_font.clone();
        self.sci.set_look(theme, if name.is_empty() { EDITOR_FONT } else { &name }, size);
        self.apply_zoom();
        unsafe {
            let value = windows::core::BOOL::from(dark);
            let _ = DwmSetWindowAttribute(
                self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const value).cast(), size_of_val(&value) as u32,
            );
            let name = if dark { w!("DarkMode_Explorer") } else { w!("Explorer") };
            for window in [self.sci.hwnd, self.viewer.hwnd] {
                let _ = SetWindowTheme(window, name, None);
            }
            set_menu_theme(dark);
        }
        self.redraw();
    }

    fn apply_editor_options(&self) {
        let wrap = if self.settings.borrow().wrap { SC_WRAP_WORD } else { SC_WRAP_NONE };
        self.sci.send(SCI_SETWRAPMODE, wrap as usize, 0);
        let (indent, typewriter) = {
            let settings = self.settings.borrow();
            (settings.indent, settings.typewriter)
        };
        self.sci.send(SCI_SETTABWIDTH, indent as usize, 0);
        let policy = if typewriter { CARET_STRICT | CARET_EVEN } else { CARET_EVEN };
        self.sci.send(SCI_SETYCARETPOLICY, policy as usize, 0);
        // The last line can only be in the middle if there may be nothing below it.
        self.sci.send(SCI_SETENDATLASTLINE, !typewriter as usize, 0);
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
        let (fonts, code) = {
            let settings = self.settings.borrow();
            (viewer_fonts(&settings, self.mono), code_look(&settings))
        };
        self.viewer.set_look(self.theme.get(), fonts, code, self.zoom_factor());
        self.size_margins();
    }

    /// Zooming adds points to the editor's text; the preview grows by the same factor.
    fn zoom_factor(&self) -> f32 {
        let settings = self.settings.borrow();
        let size = settings.editor_font.size;
        (size + settings.zoom).max(2) as f32 / size as f32
    }

    fn show_settings(&self) {
        let shown = viewer::font_families().and_then(|families| {
            let settings = self.settings.borrow().clone();
            let defaults = [EDITOR_FONT, SANS, self.mono];
            settings_window::show(self.hwnd, self.menu_look(), &settings, &families, defaults, &|settings| {
                self.apply_settings(settings);
            })
        });
        self.focus_document();
        match shown {
            Ok(()) => self.save_settings(),
            Err(error) => self.notify(&format!("Can't show the settings: {error}")),
        }
    }

    fn apply_settings(&self, settings: &Settings) {
        let before = self.settings.replace(settings.clone());
        let fonts = |settings: &Settings| {
            [&settings.editor_font, &settings.preview_font, &settings.code_font].map(Font::clone)
        };
        if fonts(&before) != fonts(settings) {
            self.apply_look();
        } else if code_look(&before) != code_look(settings) {
            self.apply_zoom();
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
    }

    fn update_title(&self) {
        let path = self.path.borrow();
        let name = path.as_deref().and_then(Path::file_name).map_or("Untitled".into(), |n| n.to_string_lossy());
        let mark = if self.modified() { "● " } else { "" };
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(format!("{mark}{name} — {NAME}")));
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

    fn update_status(&self) {
        let caret = self.sci.send(SCI_GETCURRENTPOS, 0, 0) as usize;
        let line = self.sci.line_at(caret);
        let start = self.sci.line_range(line);
        // Only the start of the line matters, and lines can be very long.
        let heading = insert::heading_level(&self.sci.text_in(start.start..start.end.min(start.start + 7)));
        if self.heading.replace(heading) != heading {
            self.redraw();
        }
        let line = line + 1;
        let column = self.sci.send(SCI_GETCOLUMN, caret, 0) + 1;
        let encoding = match self.encoding.get() {
            Encoding::Utf8 => "UTF-8",
            Encoding::Utf8Bom => "UTF-8 with BOM",
            Encoding::Utf16Le => "UTF-16 LE",
            Encoding::Utf16Be => "UTF-16 BE",
            Encoding::Windows1252 => "Windows-1252",
        };
        let eol = ["CRLF", "CR", "LF"][self.sci.send(SCI_GETEOLMODE, 0, 0) as usize % 3];
        let words = self.words.get();
        let plural = if words == 1 { "" } else { "s" };
        let zoom = (self.zoom_factor() * 100.0) as i32;
        let status =
            format!("Ln {line}, Col {column}     {words} word{plural}     {zoom}%     {eol}     {encoding}");
        if *self.status.borrow() != status {
            *self.status.borrow_mut() = status;
            self.redraw_status();
        }
    }

    fn make_buttons(&self, dc: HDC) -> Vec<Button> {
        let view = self.view();
        let text = |command, label, active, hint| Button {
            command, label, icon: false, list: false, active, hint, area: RECT::default(),
        };
        let icon = |command, label, hint| Button {
            command, label, icon: true, list: false, active: false, hint, area: RECT::default(),
        };
        let mut left = vec![
            text(cmd::FILE_MENU, "File", false, "File menu (Alt+F)"),
            text(cmd::EDIT_MENU, "Edit", false, "Edit menu (Alt+E)"),
            text(cmd::INSERT_MENU, "Insert", false, "Insert menu (Alt+I)"),
            text(cmd::VIEW_MENU, "View", false, "View menu (Alt+V)"),
        ];
        let headings = text(
            cmd::HEADING_MENU, HEADINGS[self.heading.get()], false, "Heading or normal text (Ctrl+1 to Ctrl+6)",
        );
        let mut icons = vec![
            Button { list: true, ..headings },
            icon(cmd::BOLD, "\u{E8DD}", "Bold (Ctrl+B)"),
            icon(cmd::ITALIC, "\u{E8DB}", "Italic (Ctrl+I)"),
            icon(cmd::STRIKE, "\u{EDE0}", "Strikethrough (Ctrl+Shift+X)"),
            icon(cmd::CODE, "\u{E943}", "Inline code (Ctrl+E)"),
            icon(cmd::LINK, "\u{E71B}", "Link (Ctrl+K)"),
            icon(cmd::IMAGE, "\u{E8B9}", "Picture (Ctrl+Shift+I)"),
            icon(cmd::BULLETS, "\u{E8FD}", "Bulleted list (Ctrl+Shift+8)"),
            icon(cmd::QUOTE, "\u{E9B2}", "Quote (Ctrl+Shift+9)"),
        ];
        let mut right = vec![
            text(cmd::VIEW_EDITOR, "Editor", view == View::Editor, "Editor only (Ctrl+Shift+1)"),
            text(cmd::VIEW_SPLIT, "Split", view == View::Split, "Editor and preview (Ctrl+Shift+2)"),
            text(cmd::VIEW_PREVIEW, "Preview", view == View::Preview, "Preview only (Ctrl+Shift+3)"),
        ];
        let (margin, height) = (self.scale(6), self.scale(BAR));
        let fonts = self.fonts.borrow();
        let measure = |button: &Button| {
            if button.icon {
                return self.scale(34);
            }
            if button.list {
                return self.scale(112);
            }
            let units: Vec<u16> = button.label.encode_utf16().collect();
            let mut size = SIZE::default();
            unsafe {
                SelectObject(dc, fonts.text.into());
                let _ = GetTextExtentPoint32W(dc, &units, &mut size);
            }
            size.cx + self.scale(22)
        };
        let place = |buttons: &mut Vec<Button>, mut x: i32| {
            for button in buttons {
                let width = measure(button);
                button.area = RECT { left: x, top: margin, right: x + width, bottom: height - margin };
                x += width + self.scale(2);
            }
            x
        };
        let after = place(&mut left, margin);
        place(&mut icons, after + self.scale(12));
        let total: i32 = right.iter().map(|button| measure(button) + self.scale(2)).sum();
        let start = self.client().right - total - margin;
        place(&mut right, start);
        if view != View::Preview || self.in_preview() {
            // In a narrow window, only what fits is shown.
            left.extend(icons.into_iter().take_while(|button| button.area.right < start));
        }
        left.extend(right);
        left
    }

    fn paint(&self) {
        let theme = self.theme.get();
        let client = self.client();
        let (bar, status) = (self.scale(BAR), client.bottom - self.scale(STATUS));
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.hwnd, &mut paint);
            let dc = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, client.right.max(1), client.bottom.max(1));
            let before = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            let fill = |area: RECT, colour: u32| {
                let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                FillRect(dc, &area, brush);
                let _ = DeleteObject(brush.into());
            };
            let area = |left, top, right, bottom| RECT { left, top, right, bottom };
            let pixel = self.scale(1).max(1);
            fill(client, theme.page);
            fill(area(0, 0, client.right, bar), theme.bar);
            fill(area(0, bar - pixel, client.right, bar), theme.border);
            fill(area(0, status, client.right, client.bottom), theme.bar);
            fill(area(0, status, client.right, status + pixel), theme.border);
            if self.view() == View::Split {
                let x = self.splitter_x();
                fill(area(x, bar, x + self.scale(SPLITTER), status), theme.bar);
            }

            let fonts_text = self.fonts.borrow().text;
            let fonts_icons = self.fonts.borrow().icons;
            let fonts_small = self.fonts.borrow().small_icons;
            let write = |text: &str, mut area: RECT, colour: u32, font: HFONT, format| {
                if text.is_empty() {
                    return; // `DrawTextW` crashes on empty text.
                }
                let mut units: Vec<u16> = text.encode_utf16().collect();
                SelectObject(dc, font.into());
                SetTextColor(dc, COLORREF(bgr(colour) as u32));
                DrawTextW(dc, &mut units, &mut area, format | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            };
            let buttons = self.make_buttons(dc);
            let mut hint = String::new();
            for button in &buttons {
                let hot = self.hot.get() == Some(button.command);
                if hot || button.active {
                    let colour = if button.active { theme.pressed } else { theme.hover };
                    let brush = CreateSolidBrush(COLORREF(bgr(colour) as u32));
                    let pen = GetStockObject(NULL_PEN);
                    SelectObject(dc, brush.into());
                    SelectObject(dc, pen);
                    let RECT { left, top, right, bottom } = button.area;
                    let round = self.scale(8);
                    let _ = RoundRect(dc, left, top, right + 1, bottom + 1, round, round);
                    SelectObject(dc, GetStockObject(NULL_BRUSH));
                    let _ = DeleteObject(brush.into());
                }
                if hot {
                    hint = button.hint.to_string();
                }
                let font = if button.icon { fonts_icons } else { fonts_text };
                if button.list {
                    let mut inside = button.area;
                    inside.left += self.scale(10);
                    inside.right -= self.scale(8);
                    write(button.label, inside, theme.text, font, DT_LEFT);
                    write("\u{E70D}", inside, theme.muted, fonts_small, DT_RIGHT);
                } else {
                    write(button.label, button.area, theme.text, font, DT_CENTER);
                }
            }
            *self.buttons.borrow_mut() = buttons;

            let pad = self.scale(12);
            let line = area(pad, status + pixel, client.right - pad, client.bottom);
            write(&self.status.borrow(), line, theme.muted, fonts_text, DT_RIGHT);
            let message = if hint.is_empty() { self.notice.borrow().clone() } else { hint };
            write(&message, line, theme.text, fonts_text, DT_LEFT);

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
        let _ = self.parser.send((self.sci.with_text(str::to_string), self.settings.borrow().syntax, open));
    }

    fn parsed(&self, parsed: Parsed) {
        self.words.set(parsed.doc.words);
        let empty = parsed.doc.blocks.is_empty();
        self.viewer.set_document(parsed.doc, parsed.prefix, parsed.suffix);
        self.parsing.set(false);
        if !self.viewer_ready.replace(true) {
            self.arrange();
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

    /// Number of screen lines in the document, counting wrapped lines.
    fn screen_lines(&self) -> isize {
        let last = self.sci.send(SCI_GETLINECOUNT, 0, 0) - 1;
        self.sci.send(SCI_VISIBLEFROMDOCLINE, last as usize, 0) + self.sci.send(SCI_WRAPCOUNT, last as usize, 0)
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
        self.sci.send(SCI_GETMODIFY, 0, 0) != 0
    }

    fn ask(&self, text: &str, buttons: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
        unsafe { MessageBoxW(Some(self.hwnd), &HSTRING::from(text), &HSTRING::from(NAME), buttons) }
    }

    fn name(&self) -> String {
        let path = self.path.borrow();
        path.as_deref().and_then(Path::file_name).map_or("Untitled".into(), |n| n.to_string_lossy().into())
    }

    /// Offers to save unsaved changes. Returns false if the user wants to stay.
    fn may_discard(&self) -> bool {
        if !self.modified() {
            return true;
        }
        match self.ask(&format!("Save changes to {}?", self.name()), MB_YESNOCANCEL | MB_ICONWARNING) {
            IDYES => self.save(),
            IDNO => true,
            _ => false,
        }
    }

    fn load(&self, path: &Path) {
        let (content, encoding) = match std::fs::read(path) {
            Ok(bytes) => text::decode(&bytes),
            // Opening a name that doesn't exist yet starts a new file there.
            Err(error) if error.kind() == io::ErrorKind::NotFound => (String::new(), Encoding::Utf8),
            Err(error) => {
                self.ask(&format!("Can't open {}.\n\n{error}", path.display()), MB_ICONERROR);
                return;
            }
        };
        self.show_text(&content, encoding, Some(path));
        self.settings.borrow_mut().add_recent(&path.to_string_lossy());
    }

    fn show_text(&self, content: &str, encoding: Encoding, path: Option<&Path>) {
        self.leave_preview();
        let eol = eol_mode(text::detect_eol(content).unwrap_or(self.settings.borrow().new_eol));
        self.sci.load(content);
        self.sci.send(SCI_SETEOLMODE, eol as usize, 0);
        self.encoding.set(encoding);
        self.stamp.set(path.and_then(files::stamp));
        *self.path.borrow_mut() = path.map(Path::to_path_buf);
        self.viewer_leads.set(false);
        self.viewer.reset(path.and_then(Path::parent).map(Path::to_path_buf));
        self.size_margins();
        self.update_title();
        self.update_status();
    }

    fn open(&self) {
        if let Some(path) = self.choose_file(false)
            && self.may_discard()
        {
            self.load(&path);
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
        self.write(&path)
    }

    fn save_as(&self) -> bool {
        let Some(path) = self.choose_file(true) else { return false };
        if !self.write(&path) {
            return false;
        }
        *self.path.borrow_mut() = Some(path.clone());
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
        self.stamp.set(files::stamp(path));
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
        let now = files::stamp(&path);
        if now.is_none() || now == self.stamp.get() {
            return;
        }
        // Ask only once per change.
        self.stamp.set(now);
        let question = format!("{} was changed by another program.\n\nLoad the new version and lose your changes?", self.name());
        if self.modified() && self.ask(&question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
            return;
        }
        let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
        let caret = self.sci.selection().start;
        self.load(&path);
        let caret = caret.min(self.sci.len());
        self.sci.select(caret..caret);
        self.sci.send(SCI_SETFIRSTVISIBLELINE, first as usize, 0);
        self.notify("Reloaded: the file was changed by another program");
    }

    fn choose_file(&self, save: bool) -> Option<PathBuf> {
        let mut buffer = [0u16; 32768];
        if save {
            let suggested = match &*self.path.borrow() {
                Some(path) => path.to_string_lossy().into_owned(),
                None => "Untitled.md".into(),
            };
            for (slot, unit) in buffer.iter_mut().zip(suggested.encode_utf16().take(32000)) {
                *slot = unit;
            }
        }
        let filter = w!("Markdown and text\0*.md;*.markdown;*.mdown;*.mkd;*.txt\0All files\0*.*\0");
        self.file_dialog(filter, save, &mut buffer)
    }

    fn choose_open(&self, filter: PCWSTR) -> Option<PathBuf> {
        self.file_dialog(filter, false, &mut [0u16; 32768])
    }

    fn file_dialog(&self, filter: PCWSTR, save: bool, buffer: &mut [u16]) -> Option<PathBuf> {
        let flags = if save {
            OFN_OVERWRITEPROMPT | OFN_PATHMUSTEXIST
        } else {
            OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST
        };
        let mut request = OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: self.hwnd,
            lpstrFilter: filter,
            lpstrFile: PWSTR(buffer.as_mut_ptr()),
            nMaxFile: buffer.len() as u32,
            lpstrDefExt: if save { w!("md") } else { PCWSTR::null() },
            Flags: flags | OFN_NOCHANGEDIR | OFN_HIDEREADONLY,
            ..Default::default()
        };
        let chosen = unsafe {
            if save { GetSaveFileNameW(&mut request) } else { GetOpenFileNameW(&mut request) }
        };
        let end = buffer.iter().position(|&unit| unit == 0)?;
        chosen.as_bool().then(|| PathBuf::from(String::from_utf16_lossy(&buffer[..end])))
    }

    /// Pictures dropped on the window are added to the document; other files are opened.
    fn dropped(&self, drop: HDROP) {
        let paths = clipboard::files(drop);
        unsafe { DragFinish(drop) };
        let (pictures, others): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| insert::is_picture(path));
        if let Some(path) = others.first() {
            if path.is_file() && self.may_discard() {
                self.load(path);
            }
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
            Target::Document(path) if path.is_file() => {
                if self.may_discard() {
                    self.load(&path);
                }
            }
            Target::Document(path) => self.notify(&format!("{} doesn't exist", path.display())),
            Target::Blocked => self.notify("For safety, this kind of link isn't opened"),
        }
    }

    fn save_settings(&self) {
        let mut placement =
            WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let mut settings = self.settings.borrow_mut();
        if unsafe { GetWindowPlacement(self.hwnd, &mut placement) }.is_ok() {
            let RECT { left, top, right, bottom } = placement.rcNormalPosition;
            settings.window = Some([left, top, right - left, bottom - top]);
            settings.maximized = placement.showCmd == SW_SHOWMAXIMIZED.0 as u32;
        }
        if let Some(folder) = &self.config {
            // Losing settings is not worth interrupting anyone for.
            let _ = std::fs::create_dir_all(folder);
            let _ = std::fs::write(folder.join("settings.txt"), settings.serialize());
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
        let selection = self.sci.selection();
        let line = self.sci.line_at(selection.start);
        if key == VK_TAB && !down(VK_CONTROL) && !down(VK_MENU) && self.state_before(line).in_code() {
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
            Typed::Plain => return false,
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
            marks: settings.close_marks && !self.is_special(line),
        }
    }

    fn suggests_emoji(&self, line: usize) -> bool {
        self.settings.borrow().emoji && !self.is_special(line)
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

    fn convert_to_list(&self, list: List) {
        let style = self.settings.borrow().lists;
        self.convert_lines(|lines| blocks::set_list(lines, list, style));
    }

    fn toggle_code_block(&self) {
        let range = self.selected_lines();
        let language = self.settings.borrow().code_language.clone();
        let (text, caret) = blocks::toggle_code_block(&self.sci.text_in(range.clone()), self.eol(), &language);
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
        self.update_status();
    }

    /// Adds a link, or changes the one at the caret.
    fn edit_link(&self) {
        let selection = self.sci.selection();
        // In the preview, a link is only looked for in the paragraph or cell with the caret.
        let line = if self.in_preview() { self.source_of_text() } else { None };
        let line = line.unwrap_or_else(|| self.sci.line_range(self.sci.line_at(selection.start)));
        let found = if line.start <= selection.start && selection.end <= line.end {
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
        if self.in_preview() {
            return self.replace_in_preview(range, &text);
        }
        let end = range.start + text.len();
        self.change(range, &text, end..end);
    }

    /// The folder of the current document. Pictures are found relative to it, so a new
    /// document has to be saved first.
    fn picture_base(&self) -> Option<PathBuf> {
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

    // ---- Find and replace

    fn show_find(&self, replace: bool) {
        if self.view() == View::Preview {
            self.set_view(View::Split);
        }
        let selection = self.sci.selection();
        let selected = self.sci.text_in(selection.start..selection.end.min(selection.start + 200));
        let open = self.find.borrow().dialog;
        if !open.is_invalid() {
            unsafe {
                let _ = SetFocus(Some(open));
            }
            return;
        }
        let mut find = self.find.borrow_mut();
        if !selected.is_empty() && !selected.contains(['\r', '\n']) {
            find.needle = [0; 512];
            for (slot, unit) in find.needle.iter_mut().zip(selected.encode_utf16()) {
                *slot = unit;
            }
        }
        let flags = find.request.Flags & (FR_MATCHCASE | FR_WHOLEWORD);
        // These pointers stay valid: `find` lives inside `App`, which never moves.
        find.request = FINDREPLACEW {
            lStructSize: size_of::<FINDREPLACEW>() as u32,
            hwndOwner: self.hwnd,
            Flags: FR_DOWN | flags,
            lpstrFindWhat: PWSTR(find.needle.as_mut_ptr()),
            wFindWhatLen: size_of_val(&find.needle) as u16,
            lpstrReplaceWith: PWSTR(find.replacement.as_mut_ptr()),
            wReplaceWithLen: size_of_val(&find.replacement) as u16,
            ..Default::default()
        };
        let request: *mut FINDREPLACEW = &mut find.request;
        drop(find);
        let dialog = unsafe { if replace { ReplaceTextW(request) } else { FindTextW(request) } };
        self.find.borrow_mut().dialog = dialog;
    }

    fn find_text(&self) -> (String, String, u32, bool) {
        let find = self.find.borrow();
        let read = |units: &[u16]| {
            let end = units.iter().position(|&unit| unit == 0).unwrap_or(units.len());
            String::from_utf16_lossy(&units[..end])
        };
        let flags = find.request.Flags;
        let mut search = 0;
        if flags.contains(FR_MATCHCASE) {
            search |= SCFIND_MATCHCASE;
        }
        if flags.contains(FR_WHOLEWORD) {
            search |= SCFIND_WHOLEWORD;
        }
        (read(&find.needle), read(&find.replacement), search, flags.contains(FR_DOWN))
    }

    fn find_message(&self, lparam: LPARAM) {
        let flags = unsafe { (*(lparam.0 as *const FINDREPLACEW)).Flags };
        if flags.contains(FR_DIALOGTERM) {
            self.find.borrow_mut().dialog = HWND::default();
            self.focus_document();
        } else if flags.contains(FR_FINDNEXT) {
            self.find_next(flags.contains(FR_DOWN));
        } else if flags.contains(FR_REPLACE) {
            let (needle, replacement, search, _) = self.find_text();
            let selection = self.sci.selection();
            if self.sci.find(&needle, selection.start, selection.end, search) == Some(selection.clone()) {
                let end = selection.start + replacement.len();
                self.change(selection, &replacement, end..end);
            }
            self.find_next(true);
        } else if flags.contains(FR_REPLACEALL) {
            self.replace_all();
        }
    }

    fn find_next(&self, down: bool) {
        let (needle, _, search, _) = self.find_text();
        if needle.is_empty() {
            return self.show_find(false);
        }
        let selection = self.sci.selection();
        let len = self.sci.len();
        let found = if down {
            self.sci.find(&needle, selection.end, len, search).or_else(|| self.sci.find(&needle, 0, len, search))
        } else {
            self.sci.find(&needle, selection.start, 0, search).or_else(|| self.sci.find(&needle, len, 0, search))
        };
        match found {
            Some(range) => {
                self.sci.select(range);
                self.notify("");
            }
            None => self.notify(&format!("“{needle}” was not found")),
        }
    }

    fn replace_all(&self) {
        let (needle, replacement, search, _) = self.find_text();
        if needle.is_empty() {
            return;
        }
        let mut count = 0;
        let mut at = 0;
        self.sci.send(SCI_BEGINUNDOACTION, 0, 0);
        while let Some(range) = self.sci.find(&needle, at, self.sci.len(), search) {
            self.sci.send(SCI_REPLACETARGET, replacement.len(), replacement.as_ptr() as isize);
            at = range.start + replacement.len();
            count += 1;
        }
        self.sci.send(SCI_ENDUNDOACTION, 0, 0);
        self.notify(&format!("Replaced {count}"));
    }

    // ---- Commands

    fn set_view(&self, view: View) {
        if view == View::Editor {
            self.leave_preview();
        }
        self.settings.borrow_mut().view = view;
        self.arrange();
        if self.in_preview() {
            self.show_preview_caret();
        } else {
            self.viewer_leads.set(false);
            self.sync_viewer();
        }
        self.focus_document();
    }

    fn menu_look(&self) -> menu::Look {
        let fonts = self.fonts.borrow();
        let dpi = unsafe { GetDpiForWindow(self.hwnd) } as i32;
        menu::Look { theme: self.theme.get(), text: fonts.text, icons: fonts.icons, small_icons: fonts.small_icons, dpi }
    }

    fn add_headings(&self, menu: &mut Menu) {
        for (level, name) in HEADINGS.iter().enumerate() {
            let shortcut = if level > 0 { format!("\tCtrl+{level}") } else { String::new() };
            let command = cmd::HEADING + level as u16;
            menu.heading(command, &format!("{name}{shortcut}"), level, self.heading.get() == level);
        }
    }

    /// Undo, the clipboard and selecting, for the pane that has the focus.
    fn add_clipboard(&self, menu: &mut Menu, with_undo: bool) -> Result<()> {
        let in_preview = self.in_preview();
        let editing = self.view() != View::Preview || in_preview;
        let in_viewer = unsafe { GetFocus() } == self.viewer.hwnd;
        let can = |message| self.sci.send(message, 0, 0) != 0;
        let selected = if in_viewer { self.viewer.has_selection() } else { !self.sci.selection().is_empty() };
        let can_cut = !self.sci.selection().is_empty() || (self.settings.borrow().copy_line && !in_preview);
        if with_undo {
            menu.item(cmd::UNDO, "Undo\tCtrl+Z", can(SCI_CANUNDO), false);
            menu.item(cmd::REDO, "Redo\tCtrl+Y", can(SCI_CANREDO), false);
            menu.separator();
            menu.item(cmd::CUT, "Cut\tCtrl+X", editing && can_cut, false);
        }
        menu.item(cmd::COPY, "Copy\tCtrl+C", selected || (!in_viewer && can_cut), false);
        if with_undo {
            menu.item(cmd::PASTE, "Paste\tCtrl+V", editing && clipboard::can_paste(), false);
            menu.item(cmd::DELETE, "Delete\tDel", editing && !self.sci.selection().is_empty(), false);
        }
        menu.item(cmd::SELECT_ALL, "Select all\tCtrl+A", true, false);
        Ok(())
    }

    /// Everything that turns whole lines into something else.
    fn add_blocks(&self, menu: &mut Menu, editing: bool) -> Result<()> {
        let mut headings = Menu::new()?;
        self.add_headings(&mut headings);
        menu.submenu("Heading", headings, editing);
        menu.item(cmd::BULLETS, "Bulleted list\tCtrl+Shift+8", editing, false);
        menu.item(cmd::NUMBERS, "Numbered list\tCtrl+Shift+7", editing, false);
        menu.item(cmd::TASKS, "Task list\tCtrl+Shift+T", editing, false);
        menu.item(cmd::QUOTE, "Quote\tCtrl+Shift+9", editing, false);
        let mut alerts = Menu::new()?;
        for (index, (name, _)) in ALERTS.iter().enumerate() {
            alerts.item(cmd::ALERT + index as u16, name, true, false);
        }
        menu.submenu("Alert", alerts, editing);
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
        } else if !in_viewer || self.in_preview() {
            menu.separator();
            self.add_blocks(&mut menu, true)?;
            menu.separator();
            let mut styles = Menu::new()?;
            add_styles(&mut styles, true);
            menu.submenu("Text style", styles, true);
            menu.item(cmd::LINK, "Link…\tCtrl+K", true, false);
            menu.item(cmd::IMAGE, "Picture…\tCtrl+Shift+I", true, false);
        }
        if let Some(command) = menu.show(self.hwnd, point.x, point.y, self.theme.get()) {
            self.command(command);
        }
        Ok(true)
    }

    fn show_menu(&self, which: u16) -> Result<()> {
        let mut menu = Menu::new()?;
        let in_table = self.in_table();
        // Whether text can be changed, whole paragraphs, and lines of the source.
        let editing = self.view() != View::Preview || self.in_preview();
        let paragraphs = editing && !in_table;
        let lines = editing && !self.in_preview();
        match which {
            cmd::FILE_MENU => {
                menu.item(cmd::NEW, "New\tCtrl+N", true, false);
                menu.item(cmd::OPEN, "Open…\tCtrl+O", true, false);
                let mut recent = Menu::new()?;
                let paths = self.settings.borrow().recent.clone();
                for (index, path) in paths.iter().enumerate() {
                    recent.item(cmd::RECENT + index as u16, path, true, false);
                }
                menu.submenu("Recent files", recent, !paths.is_empty());
                menu.separator();
                menu.item(cmd::SAVE, "Save\tCtrl+S", true, false);
                menu.item(cmd::SAVE_AS, "Save as…\tCtrl+Shift+S", true, false);
                menu.separator();
                menu.item(cmd::SETTINGS, "Settings…\tCtrl+,", true, false);
                menu.separator();
                menu.item(cmd::EXIT, "Exit\tAlt+F4", true, false);
            }
            cmd::HEADING_MENU => self.add_headings(&mut menu),
            cmd::EDIT_MENU => {
                self.add_clipboard(&mut menu, true)?;
                menu.separator();
                menu.item(cmd::DUPLICATE, "Duplicate\tCtrl+D", lines, false);
                menu.item(cmd::MOVE_UP, "Move line up\tAlt+Up", lines, false);
                menu.item(cmd::MOVE_DOWN, "Move line down\tAlt+Down", lines, false);
                let mut endings = Menu::new()?;
                let mode = self.sci.send(SCI_GETEOLMODE, 0, 0) as u32;
                endings.item(cmd::EOL_CRLF, "Windows (CRLF)", true, mode == SC_EOL_CRLF);
                endings.item(cmd::EOL_LF, "Linux and macOS (LF)", true, mode == SC_EOL_LF);
                menu.submenu("Line endings", endings, self.view() != View::Preview);
                menu.separator();
                menu.item(cmd::FIND, "Find…\tCtrl+F", true, false);
                menu.item(cmd::FIND_NEXT, "Find next\tF3", true, false);
                menu.item(cmd::FIND_PREVIOUS, "Find previous\tShift+F3", true, false);
                menu.item(cmd::REPLACE, "Replace…\tCtrl+H", true, false);
            }
            cmd::INSERT_MENU => {
                self.add_blocks(&mut menu, paragraphs)?;
                menu.separator();
                add_styles(&mut menu, editing);
                menu.separator();
                menu.item(cmd::LINK, "Link…\tCtrl+K", editing, false);
                menu.item(cmd::IMAGE, "Picture…\tCtrl+Shift+I", editing, false);
                menu.item(cmd::TABLE, "Table", editing, false);
                menu.item(cmd::RULE, "Horizontal line", paragraphs, false);
                menu.item(cmd::FOOTNOTE, "Footnote", paragraphs, false);
            }
            _ => {
                let settings = self.settings.borrow().clone();
                let view = settings.view;
                menu.item(cmd::VIEW_EDITOR, "Editor only\tCtrl+Shift+1", true, view == View::Editor);
                menu.item(cmd::VIEW_SPLIT, "Editor and preview\tCtrl+Shift+2", true, view == View::Split);
                menu.item(cmd::VIEW_PREVIEW, "Preview only\tCtrl+Shift+3", true, view == View::Preview);
                menu.separator();
                menu.item(cmd::WRAP, "Wrap long lines\tAlt+Z", true, settings.wrap);
                menu.item(cmd::LINE_NUMBERS, "Line numbers", true, settings.line_numbers);
                menu.separator();
                menu.item(cmd::ZOOM_IN, "Zoom in\tCtrl++", true, false);
                menu.item(cmd::ZOOM_OUT, "Zoom out\tCtrl+-", true, false);
                menu.item(cmd::ZOOM_RESET, "Normal size\tCtrl+0", true, false);
                menu.separator();
                let theme = settings.theme;
                menu.item(cmd::THEME_SYSTEM, "Match Windows theme", true, theme == ThemeChoice::System);
                menu.item(cmd::THEME_LIGHT, "Light", true, theme == ThemeChoice::Light);
                menu.item(cmd::THEME_DARK, "Dark", true, theme == ThemeChoice::Dark);
            }
        }
        let buttons = self.buttons.borrow();
        let area = buttons.iter().find(|button| button.command == which).map(|button| button.area);
        drop(buttons);
        let area = area.unwrap_or_default();
        let mut point = POINT { x: area.left, y: area.bottom + self.scale(2) };
        unsafe {
            let _ = ClientToScreen(self.hwnd, &mut point);
        }
        if let Some(command) = menu.show(self.hwnd, point.x, point.y, self.theme.get()) {
            self.command(command);
        }
        Ok(())
    }

    fn command(&self, command: u16) {
        let in_viewer = unsafe { GetFocus() } == self.viewer.hwnd;
        let send = |message| {
            self.sci.send(message, 0, 0);
        };
        if self.preview_command(command) {
            return;
        }
        match command {
            cmd::FILE_MENU | cmd::EDIT_MENU | cmd::INSERT_MENU | cmd::VIEW_MENU | cmd::HEADING_MENU => {
                let _ = self.show_menu(command);
            }
            cmd::NEW => {
                if self.may_discard() {
                    self.show_text("", Encoding::Utf8, None);
                    self.focus_document();
                }
            }
            cmd::OPEN => self.open(),
            cmd::SAVE => {
                self.save();
            }
            cmd::SAVE_AS => {
                self.save_as();
            }
            cmd::SETTINGS => self.show_settings(),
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
            cmd::VIEW_EDITOR => self.set_view(View::Editor),
            cmd::VIEW_SPLIT => self.set_view(View::Split),
            cmd::VIEW_PREVIEW => self.set_view(View::Preview),
            cmd::WRAP | cmd::LINE_NUMBERS => {
                {
                    let mut settings = self.settings.borrow_mut();
                    if command == cmd::WRAP {
                        settings.wrap = !settings.wrap;
                    } else {
                        settings.line_numbers = !settings.line_numbers;
                    }
                }
                self.apply_editor_options();
            }
            cmd::ZOOM_IN => self.zoom(Some(1)),
            cmd::ZOOM_OUT => self.zoom(Some(-1)),
            cmd::ZOOM_RESET => self.zoom(None),
            cmd::THEME_SYSTEM | cmd::THEME_LIGHT | cmd::THEME_DARK => {
                self.settings.borrow_mut().theme = match command {
                    cmd::THEME_LIGHT => ThemeChoice::Light,
                    cmd::THEME_DARK => ThemeChoice::Dark,
                    _ => ThemeChoice::System,
                };
                self.apply_look();
                self.sync_viewer();
            }
            cmd::RECENT.. => {
                let path = self.settings.borrow().recent.get((command - cmd::RECENT) as usize).cloned();
                if let Some(path) = path.map(PathBuf::from) {
                    if !path.is_file() {
                        self.notify(&format!("{} doesn't exist any more", path.display()));
                    } else if self.may_discard() {
                        self.load(&path);
                    }
                }
            }
            // The rest change the text, which must not happen while it is hidden.
            _ if self.view() == View::Preview => {}
            cmd::UNDO => send(SCI_UNDO),
            cmd::REDO => send(SCI_REDO),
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
            cmd::TABLE => self.insert_block(&blocks::new_table(self.eol()), blocks::TABLE_TITLE),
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
                let (_, label) = ALERTS[(alert - cmd::ALERT) as usize];
                self.convert_lines(|lines| blocks::set_alert(lines, label, self.eol()));
            }
            _ => {}
        }
    }

    // ---- Messages

    fn notified(&self, notification: &Notification) {
        match notification.header.code {
            SCN_STYLENEEDED => self.sci.style_to(notification.position as usize),
            SCN_FOCUSIN => self.leave_preview(),
            SCN_MODIFIED => {
                self.viewer_leads.set(self.in_preview());
                self.text_changed();
                if notification.lines_added != 0 {
                    self.size_margins();
                }
            }
            SCN_CHARADDED | SCN_AUTOCCHARDELETED => self.suggest_emoji(),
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
                if notification.updated as u32 & SC_UPDATE_V_SCROLL != 0 {
                    let first = self.sci.send(SCI_GETFIRSTVISIBLELINE, 0, 0);
                    if self.followed_to.replace(-1) != first {
                        self.viewer_leads.set(false);
                        self.sync_viewer();
                    }
                }
            }
            SCN_ZOOM => {
                // Ctrl+wheel over the editor: apply the same size to the preview.
                let zoom = self.sci.send(SCI_GETZOOM, 0, 0) as i32;
                if zoom != self.settings.borrow().zoom {
                    let change = zoom - self.settings.borrow().zoom;
                    self.zoom(Some(change));
                }
            }
            SCN_PAINTED if self.editor_painted.get().is_none() => {
                self.editor_painted.set(Some(process_age_ms()));
            }
            _ => {}
        }
    }

    fn button_at(&self, x: i32, y: i32) -> Option<u16> {
        let inside = |area: &RECT| x >= area.left && x < area.right && y >= area.top && y < area.bottom;
        self.buttons.borrow().iter().find(|button| inside(&button.area)).map(|button| button.command)
    }

    fn on_splitter(&self, x: i32, y: i32) -> bool {
        let left = self.splitter_x();
        self.view() == View::Split
            && (left..left + self.scale(SPLITTER)).contains(&x)
            && y >= self.scale(BAR)
            && y < self.client().bottom - self.scale(STATUS)
    }

    fn set_hot(&self, command: Option<u16>) {
        if self.hot.replace(command) != command {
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
            WM_SIZE if wparam.0 as u32 != SIZE_MINIMIZED => self.arrange(),
            WM_GETMINMAXINFO => unsafe {
                let info = &mut *(lparam.0 as *mut MINMAXINFO);
                info.ptMinTrackSize = POINT { x: self.scale(420), y: self.scale(260) };
            },
            WM_DPICHANGED => {
                let old = self.fonts.replace(create_fonts((wparam.0 & 0xFFFF) as i32));
                unsafe {
                    let _ = DeleteObject(old.text.into());
                    let _ = DeleteObject(old.icons.into());
                    let _ = DeleteObject(old.small_icons.into());
                    let area = *(lparam.0 as *const RECT);
                    let (width, height) = (area.right - area.left, area.bottom - area.top);
                    let _ = SetWindowPos(
                        self.hwnd, None, area.left, area.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
                self.size_margins();
            }
            WM_SETFOCUS => self.focus_document(),
            WM_ACTIVATE if wparam.0 & 0xFFFF != 0 => unsafe {
                // Asking a question from here would interfere with activation.
                let _ = PostMessageW(Some(self.hwnd), WM_CHECK_FILE, WPARAM(0), LPARAM(0));
                return None;
            },
            WM_CONTEXTMENU => {
                if !self.show_context_menu(HWND(wparam.0 as _), lparam).unwrap_or(false) {
                    return None;
                }
            }
            WM_CHECK_FILE => self.check_file(),
            WM_NOTIFY => unsafe {
                if (*(lparam.0 as *const NMHDR)).hwndFrom == self.sci.hwnd {
                    self.notified(&*(lparam.0 as *const Notification));
                }
            },
            WM_COMMAND if lparam.0 == 0 => self.command((wparam.0 & 0xFFFF) as u16),
            WM_MOUSEMOVE => {
                let (x, y) = point();
                if self.dragging_splitter.get() {
                    let width = self.client().right.max(1);
                    self.settings.borrow_mut().split = (x as f32 / width as f32).clamp(0.1, 0.9);
                    self.arrange();
                } else {
                    self.set_hot(self.button_at(x, y));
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
            WM_MOUSELEAVE => self.set_hot(None),
            WM_LBUTTONDOWN => {
                let (x, y) = point();
                if self.on_splitter(x, y) {
                    self.dragging_splitter.set(true);
                    unsafe { SetCapture(self.hwnd) };
                } else if let Some(command) = self.button_at(x, y) {
                    self.command(command);
                }
            }
            WM_LBUTTONUP => {
                if self.dragging_splitter.replace(false) {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    self.sync_viewer();
                }
            }
            WM_CAPTURECHANGED => self.dragging_splitter.set(false),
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
                let dark = theme::system_is_dark();
                if self.settings.borrow().theme == ThemeChoice::System && dark != self.theme.get().dark {
                    self.apply_look();
                }
                return None;
            }
            WM_PARSED => self.parsed(*unsafe { Box::from_raw(lparam.0 as *mut Parsed) }),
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
            WM_QUERYENDSESSION => return Some(LRESULT(self.may_discard() as isize)),
            // Windows is shutting down, or an installer wants to update this program. The question
            // about unsaved changes was already asked by the message above.
            WM_ENDSESSION if wparam.0 != 0 => {
                self.save_settings();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            WM_CLOSE => {
                if self.may_discard() {
                    self.save_settings();
                    unsafe {
                        let _ = DestroyWindow(self.hwnd);
                    }
                }
            }
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            other if other == self.find_event => self.find_message(lparam),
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

fn add_styles(menu: &mut Menu, editing: bool) {
    menu.item(cmd::BOLD, "Bold\tCtrl+B", editing, false);
    menu.item(cmd::ITALIC, "Italic\tCtrl+I", editing, false);
    menu.item(cmd::STRIKE, "Strikethrough\tCtrl+Shift+X", editing, false);
    menu.item(cmd::CODE, "Inline code\tCtrl+E", editing, false);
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

fn config_folder() -> Option<PathBuf> {
    match std::env::var_os("MARKDOWN_EDITOR_CONFIG") {
        Some(folder) => Some(folder.into()),
        None => std::env::var_os("APPDATA").map(|folder| Path::new(&folder).join(NAME)),
    }
}

/// If the program ever crashes, unsaved text is written next to the settings.
fn save_text_on_crash() {
    std::panic::set_hook(Box::new(|info| {
        let Some(app) = app() else { return };
        let mut message = format!("Markdown Editor has to close because of an error.\n\n{info}");
        if app.modified()
            && let Some(folder) = &app.config
        {
            let seconds = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs());
            let file = folder.join(format!("recovered-{seconds}.md"));
            let _ = std::fs::create_dir_all(folder);
            let saved = app.sci.with_text(|text| std::fs::write(&file, text));
            if saved.is_ok() {
                message += &format!("\n\nYour text was saved to\n{}", file.display());
            }
        }
        app.ask(&message, MB_ICONERROR);
    }));
}

fn create_fonts(dpi: i32) -> Fonts {
    let font = |name: &str, points: i32| {
        let mut font = LOGFONTW {
            lfHeight: -points * dpi / 72,
            lfQuality: CLEARTYPE_QUALITY,
            lfCharSet: DEFAULT_CHARSET,
            ..Default::default()
        };
        for (slot, unit) in font.lfFaceName.iter_mut().zip(name.encode_utf16().take(31)) {
            *slot = unit;
        }
        unsafe { CreateFontIndirectW(&font) }
    };
    let mut icon_font = "Segoe Fluent Icons";
    let icons = font(icon_font, 11);
    unsafe {
        // Windows 10 has the same icons under an older name.
        let dc = CreateCompatibleDC(None);
        SelectObject(dc, icons.into());
        let mut name = [0u16; 32];
        let len = GetTextFaceW(dc, Some(&mut name)) as usize;
        let _ = DeleteDC(dc);
        if !String::from_utf16_lossy(&name[..len.min(32)]).starts_with("Segoe Fluent Icons") {
            icon_font = "Segoe MDL2 Assets";
        }
        let _ = DeleteObject(icons.into());
    }
    Fonts { text: font("Segoe UI", 9), icons: font(icon_font, 11), small_icons: font(icon_font, 7) }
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
