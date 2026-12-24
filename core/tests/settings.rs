use mdcore::settings::*;

#[test]
fn settings_round_trip() {
    let s = Settings {
        view: View::Preview,
        theme: Theme::Dark,
        wrap: false,
        line_numbers: true,
        zoom: -2,
        split: 0.25,
        window: Some([-10, 20, 800, 600]),
        maximized: true,
        recent: vec![r"C:\a=b\é.md".into(), "D:/x.md".into()],
    };
    assert_eq!(Settings::parse(&s.serialize()), s);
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
