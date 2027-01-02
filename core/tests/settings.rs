use mdcore::blocks::ListStyle;
use mdcore::model::Syntax;
use mdcore::settings::*;
use mdcore::text::Eol;

#[test]
fn settings_round_trip() {
    let s = Settings {
        view: View::Preview,
        mode: Mode::Dark,
        wrap: false,
        line_numbers: true,
        zoom: -2,
        split: 0.25,
        window: Some([-10, 20, 800, 600]),
        maximized: true,
        editor_font: Font { name: "Fira Code = é".into(), size: 14 },
        preview_font: Font { name: "Georgia".into(), size: 13 },
        code_font: Font { name: String::new(), size: 9 },
        ui_font: "Trebuchet MS".into(),
        indent: 2,
        new_eol: Eol::Lf,
        close_brackets: false,
        close_marks: true,
        emoji: false,
        copy_line: true,
        typewriter: true,
        scroll_past_end: false,
        same_word: false,
        syntax: Syntax { links: false, subscript: true, superscript: true, highlight: true, alerts: false, smart: true },
        lists: ListStyle { bullet: '+', number: ')' },
        code_numbers: true,
        code_wrap: false,
        script_fonts: vec![("tamil".into(), "Nirmala UI".into()), ("sinhala".into(), "Iskoola Pota".into())],
        toolbar: false,
        spaces: true,
        indent_lines: false,
        minimap: false,
        minimap_width: 120,
        minimap_bar: false,
        minimap_side: Side::Left,
        minimap_colour: MapColour::Teal,
        minimap_background: MapBackground::Darker,
        found_style: FoundStyle::Underline,
        design: Design::Matte,
        hidden_buttons: vec!["cut".into(), "from_later".into()],
        accents: [Accent::Rose, Accent::Teal],
        group_names: false,
        coloured_icons: false,
        code_indent: 2,
        code_language: "c++".into(),
        recent: vec![r"C:\a=b\é.md".into(), "D:/x.md".into()],
        recent_folders: vec![r"C:\a=b\é".into(), "D:/x".into()],
        files_in_new_window: true,
        folders_in_new_window: false,
        reopen: true,
        keep_unsaved: false,
        git: false,
        suggest_words: false,
        suggest_from_tabs: false,
        light_bulb: false,
        git_folders: vec![r"d:\a=b".into(), "d:/x".into()],
        open: vec!["D:/x.md".into(), r"C:\a=b\é.md".into()],
        front: 1,
        spots: vec![Spot { line: 4, column: 12, top: 2 }, Spot::default()],
        explorer: false,
        explorer_width: 300,
        panel_height: 180,
        changes_width: 333,
        panel_full_width: false,
        search_ignored: true,
        explorer_side: Side::Right,
        explorer_one_click: true,
        explorer_hidden: true,
        explorer_reopen: true,
        tour_waits: true,
        folder: r"D:\a=b\é".into(),
        folders: vec![r"D:\a=b\é\src".into(), r"D:\a=b\é\src\app".into()],
    };
    assert_eq!(Settings::parse(&s.serialize()), s);
}

#[test]
fn buttons_that_are_shown_again_are_not_hidden_by_another_window() {
    let hidden = |names: &str| Settings::parse(&format!("hidden_buttons={names}"));
    assert_eq!(hidden(" cut ,,copy").hidden_buttons, ["cut", "copy"]);
    assert!(!Settings::default().serialize().contains("hidden_buttons"));
    let (before, own) = (hidden("cut"), Settings::default());
    assert!(own.merged(&before, &before).hidden_buttons.is_empty());
    assert_eq!(before.merged(&before, &hidden("cut,copy")).hidden_buttons, ["cut", "copy"]);
    // Two windows that both hide something, and show something else again.
    let own = hidden("paste,find");
    assert_eq!(own.merged(&hidden("cut,paste"), &hidden("cut,paste,save")).hidden_buttons, ["paste", "save", "find"]);
    assert_eq!(own.merged(&hidden(""), &hidden("find")).hidden_buttons, ["find", "paste"]);
}

#[test]
fn bad_values_keep_their_defaults() {
    let s = Settings::parse("view=sideways\nzoom=lots\nsplit=NaN\nwindow=1,2,3\nnonsense\nwrap=0\n");
    assert_eq!(s, Settings { wrap: false, ..Settings::default() });
}

#[test]
fn out_of_range_values_are_limited() {
    let s = Settings::parse("split=7\nzoom=5000\nwindow=0,0,1,1");
    assert_eq!((s.split, s.zoom, s.window), (0.9, 30, None));
    let s = Settings::parse("editor_size=1\npreview_size=900\nindent=0\ncode_size=x\nnew_eol=cr");
    assert_eq!((s.editor_font.size, s.preview_font.size, s.indent), (6, 72, 1));
    assert_eq!((s.code_font.size, s.new_eol), (10, Eol::CrLf));
    let s = Settings::parse("bullet=x\nnumber=\ncode_indent=99\ncode_language=a `b`");
    assert_eq!((s.lists, s.code_indent, s.code_language.as_str()), (ListStyle::default(), 8, ""));
}

#[test]
fn only_known_colours_are_read() {
    assert_eq!(Settings::parse("glossy_accent=pink").accents, [Accent::Blue, Accent::Gold]);
    for (name, accent) in Accent::ALL {
        let s = Settings::parse(&format!("glossy_accent={name}"));
        assert_eq!(s.accents, [accent, Accent::Gold]);
        assert!(s.serialize().contains(&format!("glossy_accent={name}\n")));
    }
}

#[test]
fn each_design_keeps_its_own_colour() {
    let mut s = Settings::default();
    assert_eq!(s.accent(), Accent::Blue);
    s.set_accent(Accent::Green);
    s.design = Design::Matte;
    assert_eq!(s.accent(), Accent::Gold);
    s.set_accent(Accent::Purple);
    s = Settings::parse(&s.serialize());
    assert_eq!((s.accent(), s.accents), (Accent::Purple, [Accent::Green, Accent::Purple]));
}

#[test]
fn the_colours_are_in_the_order_of_the_designs() {
    for (index, (_, design)) in Design::ALL.into_iter().enumerate() {
        let mut s = Settings { design, ..Settings::default() };
        s.set_accent(Accent::Rose);
        assert_eq!(s.accents[index], Accent::Rose);
    }
}

#[test]
fn the_toolbar_looks_the_same_after_an_update() {
    // Older versions had names only in the one that is called matte now.
    let look = |text: &str| {
        let s = Settings::parse(text);
        (s.design, s.group_names)
    };
    assert_eq!(look(""), (Design::Glossy, false));
    assert_eq!(look("toolbar_style=glossy"), (Design::Glossy, false));
    assert_eq!(look("toolbar_style=groups"), (Design::Matte, true));
    // What is chosen since then counts, in any order.
    assert_eq!(look("toolbar_style=groups\ngroup_names=0"), (Design::Matte, false));
    assert_eq!(look("group_names=1\ntoolbar_style=glossy"), (Design::Glossy, true));
    assert_eq!(look("group_names=x\ntoolbar_style=groups"), (Design::Matte, true));
    for group_names in [true, false] {
        for (_, design) in Design::ALL {
            let s = Settings { design, group_names, ..Settings::default() };
            assert_eq!(Settings::parse(&s.serialize()), s);
        }
    }
}

#[test]
fn what_is_found_can_look_different() {
    assert_eq!(Settings::default().found_style, FoundStyle::Outline);
    assert_eq!(Settings::parse("found_style=x").found_style, FoundStyle::Outline);
    for (name, style) in FoundStyle::ALL {
        let s = Settings::parse(&format!("found_style={name}"));
        assert_eq!(s.found_style, style);
        assert!(s.serialize().contains(&format!("found_style={name}\n")));
    }
}

#[test]
fn the_minimap_has_limits() {
    let s = Settings::parse("minimap_width=5\nminimap_side=top\nminimap_colour=pink");
    assert_eq!((s.minimap_width, s.minimap_side, s.minimap_colour), (40, Side::Right, MapColour::Text));
    assert_eq!(Settings::parse("minimap_background=x").minimap_background, MapBackground::Soft);
    for (name, background) in MapBackground::ALL {
        let s = Settings::parse(&format!("minimap_background={name}"));
        assert_eq!(s.minimap_background, background);
        assert!(s.serialize().contains(&format!("minimap_background={name}\n")));
    }
    assert_eq!(Settings::parse("minimap_width=9999").minimap_width, 300);
    for (name, colour) in MapColour::ALL {
        let s = Settings::parse(&format!("minimap_colour={name}"));
        assert_eq!(s.minimap_colour, colour);
        assert!(s.serialize().contains(&format!("minimap_colour={name}\n")));
    }
}

#[test]
fn the_explorer_has_limits() {
    let s = Settings::parse("explorer_width=5\nexplorer_side=top\nexplorer_one_click=2");
    assert_eq!((s.explorer_width, s.explorer_side, s.explorer_one_click), (140, Side::Left, false));
    assert_eq!(Settings::parse("explorer_width=99999").explorer_width, 2000);
    assert_eq!(Settings::parse("panel_height=1").panel_height, 90);
    assert_eq!(Settings::parse("changes_width=1").changes_width, 120);
}

#[test]
fn without_opening_the_last_folder_it_is_not_kept() {
    let folders = vec!["D:/secret/plans".into()];
    let s = Settings { explorer_reopen: false, folder: "D:/secret".into(), folders, ..Settings::default() };
    assert!(!s.serialize().contains("secret"));
    let s = Settings::parse("folder=D:/a\nfolder_open=D:/a/b\nexplorer_reopen=0");
    assert_eq!((s.folder.as_str(), s.folders.len()), ("", 0));
}

#[test]
fn the_folder_of_another_window_stays() {
    let before = Settings { folder: "D:/a".into(), folders: vec!["D:/a/b".into()], ..Settings::default() };
    let theirs = Settings { folder: "D:/c".into(), folders: vec!["D:/c/d".into()], ..before.clone() };
    // This window had no folder of its own.
    let all = before.merged(&before, &theirs);
    assert_eq!((&all.folder, &all.folders), (&theirs.folder, &theirs.folders));
    // This one closed it.
    let closed = Settings { folder: String::new(), folders: Vec::new(), ..before.clone() };
    let all = closed.merged(&before, &before);
    assert_eq!((all.folder.as_str(), all.folders.len()), ("", 0));
}

#[test]
fn recent_files_are_unique_ignoring_case_and_capped() {
    let mut s = Settings::default();
    for i in 0..12 {
        s.add_recent(&format!("{i}.md"));
    }
    s.add_recent("5.MD");
    assert_eq!(s.recent.len(), MAX_RECENT);
    assert_eq!(s.recent[0], "5.MD");
    assert_eq!(s.recent.iter().filter(|r| r.eq_ignore_ascii_case("5.md")).count(), 1);
}

#[test]
fn recent_folders_are_kept_apart_from_files() {
    let mut s = Settings::default();
    s.add_recent("a.md");
    for i in 0..12 {
        s.add_recent_folder(&format!("D:/{i}"));
    }
    s.add_recent_folder("d:/5");
    assert_eq!((s.recent.len(), s.recent_folders.len()), (1, MAX_RECENT));
    assert_eq!(s.recent_folders[..2], ["d:/5", "D:/11"]);
    // They stay when the folder is closed, or isn't opened again at the start.
    let kept = Settings { explorer_reopen: false, folder: String::new(), ..s.clone() };
    assert_eq!(Settings::parse(&kept.serialize()).recent_folders, s.recent_folders);
}

#[test]
fn recent_folders_of_two_windows_are_put_together() {
    let with = |folders: &[&str]| Settings {
        recent_folders: folders.iter().map(|folder| folder.to_string()).collect(),
        ..Settings::default()
    };
    let (before, own, theirs) = (with(&["a"]), with(&["c", "a"]), with(&["d", "a"]));
    assert_eq!(own.merged(&before, &theirs).recent_folders, ["c", "d", "a"]);
    assert_eq!(before.merged(&before, &theirs).recent_folders, ["d", "a"]);
    // One that was in the list already, and was opened again here.
    let (before, own, theirs) = (with(&["a", "b"]), with(&["b", "a"]), with(&["d", "a", "b"]));
    assert_eq!(own.merged(&before, &theirs).recent_folders, ["b", "d", "a"]);
    assert_eq!(theirs.merged(&before, &own).recent_folders, ["d", "b", "a"]);
    // It isn't lost when the list is full.
    let before = with(&["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"]);
    let (mut own, mut theirs) = (before.clone(), before.clone());
    own.add_recent_folder("9");
    theirs.add_recent_folder("new");
    assert_eq!(own.merged(&before, &theirs).recent_folders[..3], ["9", "new", "0"]);
}

#[test]
fn a_new_name_is_not_twice_in_the_list() {
    let recent_folders = vec!["D:/New".into(), "a".into(), "d:/new".into()];
    let mut settings = Settings { recent_folders, ..Settings::default() };
    settings.remove_doubles();
    assert_eq!(settings.recent_folders, ["D:/New", "a"]);
}

#[test]
fn only_known_scripts_have_a_font() {
    let text = "font_for_tamil= Latha \nfont_for_klingon=X\nfont_for_thai=\nfont_for_tamil=Other\n";
    assert_eq!(Settings::parse(text).script_fonts, [("tamil".to_string(), "Latha".to_string())]);
}

#[test]
fn without_reopening_no_open_files_are_kept() {
    let s = Settings { reopen: false, open: vec!["D:/secret.md".into()], front: 1, ..Settings::default() };
    assert!(!s.serialize().contains("secret"));
    assert_eq!(Settings::parse("open=a.md\nreopen=0\n").open, Vec::<String>::new());
}

#[test]
fn files_open_again_where_they_were() {
    // Nobody has to switch it on.
    let s = Settings::parse("open=a.md\nopen=b.md\nopen_at=7:3:5\nopen_at=x\n");
    assert_eq!((s.reopen, s.open.len()), (true, 2));
    assert_eq!(s.spots, [Spot { line: 7, column: 3, top: 5 }, Spot::default()]);
    // An older version wrote only the files, or left the places of others.
    assert_eq!(Settings::parse("open=a.md\nopen=b.md\nopen_at=7:3:5\n").spots, [Spot::default(); 2]);
}

#[test]
fn what_another_window_saved_stays() {
    let before = Settings { mode: Mode::Light, split: 0.5, recent: vec!["a".into()], ..Settings::default() };
    let (open, spots) = (vec!["b".into()], vec![Spot::default()]);
    let theirs = Settings { mode: Mode::Dark, reopen: true, open, spots, ..before.clone() };
    let own = Settings { split: 0.3, recent: vec!["c".into(), "a".into()], ..before.clone() };
    let all = own.merged(&before, &theirs);
    assert_eq!((all.mode, all.split, all.reopen), (Mode::Dark, 0.3, true));
    assert_eq!((&all.recent, &all.open), (&own.recent, &theirs.open));
    // What was turned off here doesn't come back.
    let off = Settings { reopen: false, ..theirs.clone() };
    assert!(!off.merged(&theirs, &theirs).reopen);
    assert_eq!(own.merged(&before, &before), own);
    // Both opened a file.
    let theirs = Settings { recent: vec!["d".into(), "a".into()], ..before.clone() };
    assert_eq!(own.merged(&before, &theirs).recent, ["c", "d", "a"]);
    let cleared = Settings { recent: Vec::new(), ..before.clone() };
    assert!(cleared.merged(&before, &theirs).recent.is_empty());
}

#[test]
fn the_tour_only_waits_where_it_was_said() {
    // Whoever has settings from an older version knows the program.
    assert!(!Settings::parse("theme=dark").tour_waits && !Settings::default().tour_waits);
    let waiting = Settings { tour_waits: true, ..Settings::default() };
    assert!(Settings::parse(&waiting.serialize()).tour_waits);
    // It was shown in one window; another one that is open since before doesn't bring it back.
    let shown = Settings { tour_waits: false, ..waiting.clone() };
    assert!(!waiting.merged(&waiting, &shown).tour_waits);
    assert!(!shown.merged(&waiting, &waiting).tour_waits);
}
