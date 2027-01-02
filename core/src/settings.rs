//! User settings, stored as `key=value` lines.
use std::collections::{BTreeMap, HashSet};

use crate::blocks::ListStyle;
use crate::model::Syntax;
use crate::scripts;
use crate::text::Eol;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Editor,
    Split,
    Preview,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    System,
    Light,
    Dark,
}

/// How everything around the text looks: the toolbar, tabs, menus and windows. In the app, this is called the theme.
/// Each one has a light and a dark version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Design {
    /// Every group of buttons is raised and shiny.
    Glossy,
    /// Even surfaces, with every group in a box.
    Matte,
}

impl Design {
    /// With their names in the settings file, where matte has the name that it had at first.
    pub const ALL: [(&str, Design); 2] = [("glossy", Design::Glossy), ("groups", Design::Matte)];
}

/// The colour of what is chosen or turned on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accent {
    Blue,
    Teal,
    Green,
    Gold,
    Orange,
    Rose,
    Purple,
    Graphite,
}

impl Accent {
    /// With their names in the settings file.
    pub const ALL: [(&str, Accent); 8] = [
        ("blue", Accent::Blue),
        ("teal", Accent::Teal),
        ("green", Accent::Green),
        ("gold", Accent::Gold),
        ("orange", Accent::Orange),
        ("rose", Accent::Rose),
        ("purple", Accent::Purple),
        ("graphite", Accent::Graphite),
    ];
}

/// Where the minimap or the explorer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// What the minimap is drawn with: the colours of the text, or a single one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapColour {
    Text,
    Grey,
    Blue,
    Teal,
    Green,
    Orange,
    Red,
    Purple,
}

impl MapColour {
    /// With their names in the settings file.
    pub const ALL: [(&str, MapColour); 8] = [
        ("text", MapColour::Text),
        ("grey", MapColour::Grey),
        ("blue", MapColour::Blue),
        ("teal", MapColour::Teal),
        ("green", MapColour::Green),
        ("orange", MapColour::Orange),
        ("red", MapColour::Red),
        ("purple", MapColour::Purple),
    ];
}

/// What is behind the minimap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapBackground {
    /// A little different from the editor.
    Soft,
    Darker,
    /// That of the editor.
    Same,
}

impl MapBackground {
    /// With their names in the settings file.
    pub const ALL: [(&str, MapBackground); 3] =
        [("soft", MapBackground::Soft), ("darker", MapBackground::Darker), ("same", MapBackground::Same)];
}

/// How the places with what was searched for stand out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoundStyle {
    Outline,
    Solid,
    Underline,
}

impl FoundStyle {
    /// With their names in the settings file.
    pub const ALL: [(&str, FoundStyle); 3] =
        [("outline", FoundStyle::Outline), ("solid", FoundStyle::Solid), ("underline", FoundStyle::Underline)];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// Empty for the program's own choice.
    pub name: String,
    /// In points.
    pub size: i32,
}

impl Font {
    fn default(size: i32) -> Font {
        Font { name: String::new(), size }
    }
}

/// Where somebody was in a file: the line and the place in it of the caret, and the first line on the screen. All count
/// from 0, and the place in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spot {
    pub line: usize,
    pub column: usize,
    pub top: usize,
}

impl std::fmt::Display for Spot {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(out, "{}:{}:{}", self.line, self.column, self.top)
    }
}

impl Spot {
    pub fn read(text: &str) -> Spot {
        let mut numbers = text.split(':').map(|part| part.trim().parse().unwrap_or(0));
        let mut next = || numbers.next().unwrap_or(0);
        Spot { line: next(), column: next(), top: next() }
    }
}

/// How wide the list of files that changed is at first.
pub const CHANGES_WIDTH: i32 = 250;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub view: View,
    pub mode: Mode,
    pub wrap: bool,
    pub line_numbers: bool,
    /// Whether spaces, tabs and line ends can be seen.
    pub spaces: bool,
    /// Whether code has thin lines at its indentation.
    pub indent_lines: bool,
    /// Whether there is a small picture of the text instead of a scroll bar.
    pub minimap: bool,
    /// Without the thin scroll bar beside it.
    pub minimap_width: i32,
    pub minimap_bar: bool,
    pub minimap_side: Side,
    pub minimap_colour: MapColour,
    pub minimap_background: MapBackground,
    pub found_style: FoundStyle,
    /// Whether the toolbar has its second row.
    pub toolbar: bool,
    pub design: Design,
    /// Whether the groups in the second row of the toolbar have their names below them.
    pub group_names: bool,
    /// The names of the buttons that the toolbar doesn't show. Another version can know more of them.
    pub hidden_buttons: Vec<String>,
    /// The colour of each design, in the order of `Design::ALL`. See `accent`.
    pub accents: [Accent; Design::ALL.len()],
    pub coloured_icons: bool,
    /// Points added to the default text size.
    pub zoom: i32,
    /// Width of the editor as a fraction of the window.
    pub split: f32,
    /// Window left, top, width, height.
    pub window: Option<[i32; 4]>,
    pub maximized: bool,
    pub editor_font: Font,
    pub preview_font: Font,
    /// For code in the preview.
    pub code_font: Font,
    /// For menus, buttons and the like. Empty for the usual one.
    pub ui_font: String,
    /// The names of the fonts for other scripts, by the keys in `scripts`.
    pub script_fonts: Vec<(String, String)>,
    /// Spaces per level.
    pub indent: i32,
    /// Line endings for files that have none yet.
    pub new_eol: Eol,
    pub close_brackets: bool,
    pub close_marks: bool,
    /// Suggest emoji after a colon.
    pub emoji: bool,
    /// Copy or cut the whole line when nothing is selected.
    pub copy_line: bool,
    /// Keep the line with the caret in the middle.
    pub typewriter: bool,
    /// Let the text be scrolled until its last line is at the top.
    pub scroll_past_end: bool,
    /// Mark the other places with a word that is selected.
    pub same_word: bool,
    pub syntax: Syntax,
    pub lists: ListStyle,
    /// Number the lines of code in the preview.
    pub code_numbers: bool,
    /// Wrap long lines of code in the preview.
    pub code_wrap: bool,
    /// Spaces per level in code blocks, or 0 for the same as elsewhere.
    pub code_indent: i32,
    /// Written on new code blocks. May be empty.
    pub code_language: String,
    /// Most recent first.
    pub recent: Vec<String>,
    /// The same for the folders of the explorer.
    pub recent_folders: Vec<String>,
    /// What is opened in Windows gets a window of its own, and not the one that was used last.
    pub files_in_new_window: bool,
    pub folders_in_new_window: bool,
    /// Open the files again that were open the last time.
    pub reopen: bool,
    /// Show what changed since the last commit, if there is Git.
    pub git: bool,
    /// Whether words are suggested while something is written.
    pub suggest_words: bool,
    /// Whether those of other tabs are among them.
    pub suggest_from_tabs: bool,
    /// Whether a light bulb shows that something can be done with what is selected.
    pub light_bulb: bool,
    /// The folders with repositories that it may be used in, in small letters.
    pub git_folders: Vec<String>,
    /// Keep text that isn't saved until the next time, and don't ask when the last window is closed.
    pub keep_unsaved: bool,
    /// These files, in their order, and which of them was in front.
    pub open: Vec<String>,
    pub front: usize,
    /// Where they were, in the same order.
    pub spots: Vec<Spot>,
    /// Whether the panel with the last folder was shown.
    pub explorer: bool,
    pub explorer_width: i32,
    /// How high the panel below the text is.
    pub panel_height: i32,
    /// How wide the list of files that changed is.
    pub changes_width: i32,
    /// Whether it goes below the explorer too.
    pub panel_full_width: bool,
    /// Whether the search in all files also looks into what a `.gitignore` leaves out.
    pub search_ignored: bool,
    pub explorer_side: Side,
    /// Open files with one click. Folders always need only one.
    pub explorer_one_click: bool,
    /// Also show what Windows calls hidden, and folders such as `.git`.
    pub explorer_hidden: bool,
    /// Open the last folder again.
    pub explorer_reopen: bool,
    /// Whether the tour for new users wasn't shown yet. Settings that don't say so are of somebody who knows the
    /// program.
    pub tour_waits: bool,
    /// This folder, or nothing, and the folders in it that are open.
    pub folder: String,
    pub folders: Vec<String>,
}

pub const MAX_RECENT: usize = 10;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            view: View::Split,
            mode: Mode::System,
            wrap: true,
            line_numbers: false,
            spaces: false,
            indent_lines: true,
            minimap: true,
            minimap_width: 80,
            minimap_bar: true,
            minimap_side: Side::Right,
            minimap_colour: MapColour::Text,
            minimap_background: MapBackground::Soft,
            found_style: FoundStyle::Outline,
            toolbar: true,
            design: Design::Glossy,
            group_names: false,
            hidden_buttons: Vec::new(),
            accents: [Accent::Blue, Accent::Gold],
            coloured_icons: true,
            zoom: 0,
            split: 0.5,
            window: None,
            maximized: false,
            editor_font: Font::default(11),
            preview_font: Font::default(11),
            code_font: Font::default(10),
            ui_font: String::new(),
            script_fonts: Vec::new(),
            indent: 4,
            new_eol: Eol::CrLf,
            close_brackets: true,
            close_marks: false,
            emoji: true,
            copy_line: false,
            typewriter: false,
            scroll_past_end: true,
            same_word: true,
            syntax: Syntax::default(),
            lists: ListStyle::default(),
            code_numbers: false,
            code_wrap: true,
            code_indent: 0,
            code_language: String::new(),
            recent: Vec::new(),
            recent_folders: Vec::new(),
            files_in_new_window: false,
            folders_in_new_window: true,
            reopen: true,
            keep_unsaved: true,
            git: true,
            suggest_words: true,
            suggest_from_tabs: true,
            light_bulb: true,
            git_folders: Vec::new(),
            open: Vec::new(),
            front: 0,
            spots: Vec::new(),
            explorer: true,
            explorer_width: 240,
            panel_height: 220,
            changes_width: CHANGES_WIDTH,
            panel_full_width: true,
            search_ignored: false,
            explorer_side: Side::Left,
            explorer_one_click: false,
            explorer_hidden: false,
            explorer_reopen: true,
            tour_waits: false,
            folder: String::new(),
            folders: Vec::new(),
        }
    }
}

impl Settings {
    /// The colour of the design in use. Each one keeps its own.
    pub fn accent(&self) -> Accent {
        self.accents[self.design as usize]
    }

    pub fn set_accent(&mut self, accent: Accent) {
        self.accents[self.design as usize] = accent;
    }

    /// Reads settings, ignoring anything missing or invalid.
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut group_names = None;
        for (key, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match (key, value) {
                ("view", "editor") => s.view = View::Editor,
                ("view", "split") => s.view = View::Split,
                ("view", "preview") => s.view = View::Preview,
                ("theme", "system") => s.mode = Mode::System,
                ("theme", "light") => s.mode = Mode::Light,
                ("theme", "dark") => s.mode = Mode::Dark,
                ("wrap", _) => read_bool(value, &mut s.wrap),
                ("line_numbers", _) => read_bool(value, &mut s.line_numbers),
                ("spaces", _) => read_bool(value, &mut s.spaces),
                ("indent_lines", _) => read_bool(value, &mut s.indent_lines),
                ("toolbar", _) => read_bool(value, &mut s.toolbar),
                ("toolbar_style", name) => read_name(name, &Design::ALL, &mut s.design),
                ("group_names", "0" | "1") => group_names = Some(value == "1"),
                ("hidden_buttons", names) => {
                    let names = names.split(',').map(str::trim).filter(|name| !name.is_empty());
                    s.hidden_buttons = names.map(String::from).collect();
                }
                (key, name) if key.ends_with("_accent") => {
                    let design = Design::ALL.iter().position(|design| key.strip_suffix("_accent") == Some(design.0));
                    if let Some(design) = design {
                        read_name(name, &Accent::ALL, &mut s.accents[design]);
                    }
                }
                ("minimap", _) => read_bool(value, &mut s.minimap),
                ("minimap_width", _) => read_number(value, 40, 300, &mut s.minimap_width),
                ("minimap_bar", _) => read_bool(value, &mut s.minimap_bar),
                ("minimap_side", "left") => s.minimap_side = Side::Left,
                ("minimap_side", "right") => s.minimap_side = Side::Right,
                ("minimap_colour", name) => read_name(name, &MapColour::ALL, &mut s.minimap_colour),
                ("minimap_background", name) => read_name(name, &MapBackground::ALL, &mut s.minimap_background),
                ("found_style", name) => read_name(name, &FoundStyle::ALL, &mut s.found_style),
                ("coloured_icons", _) => read_bool(value, &mut s.coloured_icons),
                ("maximized", _) => read_bool(value, &mut s.maximized),
                ("editor_font", _) => s.editor_font.name = value.trim().to_string(),
                ("preview_font", _) => s.preview_font.name = value.trim().to_string(),
                ("code_font", _) => s.code_font.name = value.trim().to_string(),
                ("ui_font", _) => s.ui_font = value.trim().to_string(),
                (key, name) if key.starts_with("font_for_") => {
                    let (key, name) = (&key["font_for_".len()..], name.trim());
                    let is_new = s.script_fonts.iter().all(|(other, _)| other != key);
                    if is_new && !name.is_empty() && scripts::find(key).is_some() {
                        s.script_fonts.push((key.to_string(), name.to_string()));
                    }
                }
                ("editor_size", _) => read_number(value, 6, 72, &mut s.editor_font.size),
                ("preview_size", _) => read_number(value, 6, 72, &mut s.preview_font.size),
                ("code_size", _) => read_number(value, 6, 72, &mut s.code_font.size),
                ("indent", _) => read_number(value, 1, 8, &mut s.indent),
                ("new_eol", "crlf") => s.new_eol = Eol::CrLf,
                ("new_eol", "lf") => s.new_eol = Eol::Lf,
                ("close_brackets", _) => read_bool(value, &mut s.close_brackets),
                ("close_marks", _) => read_bool(value, &mut s.close_marks),
                ("emoji", _) => read_bool(value, &mut s.emoji),
                ("copy_line", _) => read_bool(value, &mut s.copy_line),
                ("typewriter", _) => read_bool(value, &mut s.typewriter),
                ("scroll_past_end", _) => read_bool(value, &mut s.scroll_past_end),
                ("same_word", _) => read_bool(value, &mut s.same_word),
                ("links", _) => read_bool(value, &mut s.syntax.links),
                ("subscript", _) => read_bool(value, &mut s.syntax.subscript),
                ("superscript", _) => read_bool(value, &mut s.syntax.superscript),
                ("highlight", _) => read_bool(value, &mut s.syntax.highlight),
                ("alerts", _) => read_bool(value, &mut s.syntax.alerts),
                ("smart", _) => read_bool(value, &mut s.syntax.smart),
                ("bullet", "-") => s.lists.bullet = '-',
                ("bullet", "*") => s.lists.bullet = '*',
                ("bullet", "+") => s.lists.bullet = '+',
                ("number", ".") => s.lists.number = '.',
                ("number", ")") => s.lists.number = ')',
                ("code_numbers", _) => read_bool(value, &mut s.code_numbers),
                ("code_wrap", _) => read_bool(value, &mut s.code_wrap),
                ("code_indent", _) => read_number(value, 0, 8, &mut s.code_indent),
                ("code_language", name) if !name.contains(|c: char| c.is_whitespace() || c == '`') => {
                    s.code_language = name.to_string();
                }
                ("zoom", _) => read_number(value, -6, 30, &mut s.zoom),
                ("split", _) => {
                    if let Some(split) = value.parse().ok().filter(|split: &f32| split.is_finite()) {
                        s.split = split.clamp(0.1, 0.9);
                    }
                }
                ("window", _) => {
                    let numbers: Vec<i32> = value.split(',').filter_map(|n| n.parse().ok()).collect();
                    let window = <[i32; 4]>::try_from(numbers).ok();
                    s.window = window.filter(|[_, _, width, height]| *width >= 200 && *height >= 150);
                }
                ("files_in_new_window", _) => read_bool(value, &mut s.files_in_new_window),
                ("folders_in_new_window", _) => read_bool(value, &mut s.folders_in_new_window),
                ("reopen", _) => read_bool(value, &mut s.reopen),
                ("git", _) => read_bool(value, &mut s.git),
                ("suggest_words", _) => read_bool(value, &mut s.suggest_words),
                ("suggest_from_tabs", _) => read_bool(value, &mut s.suggest_from_tabs),
                ("light_bulb", _) => read_bool(value, &mut s.light_bulb),
                ("git_folder", _) => s.git_folders.push(value.to_string()),
                ("keep_unsaved", _) => read_bool(value, &mut s.keep_unsaved),
                ("open", _) => s.open.push(value.to_string()),
                ("open_at", _) => s.spots.push(Spot::read(value)),
                ("front", _) => s.front = value.parse().unwrap_or(0),
                ("explorer", _) => read_bool(value, &mut s.explorer),
                ("explorer_width", _) => read_number(value, 140, 2000, &mut s.explorer_width),
                ("changes_width", _) => read_number(value, 120, 2000, &mut s.changes_width),
                ("panel_height", _) => read_number(value, 90, 2000, &mut s.panel_height),
                ("explorer_side", "left") => s.explorer_side = Side::Left,
                ("explorer_side", "right") => s.explorer_side = Side::Right,
                ("panel_full_width", _) => read_bool(value, &mut s.panel_full_width),
                ("search_ignored", _) => read_bool(value, &mut s.search_ignored),
                ("explorer_one_click", _) => read_bool(value, &mut s.explorer_one_click),
                ("explorer_hidden", _) => read_bool(value, &mut s.explorer_hidden),
                ("explorer_reopen", _) => read_bool(value, &mut s.explorer_reopen),
                ("tour_waits", _) => read_bool(value, &mut s.tour_waits),
                ("folder", _) => s.folder = value.to_string(),
                ("folder_open", _) => s.folders.push(value.to_string()),
                ("recent", _) if s.recent.len() < MAX_RECENT => s.recent.push(value.to_string()),
                ("recent_folder", _) if s.recent_folders.len() < MAX_RECENT => s.recent_folders.push(value.to_string()),
                _ => {}
            }
        }
        // Before this was a setting, only matte had names.
        s.group_names = group_names.unwrap_or(s.design == Design::Matte);
        if !s.reopen {
            (s.open, s.front) = (Vec::new(), 0);
        }
        // An older version only knows the files.
        if s.spots.len() != s.open.len() {
            s.spots = vec![Spot::default(); s.open.len()];
        }
        if !s.explorer_reopen {
            (s.folder, s.folders) = (String::new(), Vec::new());
        }
        s
    }

    pub fn serialize(&self) -> String {
        let view = match self.view {
            View::Editor => "editor",
            View::Split => "split",
            View::Preview => "preview",
        };
        let theme = match self.mode {
            Mode::System => "system",
            Mode::Light => "light",
            Mode::Dark => "dark",
        };
        let mut out = format!(
            "view={view}\ntheme={theme}\nwrap={}\nline_numbers={}\nzoom={}\nsplit={}\nmaximized={}\n",
            self.wrap as u8, self.line_numbers as u8, self.zoom, self.split, self.maximized as u8,
        );
        for (key, font) in
            [("editor", &self.editor_font), ("preview", &self.preview_font), ("code", &self.code_font)]
        {
            out += &format!("{key}_font={}\n{key}_size={}\n", font.name, font.size);
        }
        out += &format!("ui_font={}\n", self.ui_font);
        for (key, name) in &self.script_fonts {
            out += &format!("font_for_{key}={name}\n");
        }
        out += &format!(
            "indent={}\nnew_eol={}\nclose_brackets={}\nclose_marks={}\nemoji={}\ncopy_line={}\ntypewriter={}\n",
            self.indent,
            if self.new_eol == Eol::Lf { "lf" } else { "crlf" },
            self.close_brackets as u8,
            self.close_marks as u8,
            self.emoji as u8,
            self.copy_line as u8,
            self.typewriter as u8,
        );
        let syntax = &self.syntax;
        for (key, on) in [
            ("links", syntax.links),
            ("subscript", syntax.subscript),
            ("superscript", syntax.superscript),
            ("highlight", syntax.highlight),
            ("alerts", syntax.alerts),
            ("smart", syntax.smart),
            ("code_numbers", self.code_numbers),
            ("code_wrap", self.code_wrap),
            ("scroll_past_end", self.scroll_past_end),
            ("same_word", self.same_word),
            ("reopen", self.reopen),
            ("keep_unsaved", self.keep_unsaved),
            ("git", self.git),
            ("suggest_words", self.suggest_words),
            ("suggest_from_tabs", self.suggest_from_tabs),
            ("light_bulb", self.light_bulb),
            ("toolbar", self.toolbar),
            ("group_names", self.group_names),
            ("spaces", self.spaces),
            ("indent_lines", self.indent_lines),
            ("minimap", self.minimap),
            ("minimap_bar", self.minimap_bar),
            ("coloured_icons", self.coloured_icons),
            ("files_in_new_window", self.files_in_new_window),
            ("folders_in_new_window", self.folders_in_new_window),
            ("explorer", self.explorer),
            ("panel_full_width", self.panel_full_width),
            ("search_ignored", self.search_ignored),
            ("explorer_one_click", self.explorer_one_click),
            ("explorer_hidden", self.explorer_hidden),
            ("explorer_reopen", self.explorer_reopen),
            ("tour_waits", self.tour_waits),
        ] {
            out += &format!("{key}={}\n", on as u8);
        }
        out += &format!("toolbar_style={}\n", name_of(self.design, &Design::ALL));
        if !self.hidden_buttons.is_empty() {
            out += &format!("hidden_buttons={}\n", self.hidden_buttons.join(","));
        }
        for ((key, _), accent) in Design::ALL.into_iter().zip(self.accents) {
            out += &format!("{key}_accent={}\n", name_of(accent, &Accent::ALL));
        }
        out += &format!(
            "minimap_width={}\nminimap_side={}\nminimap_colour={}\nminimap_background={}\nfound_style={}\n",
            self.minimap_width,
            side_name(self.minimap_side),
            name_of(self.minimap_colour, &MapColour::ALL),
            name_of(self.minimap_background, &MapBackground::ALL),
            name_of(self.found_style, &FoundStyle::ALL),
        );
        let side = side_name(self.explorer_side);
        out += &format!("explorer_width={}\nexplorer_side={side}\n", self.explorer_width);
        out += &format!("panel_height={}\nchanges_width={}\n", self.panel_height, self.changes_width);
        out += &format!(
            "bullet={}\nnumber={}\ncode_indent={}\ncode_language={}\n",
            self.lists.bullet, self.lists.number, self.code_indent, self.code_language,
        );
        if let Some([left, top, width, height]) = self.window {
            out += &format!("window={left},{top},{width},{height}\n");
        }
        for path in &self.recent {
            out += &format!("recent={path}\n");
        }
        for path in &self.git_folders {
            out += &format!("git_folder={path}\n");
        }
        for path in &self.recent_folders {
            out += &format!("recent_folder={path}\n");
        }
        // Without this, nobody expects their names to be kept.
        if self.reopen {
            for path in &self.open {
                out += &format!("open={path}\n");
            }
            for spot in &self.spots {
                out += &format!("open_at={spot}\n");
            }
            out += &format!("front={}\n", self.front);
        }
        if self.explorer_reopen && !self.folder.is_empty() {
            out += &format!("folder={}\n", self.folder);
            for path in &self.folders {
                out += &format!("folder_open={path}\n");
            }
        }
        out
    }

    /// What to save if other windows have saved their settings meanwhile, which are in `saved`. Only what is different
    /// from `before`, when this window read or saved its own, counts more than theirs.
    pub fn merged(&self, before: &Settings, saved: &Settings) -> Settings {
        let mut all = self.merged_by_key(before, saved);
        put_together(&mut all.recent, &self.recent, &before.recent, &saved.recent);
        put_together(&mut all.recent_folders, &self.recent_folders, &before.recent_folders, &saved.recent_folders);
        // Each button by itself: another window can have hidden others.
        let (own, before) = (&self.hidden_buttons, &before.hidden_buttons);
        all.hidden_buttons = saved.hidden_buttons.clone();
        all.hidden_buttons.retain(|name| own.contains(name) || !before.contains(name));
        let new = own.iter().filter(|name| !before.contains(name) && !saved.hidden_buttons.contains(name));
        all.hidden_buttons.extend(new.cloned());
        all
    }

    fn merged_by_key(&self, before: &Settings, saved: &Settings) -> Settings {
        let [own, before, saved] = [self, before, saved].map(|settings| by_key(&settings.serialize()));
        let mut text = String::new();
        for key in own.keys().chain(saved.keys().filter(|key| !own.contains_key(*key))) {
            let from = if own.get(key) == before.get(key) { &saved } else { &own };
            text.extend(from.get(key).into_iter().flatten().map(|line| format!("{line}\n")));
        }
        Settings::parse(&text)
    }

    pub fn add_recent(&mut self, path: &str) {
        put_first(&mut self.recent, path);
    }

    /// After files or folders got another name: there may have been one with that name before.
    pub fn remove_doubles(&mut self) {
        keep_first(&mut self.recent);
        keep_first(&mut self.recent_folders);
    }

    pub fn add_recent_folder(&mut self, path: &str) {
        put_first(&mut self.recent_folders, path);
    }
}

/// Of paths that are the same, the first one stays.
fn keep_first(recent: &mut Vec<String>) {
    let mut seen = HashSet::new();
    recent.retain(|path| seen.insert(path.to_lowercase()));
}

fn put_first(recent: &mut Vec<String>, path: &str) {
    recent.retain(|other| other.to_lowercase() != path.to_lowercase());
    recent.insert(0, path.to_string());
    recent.truncate(MAX_RECENT);
}

/// The most recent paths if two windows have opened some since `before`.
fn put_together(all: &mut Vec<String>, own: &[String], before: &[String], saved: &[String]) {
    if own != before && saved != before && !own.is_empty() {
        *all = saved.to_vec();
        for path in own[..opened_since(own, before)].iter().rev() {
            put_first(all, path);
        }
    }
}

/// How many of the first paths were opened since `before`: the others are in the same order there.
fn opened_since(own: &[String], before: &[String]) -> usize {
    let mut others = before.iter().rev();
    own.iter().rposition(|path| !others.any(|other| other == path)).map_or(0, |last| last + 1)
}

/// The lines of saved settings. Some keys have several.
fn by_key(text: &str) -> BTreeMap<String, Vec<String>> {
    let mut lines = BTreeMap::<String, Vec<String>>::new();
    for line in text.lines() {
        let key = line.split('=').next().unwrap_or_default();
        lines.entry(key.to_string()).or_default().push(line.to_string());
    }
    lines
}

fn read_number(value: &str, least: i32, most: i32, target: &mut i32) {
    if let Ok(number) = value.parse::<i32>() {
        *target = number.clamp(least, most);
    }
}

fn read_name<T: Copy>(name: &str, all: &[(&str, T)], target: &mut T) {
    if let Some((_, value)) = all.iter().find(|(other, _)| *other == name) {
        *target = *value;
    }
}

fn name_of<'a, T: PartialEq>(value: T, all: &[(&'a str, T)]) -> &'a str {
    all.iter().find(|(_, other)| *other == value).map_or("", |(name, _)| name)
}

fn side_name(side: Side) -> &'static str {
    if side == Side::Left { "left" } else { "right" }
}

fn read_bool(value: &str, target: &mut bool) {
    match value {
        "1" => *target = true,
        "0" => *target = false,
        _ => {}
    }
}
