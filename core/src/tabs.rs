//! The row of tabs: how wide they are, which are in sight, their order and their names.
use std::ops::Range;

/// The tab to go to when `closed` of `count` tabs is closed while `active` is in use, counted without the closed one.
/// `None` after the last one.
pub fn after_closing(active: usize, closed: usize, count: usize) -> Option<usize> {
    if count < 2 {
        return None;
    }
    let next = if closed < active { active - 1 } else { active };
    Some(next.min(count - 2))
}

/// The next tab, or the previous one. After the last one comes the first.
pub fn neighbour(active: usize, count: usize, forward: bool) -> usize {
    if forward { (active + 1) % count } else { (active + count - 1) % count }
}

/// Where the tab `index` is after the one at `from` was moved to `to`.
pub fn after_moving(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

/// How wide each tab is. `wanted` are the widths that fit their names. If there isn't enough room, the widest get
/// narrower first, but none below `least`.
pub fn widths(wanted: &[i32], room: i32, least: i32) -> Vec<i32> {
    let wanted: Vec<i32> = wanted.iter().map(|width| (*width).max(least)).collect();
    let mut order: Vec<usize> = (0..wanted.len()).collect();
    order.sort_by_key(|index| wanted[*index]);
    let (mut left, mut most, mut extra) = (room, i32::MAX, 0);
    for (done, index) in order.iter().enumerate() {
        let share = (wanted.len() - done) as i32;
        if wanted[*index] > left / share {
            // This one and all that are wider share what is left.
            most = left / share;
            extra = left % share;
            break;
        }
        left -= wanted[*index];
    }
    if most < least {
        (most, extra) = (least, 0);
    }
    let narrower = |width: i32| {
        if width <= most {
            return width;
        }
        let more = extra.min(1);
        extra -= more;
        most + more
    };
    wanted.into_iter().map(narrower).collect()
}

/// How far the row is scrolled so that the tab at `shown` can be seen, moving as little as possible.
pub fn scrolled(scroll: i32, shown: Range<i32>, room: i32, total: i32) -> i32 {
    let least = shown.end - room;
    // The start of a tab counts more, if there isn't room for all of it.
    scroll.max(least).min(shown.start).min(total - room).max(0)
}

/// Sizes of the parts of the row, in pixels.
pub struct Sizes {
    /// Before the first tab.
    pub margin: i32,
    /// The width of the buttons at the end.
    pub button: i32,
    /// The least and the greatest width of a tab.
    pub least: i32,
    pub most: i32,
}

/// Where everything in the row is, from left to right.
#[derive(Debug, PartialEq)]
pub struct Row {
    /// Those that are scrolled out are partly or fully outside of `room`.
    pub tabs: Vec<Range<i32>>,
    /// Where tabs can be seen.
    pub room: Range<i32>,
    /// The button for a new document.
    pub add: Range<i32>,
    /// The button for the list of all tabs, if not all can be seen.
    pub list: Option<Range<i32>>,
    pub scroll: i32,
}

/// Places the tabs in a row of this width. `scroll` is how far it was scrolled, and `shown` a tab that has to be in
/// sight.
pub fn lay_out(wanted: &[i32], width: i32, sizes: &Sizes, scroll: i32, shown: Option<usize>) -> Row {
    let wanted: Vec<i32> = wanted.iter().map(|width| (*width).min(sizes.most)).collect();
    let all = width - sizes.margin - sizes.button;
    let widths = widths(&wanted, all, sizes.least);
    let total: i32 = widths.iter().sum();
    let fits = total <= all;
    let end = sizes.margin + if fits { total } else { (all - sizes.button).max(0) };
    let room = sizes.margin..end;
    let shown = shown.filter(|shown| *shown < widths.len()).map(|shown| {
        let start = widths[..shown].iter().sum::<i32>();
        start..start + widths[shown]
    });
    let last = (total - room.len() as i32).max(0);
    let scroll = match shown {
        Some(shown) => scrolled(scroll, shown, room.len() as i32, total),
        None => scroll.clamp(0, last),
    };
    let mut left = sizes.margin - scroll;
    let tabs = widths.iter().map(|width| {
        left += width;
        left - width..left
    });
    let tabs = tabs.collect();
    let add = end..end + sizes.button;
    let list = (!fits).then_some(add.end..add.end + sizes.button);
    Row { tabs, room, add, list, scroll }
}

impl Row {
    pub fn tab_at(&self, x: i32) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.contains(&x)).filter(|_| self.room.contains(&x))
    }
}

/// The place that the tab `from` gets when its middle was dragged to `middle`.
pub fn dropped_at(widths: &[i32], from: usize, middle: i32) -> usize {
    let mut left = 0;
    let middles = widths.iter().map(|width| {
        left += width;
        left - width / 2
    });
    middles.enumerate().filter(|(index, other)| *index != from && *other < middle).count()
}

/// What each tab is called. Files of the same name also get as many of their folders as it takes to tell them apart.
pub fn names(paths: &[Option<&str>]) -> Vec<String> {
    let parts = |path: &str| {
        path.trim_end_matches(['\\', '/']).split(['\\', '/']).map(str::to_string).collect::<Vec<_>>()
    };
    let all: Vec<Option<Vec<String>>> = paths.iter().map(|path| path.map(parts)).collect();
    let end = |parts: &[String], count: usize| parts[parts.len().saturating_sub(count)..].join("\\");
    let name = |(index, own): (usize, &Option<Vec<String>>)| {
        let Some(own) = own else { return "Untitled".to_string() };
        let others = all.iter().enumerate().filter(|(other, _)| *other != index);
        let others = others.filter_map(|(_, parts)| parts.as_ref());
        // With how many parts of the path no other file has the same.
        let is_shared = |count: usize| {
            let own = end(own, count).to_lowercase();
            others.clone().any(|other| end(other, count).to_lowercase() == own)
        };
        let count = (1..own.len()).find(|count| !is_shared(*count)).unwrap_or(own.len());
        let (folders, file) = own.split_at(own.len() - 1);
        if count < 2 { file[0].clone() } else { format!("{} — {}", file[0], end(folders, count - 1)) }
    };
    all.iter().enumerate().map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_that_ends_in_a_slash_has_a_name() {
        assert_eq!(names(&[Some("C:\\notes\\"), Some("C:/")]), ["notes", "C:"]);
    }

    #[test]
    fn the_tab_to_the_right_follows_a_closed_one() {
        assert_eq!(after_closing(1, 1, 3), Some(1));
        assert_eq!(after_closing(2, 2, 3), Some(1));
        assert_eq!(after_closing(0, 0, 1), None);
    }

    #[test]
    fn closing_another_tab_stays_where_one_is() {
        assert_eq!(after_closing(2, 0, 3), Some(1));
        assert_eq!(after_closing(0, 2, 3), Some(0));
    }

    #[test]
    fn neighbours_go_around() {
        assert_eq!(neighbour(0, 3, true), 1);
        assert_eq!(neighbour(2, 3, true), 0);
        assert_eq!(neighbour(0, 3, false), 2);
        assert_eq!(neighbour(0, 1, true), 0);
    }

    #[test]
    fn moving_a_tab_shifts_those_between() {
        let order = |from, to| (0..4).map(|index| after_moving(index, from, to)).collect::<Vec<_>>();
        assert_eq!(order(0, 2), [2, 0, 1, 3]);
        assert_eq!(order(3, 1), [0, 2, 3, 1]);
        assert_eq!(order(1, 1), [0, 1, 2, 3]);
    }

    #[test]
    fn tabs_have_the_width_of_their_names_if_there_is_room() {
        assert_eq!(widths(&[100, 60], 200, 50), [100, 60]);
        assert_eq!(widths(&[], 200, 50), [0; 0]);
    }

    #[test]
    fn the_widest_tabs_get_narrower_first() {
        assert_eq!(widths(&[200, 60, 200], 260, 50), [100, 60, 100]);
        // What can't be divided goes to the first ones, so that the row is filled.
        assert_eq!(widths(&[200, 200, 200], 200, 50), [67, 67, 66]);
    }

    #[test]
    fn no_tab_is_narrower_than_the_least() {
        assert_eq!(widths(&[200, 60, 200], 90, 50), [50, 50, 50]);
        assert_eq!(widths(&[30, 200], 90, 50), [50, 50]);
    }

    #[test]
    fn the_row_scrolls_just_far_enough() {
        assert_eq!(scrolled(0, 0..50, 100, 300), 0);
        assert_eq!(scrolled(0, 100..150, 100, 300), 50);
        assert_eq!(scrolled(200, 100..150, 100, 300), 100);
        // Nothing is left empty at the end after a tab is closed.
        assert_eq!(scrolled(200, 200..250, 100, 250), 150);
        assert_eq!(scrolled(80, 0..50, 100, 60), 0);
    }

    const SIZES: Sizes = Sizes { margin: 6, button: 30, least: 50, most: 200 };

    #[test]
    fn the_button_for_a_new_document_follows_the_last_tab() {
        let row = lay_out(&[100, 60], 400, &SIZES, 0, Some(0));
        assert_eq!(row, Row { tabs: vec![6..106, 106..166], room: 6..166, add: 166..196, list: None, scroll: 0 });
        assert_eq!(lay_out(&[900], 400, &SIZES, 0, None).tabs, [6..206]);
    }

    #[test]
    fn narrower_tabs_fill_the_row() {
        let row = lay_out(&[200, 200, 200], 336, &SIZES, 0, Some(2));
        assert_eq!((row.tabs, row.add, row.list), (vec![6..106, 106..206, 206..306], 306..336, None));
    }

    #[test]
    fn too_many_tabs_scroll_and_can_be_listed() {
        let row = lay_out(&[200; 6], 266, &SIZES, 0, Some(5));
        // There is room for 200 of the 300 pixels.
        assert_eq!((row.room.clone(), row.add.clone(), row.list.clone()), (6..206, 206..236, Some(236..266)));
        assert_eq!((row.scroll, row.tabs[5].clone(), row.tabs[0].clone()), (100, 156..206, -94..-44));
        // Without a tab that has to be seen, it stays where it was scrolled to, but not past the ends.
        assert_eq!(lay_out(&[200; 6], 266, &SIZES, 40, None).scroll, 40);
        assert_eq!(lay_out(&[200; 6], 266, &SIZES, 900, None).scroll, 100);
        assert_eq!(lay_out(&[200; 6], 266, &SIZES, -9, None).scroll, 0);
        assert_eq!(lay_out(&[200; 2], 266, &SIZES, 40, None).scroll, 0);
    }

    #[test]
    fn only_tabs_in_sight_are_under_the_mouse() {
        let row = lay_out(&[200; 6], 266, &SIZES, 0, Some(5));
        assert_eq!([0, 6, 205, 206].map(|x| row.tab_at(x)), [None, Some(2), Some(5), None]);
    }

    #[test]
    fn a_very_narrow_window_has_no_room_but_does_no_harm() {
        let row = lay_out(&[200; 6], 40, &SIZES, 0, Some(5));
        assert!(row.room.is_empty() && row.tab_at(6).is_none());
    }

    #[test]
    fn a_dragged_tab_changes_places_past_the_middle_of_another() {
        let widths = [100, 100, 100];
        assert_eq!(dropped_at(&widths, 0, 50), 0);
        assert_eq!(dropped_at(&widths, 0, 149), 0);
        assert_eq!(dropped_at(&widths, 0, 151), 1);
        assert_eq!(dropped_at(&widths, 0, 900), 2);
        assert_eq!(dropped_at(&widths, 2, 149), 1);
        assert_eq!(dropped_at(&widths, 2, -20), 0);
    }

    #[test]
    fn names_are_those_of_the_files() {
        assert_eq!(names(&[Some(r"C:\a\one.md"), None, Some("two.md")]), ["one.md", "Untitled", "two.md"]);
    }

    #[test]
    fn the_same_names_get_their_folders() {
        let paths = [Some(r"C:\a\index.md"), Some(r"C:\b\index.md"), Some(r"C:\b\other.md")];
        assert_eq!(names(&paths), [r"index.md — a", r"index.md — b", "other.md"]);
        // Windows doesn't tell capital letters from small ones.
        assert_eq!(names(&[Some(r"C:\a\Index.md"), Some(r"C:\b\index.md")]), ["Index.md — a", "index.md — b"]);
    }

    #[test]
    fn folders_of_the_same_name_get_those_above_them() {
        let paths = [Some(r"C:\x\src\mod.rs"), Some(r"C:\y\src\mod.rs"), Some(r"C:\y\lib\mod.rs")];
        assert_eq!(names(&paths), [r"mod.rs — x\src", r"mod.rs — y\src", "mod.rs — lib"]);
        assert_eq!(names(&[Some(r"C:\mod.rs"), Some(r"C:\a\mod.rs")]), [r"mod.rs — C:", "mod.rs — a"]);
    }

    #[test]
    fn two_new_documents_have_the_same_name() {
        assert_eq!(names(&[None, None]), ["Untitled", "Untitled"]);
    }
}
