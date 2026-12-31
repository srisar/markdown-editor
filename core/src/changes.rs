//! Which lines of a text are other ones than before.
use std::collections::HashMap;
use std::ops::Range;

/// Lines that took the place of others, counted from 0. One of the two can be empty, and then says where that is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// How many lines can be different before a part counts as one large change. More takes much longer.
const MOST: usize = 1000;

/// How often a part can be divided. A text that somebody made for it could be divided until there is no memory left.
const DEEPEST: usize = 200;

/// The lines of a text without their ends, as the editor sees them. One `\r` alone ends a line too.
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text).filter(|text| !text.is_empty());
    std::iter::from_fn(move || {
        let text = rest?;
        let end = text.bytes().position(|byte| matches!(byte, b'\r' | b'\n')).unwrap_or(text.len());
        let next = text[end..].strip_prefix("\r\n").or(text.get(end + 1..)).unwrap_or_default();
        rest = Some(next).filter(|next| !next.is_empty());
        Some(&text[..end])
    })
}

/// What was changed, from the first line to the last. How lines end makes no difference.
pub fn changes(old: &str, new: &str) -> Vec<Change> {
    // Numbers are faster to compare than lines.
    let mut numbers: HashMap<&str, u32> = HashMap::new();
    let mut number = |line| {
        let next = numbers.len() as u32;
        *numbers.entry(line).or_insert(next)
    };
    let old: Vec<u32> = lines(old).map(&mut number).collect();
    let new: Vec<u32> = lines(new).map(&mut number).collect();
    let mut found = Found(Vec::new());
    found.compare(&old, &new, 0..old.len(), 0..new.len(), 0);
    slide(found.0, &old, &new)
}

/// Where the line after new or deleted ones is the same as the first of them, they can as well be one line further down.
/// That is usually what somebody wrote: a function, and not the end of the one before it.
fn slide(found: Vec<Change>, old: &[u32], new: &[u32]) -> Vec<Change> {
    let mut done: Vec<Change> = Vec::with_capacity(found.len());
    let mut rest = found.into_iter().peekable();
    while let Some(mut change) = rest.next() {
        let mut may_move = |change: &Change| rest.peek().is_none_or(|next| change.old.end < next.old.start);
        loop {
            let is_same = if change.old.is_empty() {
                new.get(change.new.end).is_some_and(|line| *line == new[change.new.start])
            } else {
                change.new.is_empty() && old.get(change.old.end).is_some_and(|line| *line == old[change.old.start])
            };
            if !is_same || !may_move(&change) || change.old.end >= old.len() || change.new.end >= new.len() {
                break;
            }
            change = Change {
                old: change.old.start + 1..change.old.end + 1,
                new: change.new.start + 1..change.new.end + 1,
            };
        }
        match rest.peek_mut() {
            Some(next) if next.old.start == change.old.end && next.new.start == change.new.end => {
                (next.old.start, next.new.start) = (change.old.start, change.new.start);
            }
            _ => done.push(change),
        }
    }
    done
}

struct Found(Vec<Change>);

impl Found {
    fn add(&mut self, old: Range<usize>, new: Range<usize>) {
        if old.is_empty() && new.is_empty() {
            return;
        }
        match self.0.last_mut() {
            Some(last) if last.old.end == old.start && last.new.end == new.start => {
                (last.old.end, last.new.end) = (old.end, new.end);
            }
            _ => self.0.push(Change { old, new }),
        }
    }

    fn compare(&mut self, old: &[u32], new: &[u32], mut a: Range<usize>, mut b: Range<usize>, depth: usize) {
        while !a.is_empty() && !b.is_empty() && old[a.start] == new[b.start] {
            (a.start, b.start) = (a.start + 1, b.start + 1);
        }
        while !a.is_empty() && !b.is_empty() && old[a.end - 1] == new[b.end - 1] {
            (a.end, b.end) = (a.end - 1, b.end - 1);
        }
        if a.is_empty() || b.is_empty() {
            return self.add(a, b);
        }
        // Lines that both have exactly once are the same ones, unless they were moved. Between them there is less left,
        // and it divides the text where people would.
        let same = in_order(&once_in_both(&old[a.clone()], &new[b.clone()]));
        if same.is_empty() || depth == DEEPEST {
            return self.step_by_step(old, new, a, b);
        }
        let start = (a.start, b.start);
        for (in_old, in_new) in same {
            let (in_old, in_new) = (start.0 + in_old, start.1 + in_new);
            self.compare(old, new, a.start..in_old, b.start..in_new, depth + 1);
            (a.start, b.start) = (in_old + 1, in_new + 1);
        }
        self.compare(old, new, a, b, depth + 1);
    }

    /// The fewest lines that lead from one to the other, as Eugene W. Myers found out in "An O(ND) Difference
    /// Algorithm".
    fn step_by_step(&mut self, old: &[u32], new: &[u32], a: Range<usize>, b: Range<usize>) {
        let (long, high) = (a.len() as isize, b.len() as isize);
        let most = (a.len() + b.len()).min(MOST);
        // How far one gets in the old text on each diagonal, after each number of steps.
        let middle = most as isize + 1;
        let mut far = vec![0isize; 2 * most + 3];
        let mut before: Vec<Vec<isize>> = Vec::new();
        let is_down = |far: &[isize], steps: isize, k: isize| {
            k == -steps || k != steps && far[(middle + k - 1) as usize] < far[(middle + k + 1) as usize]
        };
        let mut done = None;
        'steps: for steps in 0..=most as isize {
            before.push(far[(middle - steps - 1) as usize..=(middle + steps + 1) as usize].to_vec());
            for k in (-steps..=steps).step_by(2) {
                let index = (middle + k) as usize;
                let mut x = if is_down(&far, steps, k) { far[index + 1] } else { far[index - 1] + 1 };
                let mut y = x - k;
                while x < long && y < high && old[a.start + x as usize] == new[b.start + y as usize] {
                    (x, y) = (x + 1, y + 1);
                }
                far[index] = x;
                if x >= long && y >= high {
                    done = Some(steps);
                    break 'steps;
                }
            }
        }
        let Some(done) = done else { return self.add(a, b) };
        // Back to the start, one step after the other.
        let (mut x, mut y, mut steps) = (long, high, Vec::new());
        for step in (1..=done).rev() {
            let far = &before[step as usize];
            let at = |k: isize| far[(k + step + 1) as usize];
            let k = x - y;
            let down = k == -step || k != step && at(k - 1) < at(k + 1);
            let from = if down { k + 1 } else { k - 1 };
            let (old_x, old_y) = (at(from), at(from) - from);
            steps.push((old_x, old_y, down));
            (x, y) = (old_x, old_y);
        }
        for (x, y, down) in steps.into_iter().rev() {
            let (x, y) = (a.start + x as usize, b.start + y as usize);
            if down { self.add(x..x, y..y + 1) } else { self.add(x..x + 1, y..y) };
        }
    }
}

/// The places of lines that are once in each text, in the order of the first.
fn once_in_both(old: &[u32], new: &[u32]) -> Vec<(usize, usize)> {
    // How often it is in each, and where.
    let mut lines: HashMap<u32, ([u32; 2], [usize; 2])> = HashMap::new();
    for (side, text) in [old, new].into_iter().enumerate() {
        for (at, line) in text.iter().enumerate() {
            let entry = lines.entry(*line).or_default();
            entry.0[side] += 1;
            entry.1[side] = at;
        }
    }
    let mut once: Vec<_> =
        lines.into_values().filter(|(count, _)| *count == [1, 1]).map(|(_, [old, new])| (old, new)).collect();
    once.sort_unstable();
    once
}

/// The most of them that are in the same order in both texts.
fn in_order(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    // For each length, the row that ends first in the second text, and what comes before each pair in its row.
    let (mut ends, mut before): (Vec<usize>, Vec<Option<usize>>) = (Vec::new(), Vec::new());
    for (index, (_, new)) in pairs.iter().enumerate() {
        let place = ends.partition_point(|end| pairs[*end].1 < *new);
        before.push(place.checked_sub(1).map(|place| ends[place]));
        if place == ends.len() { ends.push(index) } else { ends[place] = index };
    }
    let mut row: Vec<_> =
        std::iter::successors(ends.last().copied(), |index| before[*index]).map(|index| pairs[index]).collect();
    row.reverse();
    row
}

/// Two lines beside each other, by their numbers from 0. Where one of the texts has none, the other side stays empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pair {
    pub old: Option<usize>,
    pub new: Option<usize>,
    pub is_changed: bool,
}

/// All lines of two texts beside each other, and in which of these rows each change starts. `lines` is how many lines
/// the old text has, and the new one.
pub fn side_by_side(changes: &[Change], lines: (usize, usize)) -> (Vec<Pair>, Vec<usize>) {
    let (mut rows, mut starts) = (Vec::with_capacity(lines.0.max(lines.1)), Vec::with_capacity(changes.len()));
    let (mut old, mut new) = (0, 0);
    let end = Change { old: lines.0..lines.0, new: lines.1..lines.1 };
    for change in changes.iter().chain([&end]) {
        while old < change.old.start && new < change.new.start {
            rows.push(Pair { old: Some(old), new: Some(new), is_changed: false });
            (old, new) = (old + 1, new + 1);
        }
        let start = rows.len();
        while old < change.old.end || new < change.new.end {
            let next = |at: &mut usize, end: usize| {
                let is_there = *at < end;
                *at += is_there as usize;
                is_there.then(|| *at - 1)
            };
            let (old, new) = (next(&mut old, change.old.end), next(&mut new, change.new.end));
            rows.push(Pair { old, new, is_changed: true });
        }
        if rows.len() > start {
            starts.push(start);
        }
    }
    (rows, starts)
}

/// The part of each of two lines that is different, in bytes. What they have in common at their ends is left out.
pub fn different_part(old: &str, new: &str) -> (Range<usize>, Range<usize>) {
    let same = |(one, other): &(char, char)| one == other;
    let start: usize = old.chars().zip(new.chars()).take_while(same).map(|(one, _)| one.len_utf8()).sum();
    let (old, new) = (&old[start..], &new[start..]);
    let end: usize = old.chars().rev().zip(new.chars().rev()).take_while(same).map(|(one, _)| one.len_utf8()).sum();
    (start..start + old.len() - end, start..start + new.len() - end)
}
