#![windows_subsystem = "windows"]
//! A fast, native editor for markdown, text and source code on Windows.
mod about;
mod app;
mod bulb;
mod canvas;
mod change_view;
mod clipboard;
mod code_colours;
mod commands;
mod default_app;
mod dialog;
mod file_changes;
mod file_work;
mod files;
mod find_bar;
mod folder;
mod folder_box;
mod git;
mod gloss;
mod go_to;
mod hunt;
mod icons;
mod images;
mod instance;
mod link_box;
mod menu;
mod menu_bar;
mod message;
mod motion;
mod picker;
mod printing;
mod row_list;
mod sci;
mod sci_consts;
mod script_fonts;
mod scroll_bar;
mod settings_window;
mod suggestions;
mod tab_words;
mod table_grid;
mod theme;
mod tip;
mod toolbar;
mod toolbar_buttons;
mod ui_font;
mod unsaved;
mod updates;
mod viewer;
mod welcome;

use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
use windows::core::{HSTRING, w};

fn main() {
    if let Err(error) = app::run() {
        let text = HSTRING::from(format!("Stryk can't start.\n\n{error}"));
        unsafe { MessageBoxW(None, &text, w!("Stryk"), MB_ICONERROR) };
        std::process::exit(1);
    }
}
