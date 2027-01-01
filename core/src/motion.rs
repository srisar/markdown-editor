//! How things move on the screen.

/// How far something has come after this part of its time, both from 0 to 1. It starts fast, so that a click has an
/// effect at once, and slows down towards the end.
pub fn eased(time: f64) -> f64 {
    1.0 - (1.0 - time.clamp(0.0, 1.0)).powi(3)
}
