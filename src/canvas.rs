//! Painting surfaces with smooth corners and shades, which GDI can't do. Text goes on top with GDI.
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// A picture, as 0xRRGGBB from the top left.
pub struct Canvas {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}

/// Which ends of a shape are round.
#[derive(Clone, Copy)]
pub struct Round {
    pub radius: i32,
    pub left: bool,
    pub right: bool,
}

impl Round {
    pub fn all(radius: i32) -> Round {
        Round { radius, left: true, right: true }
    }

    /// Not more round than the area has room for.
    fn fitting(self, area: RECT) -> Round {
        let most = (area.bottom - area.top).min(area.right - area.left) / 2;
        Round { radius: self.radius.min(most).max(0), ..self }
    }

    /// How deep a pixel is inside the shape, where 1 is the first one at an edge. Below 1, the shape only covers
    /// a part of it.
    fn depth(&self, area: RECT, x: i32, y: i32) -> f32 {
        let (left, right) = (x - area.left + 1, area.right - x);
        let (up, side) = ((y - area.top + 1).min(area.bottom - y), left.min(right));
        let is_round = if left < right { self.left } else { self.right };
        if is_round && up <= self.radius && side <= self.radius {
            let from = |distance: i32| (self.radius - distance) as f32 + 0.5;
            return self.radius as f32 + 0.5 - from(up).hypot(from(side));
        }
        up.min(side) as f32
    }
}

/// Coloured glass: a clear middle, more colour towards the edges, and a bright rim. Amounts go up to 256.
#[derive(Clone, Copy)]
pub struct Glass {
    /// The colour in the middle and at the edges.
    pub tint: [u32; 2],
    /// How much of these colours there is. The rest is what is behind the glass.
    pub body: [u32; 2],
    /// How far the edges reach into the middle, in pixels.
    pub reach: i32,
    pub light: u32,
    /// How much light there is on the rim, at the top and at the bottom.
    pub rim: [u32; 2],
}

/// `amount` is how much of `over` there is, from 0 to 256.
pub fn mix(under: u32, over: u32, amount: u32) -> u32 {
    let part = |shift: u32| {
        let (under, over) = (under >> shift & 0xFF, over >> shift & 0xFF);
        (under * (256 - amount) + over * amount + 128) / 256 << shift
    };
    part(16) | part(8) | part(0)
}

/// White or black, whichever is easier to read on this colour.
pub fn text_on(colour: u32) -> u32 {
    if contrast(colour, 0xFFFFFF) >= contrast(colour, 0) { 0xFFFFFF } else { 0 }
}

/// How much two colours stand out from each other, as the rules for accessible pages count it.
pub fn contrast(one: u32, two: u32) -> f32 {
    let light = |colour: u32| {
        let part = |shift: u32| {
            let part = (colour >> shift & 0xFF) as f32 / 255.0;
            if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
    };
    let (one, two) = (light(one), light(two));
    one.max(two) / one.min(two)
}

/// The colour in row `row` of `rows`, from the first shade at the top to the last at the bottom.
fn shade(shades: &[u32], row: i32, rows: i32) -> u32 {
    let steps = shades.len() as i32 - 1;
    if steps == 0 || rows < 2 {
        return shades[0];
    }
    let at = row * steps * 256 / (rows - 1);
    let index = (at / 256).min(steps - 1);
    mix(shades[index as usize], shades[index as usize + 1], (at - index * 256) as u32)
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Canvas {
        let (width, height) = (width.max(0), height.max(0));
        Canvas { width, height, pixels: vec![0; width as usize * height as usize] }
    }

    #[cfg(test)]
    pub fn at(&self, x: i32, y: i32) -> u32 {
        self.pixels[(y * self.width + x) as usize]
    }

    /// Fills an area with shades from top to bottom.
    pub fn fill(&mut self, area: RECT, shades: &[u32]) {
        self.shape(area, Round { radius: 0, left: false, right: false }, shades, 256);
    }

    /// Colours a few pixels, over what is there.
    pub fn tint(&mut self, x: i32, y: i32, width: i32, height: i32, colour: u32, amount: u32) {
        for y in y.max(0)..(y + height).min(self.height) {
            for x in x.max(0)..(x + width).min(self.width) {
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                *pixel = mix(*pixel, colour, amount);
            }
        }
    }

    /// The same with round corners. With an `amount` below 256, what is under it shows through.
    pub fn shape(&mut self, area: RECT, round: Round, shades: &[u32], amount: u32) {
        if let ([colour], 0, 256) = (shades, round.radius, amount) {
            let (left, right) = (area.left.clamp(0, self.width), area.right.clamp(0, self.width));
            for y in area.top.max(0)..area.bottom.min(self.height) {
                let row = (y * self.width) as usize;
                self.pixels[row + left as usize..row + right.max(left) as usize].fill(*colour);
            }
            return;
        }
        let round = round.fitting(area);
        for y in area.top.max(0)..area.bottom.min(self.height) {
            let colour = shade(shades, y - area.top, area.bottom - area.top);
            for x in area.left.max(0)..area.right.min(self.width) {
                let covered = (round.depth(area, x, y).clamp(0.0, 1.0) * amount as f32) as u32;
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                *pixel = if covered == 256 { colour } else { mix(*pixel, colour, covered) };
            }
        }
    }

    /// A shape with a border inside its edges, `line` pixels wide.
    pub fn framed(&mut self, area: RECT, round: Round, line: i32, border: u32, shades: &[u32]) {
        self.shape(area, round, &[border], 256);
        self.shape(inside(area, line), Round { radius: round.radius - line, ..round }, shades, 256);
    }

    /// Lays glass over what is there. Its rim is `line` pixels wide.
    pub fn glass(&mut self, area: RECT, round: Round, line: i32, glass: &Glass) {
        let round = round.fitting(area);
        let height = (area.bottom - area.top) as f32;
        let part = |amount: f32| amount.clamp(0.0, 256.0) as u32;
        for y in area.top.max(0)..area.bottom.min(self.height) {
            let down = (y - area.top) as f32 / (height - 1.0).max(1.0);
            let rim = glass.rim[0] as f32 * (1.0 - down) + glass.rim[1] as f32 * down;
            for x in area.left.max(0)..area.right.min(self.width) {
                let depth = round.depth(area, x, y);
                let covered = depth.clamp(0.0, 1.0);
                if covered == 0.0 {
                    continue;
                }
                let edge = (1.0 - (depth - 1.0) / glass.reach as f32).clamp(0.0, 1.0).powi(2);
                let body = glass.body[0] as f32 * (1.0 - edge) + glass.body[1] as f32 * edge;
                let on_rim = 1.0 - (depth - line as f32).clamp(0.0, 1.0);
                let pixel = &mut self.pixels[(y * self.width + x) as usize];
                *pixel = mix(*pixel, mix(glass.tint[0], glass.tint[1], part(edge * 256.0)), part(body * covered));
                *pixel = mix(*pixel, glass.light, part(rim * on_rim * covered));
            }
        }
    }

    /// The pixels, row by row from the top.
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }

    /// Puts the picture in the top left corner of a window or bitmap.
    pub fn show(&self, dc: HDC) {
        self.show_at(dc, 0, 0);
    }

    pub fn show_at(&self, dc: HDC, x: i32, y: i32) {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.width,
                // Below zero: from the top down.
                biHeight: -self.height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let (width, height) = (self.width as u32, self.height as u32);
        unsafe {
            SetDIBitsToDevice(
                dc, x, y, width, height, 0, 0, 0, height, self.pixels.as_ptr().cast(), &info, DIB_RGB_COLORS,
            );
        }
    }
}

/// An area made smaller by `by` on every side.
pub fn inside(area: RECT, by: i32) -> RECT {
    RECT { left: area.left + by, top: area.top + by, right: area.right - by, bottom: area.bottom - by }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: RECT = RECT { left: 0, top: 0, right: 20, bottom: 11 };

    fn at(canvas: &Canvas, x: i32, y: i32) -> u32 {
        canvas.at(x, y)
    }

    #[test]
    fn text_can_be_read_on_each_colour() {
        for index in 0..16 * 16 * 16 {
            let colour = (index >> 8) * 0x110000 + (index >> 4 & 15) * 0x1100 + (index & 15) * 0x11;
            assert!(contrast(colour, text_on(colour)) >= 4.5, "{colour:06x}");
        }
    }

    #[test]
    fn shades_go_from_the_first_to_the_last() {
        let mut canvas = Canvas::new(20, 11);
        canvas.fill(ALL, &[0x000000, 0x646464, 0xFF0000]);
        assert_eq!([at(&canvas, 3, 0), at(&canvas, 3, 5), at(&canvas, 3, 10)], [0x000000, 0x646464, 0xFF0000]);
        assert_eq!(at(&canvas, 3, 2) & 0xFF, 40);
    }

    #[test]
    fn corners_are_round_and_smooth() {
        let mut canvas = Canvas::new(20, 11);
        canvas.shape(ALL, Round { radius: 5, left: true, right: false }, &[0xFFFFFF], 256);
        assert_eq!([at(&canvas, 0, 0), at(&canvas, 0, 5), at(&canvas, 19, 0)], [0, 0xFFFFFF, 0xFFFFFF]);
        assert_eq!([at(&canvas, 0, 10), at(&canvas, 10, 0)], [0, 0xFFFFFF]);
        assert!((0..5).any(|x| (1..255).contains(&(at(&canvas, x, 0) & 0xFF))));
    }

    #[test]
    fn a_frame_has_its_border_inside() {
        let mut canvas = Canvas::new(20, 11);
        canvas.framed(inside(ALL, 1), Round::all(3), 1, 0xFF0000, &[0x00FF00]);
        assert_eq!([at(&canvas, 10, 0), at(&canvas, 10, 1), at(&canvas, 10, 2)], [0, 0xFF0000, 0x00FF00]);
        assert_eq!([at(&canvas, 1, 5), at(&canvas, 2, 5), at(&canvas, 19, 5)], [0xFF0000, 0x00FF00, 0]);
    }

    #[test]
    fn what_is_outside_is_left_out() {
        let mut canvas = Canvas::new(4, 4);
        canvas.framed(RECT { left: -9, top: -9, right: 90, bottom: 90 }, Round::all(4), 1, 1, &[7]);
        assert!(canvas.pixels.iter().all(|pixel| *pixel == 7));
        canvas.shape(RECT { left: 3, top: 3, right: 1, bottom: 1 }, Round::all(4), &[9], 256);
        Canvas::new(-5, 0).fill(ALL, &[1]);
        assert!(canvas.pixels.iter().all(|pixel| *pixel == 7));
    }

    #[test]
    fn glass_is_clear_in_the_middle_and_bright_at_the_rim() {
        let glass =
            Glass { tint: [0x0000FF; 2], body: [64, 128], reach: 6, light: 0xFFFFFF, rim: [200, 100] };
        let area = RECT { left: 0, top: 0, right: 60, bottom: 40 };
        let over = |under: u32| {
            let mut canvas = Canvas::new(60, 40);
            canvas.fill(area, &[under]);
            canvas.glass(area, Round { radius: 8, left: true, right: false }, 1, &glass);
            canvas
        };
        let (black, red) = (over(0), over(0xFF0000));
        // What is behind it shows through.
        assert_eq!([at(&black, 30, 20), at(&red, 30, 20)], [mix(0, 0xFF, 64), mix(0xFF0000, 0xFF, 64)]);
        let row = [1, 3, 5, 20].map(|x| at(&black, x, 20));
        assert!(row.is_sorted_by(|one, next| one > next), "{row:x?}");
        let green = |x, y| at(&black, x, y) >> 8 & 0xFF;
        assert!(green(30, 0) > green(30, 39) && green(30, 39) > 80 && green(30, 1) == 0);
        // Round on the left only, but with a rim on both sides.
        assert_eq!([at(&black, 0, 0), at(&red, 0, 0)], [0, 0xFF0000]);
        assert_eq!([at(&black, 59, 20), at(&black, 59, 0)], [at(&black, 0, 20), at(&black, 30, 0)]);
    }

    #[test]
    fn a_wash_lets_the_rest_through() {
        let mut canvas = Canvas::new(4, 4);
        canvas.shape(RECT { left: 0, top: 0, right: 4, bottom: 4 }, Round::all(0), &[0xFFFFFF], 128);
        assert_eq!(at(&canvas, 2, 2), 0x808080);
    }
}
