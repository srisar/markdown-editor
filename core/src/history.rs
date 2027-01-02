//! Going back to the first text of an undo history.

/// A change of a text, in bytes.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// That many were put in at a place.
    In { at: usize, len: usize },
    /// These were taken out there.
    Out { at: usize, bytes: Vec<u8> },
}

/// The text before `steps`, of which the last one led to `now`. `None` if they don't fit that.
pub fn first_text(now: &[u8], steps: &[Step]) -> Option<Vec<u8>> {
    // What is before the place of the last step, and what is behind it from its end. Steps are mostly near each other,
    // so that little moves from one to the other, however long the text is.
    let (mut before, mut behind) = (now.to_vec(), Vec::new());
    let go_to = |place: usize, before: &mut Vec<u8>, behind: &mut Vec<u8>| {
        if place <= before.len() {
            behind.extend(before.drain(place..).rev());
        } else {
            let left = behind.len().checked_sub(place - before.len())?;
            before.extend(behind.drain(left..).rev());
        }
        Some(())
    };
    for step in steps.iter().rev() {
        match step {
            Step::In { at, len } => {
                go_to(at.checked_add(*len)?, &mut before, &mut behind)?;
                before.truncate(*at);
            }
            Step::Out { at, bytes } => {
                go_to(*at, &mut before, &mut behind)?;
                before.extend_from_slice(bytes);
            }
        }
    }
    before.extend(behind.into_iter().rev());
    Some(before)
}
