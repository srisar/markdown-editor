//! Column widths for tables in the viewer.

/// Shares `available` between columns. `natural` is each column's width without
/// wrapping and `min` the width of its longest word.
pub fn columns(natural: &[f32], min: &[f32], available: f32) -> Vec<f32> {
    let wanted: f32 = natural.iter().sum();
    let needed: f32 = min.iter().sum();
    if wanted <= available {
        return natural.to_vec();
    }
    if needed >= available {
        return min.iter().map(|min| min * available / needed).collect();
    }
    let share = (available - needed) / (wanted - needed);
    natural.iter().zip(min).map(|(natural, min)| min + (natural - min) * share).collect()
}
