//! The glossy look of menus and lists, which goes with the glossy toolbar.
use windows::Win32::Foundation::RECT;

use crate::canvas::{Canvas, Round, inside, mix};
use crate::theme::Theme;

/// Colours. Several shades go from top to bottom.
pub struct Gloss {
    /// The surface of a menu or an opened list.
    pub shades: [u32; 2],
    /// A raised button or field.
    pub raised: [u32; 3],
    pub border: u32,
    /// The bright line along the top.
    pub shine: u32,
    /// The two lines of a separator.
    pub line: [u32; 2],
    /// Text of shortcuts, and of items that can't be chosen.
    pub muted: u32,
    pub faint: u32,
}

pub const DARK: Gloss = Gloss {
    shades: [0x434950, 0x2A2D32],
    raised: [0x555C65, 0x3F454C, 0x373C43],
    border: 0x14161A,
    shine: 0x5C646E,
    line: [0x1D2023, 0x4E555E],
    muted: 0xB4BCC6,
    faint: 0x848D98,
};
pub const LIGHT: Gloss = Gloss {
    shades: [0xFFFFFF, 0xE0E4EA],
    raised: [0xFFFFFF, 0xF1F3F6, 0xE2E6EB],
    border: 0x9DA5B0,
    shine: 0xFFFFFF,
    line: [0xBCC3CD, 0xFFFFFF],
    muted: 0x59636E,
    faint: 0x8F98A3,
};
/// The chosen item of a menu or list: its shades and its border.
pub const CHOSEN: ([u32; 3], u32) = ([0x4A8CE0, 0x2F6FC8, 0x2560B4], 0x1A4A90);

/// Between the chosen item and the edges of its menu or list, at 96 dots per inch.
pub const EDGE: i32 = 4;
/// How round the chosen item is, at 96 dots per inch.
pub const ROUND: i32 = 5;

/// What an item shows behind its text.
#[derive(Clone, Copy, PartialEq)]
pub enum Behind {
    Nothing,
    Chosen,
    Line,
}

/// A button or check box.
#[derive(Clone, Copy)]
pub struct Button {
    /// Blue, like a chosen item.
    pub blue: bool,
    pub pressed: bool,
    pub focus: bool,
    /// How round it is, at 96 dots per inch.
    pub round: i32,
}

impl Gloss {
    pub fn of(theme: &Theme) -> &'static Gloss {
        if theme.dark { &DARK } else { &LIGHT }
    }

    /// The part of a menu's surface that starts `above` pixels from the top. The menu is `whole` pixels high.
    pub fn surface(&self, width: i32, height: i32, above: i32, whole: i32) -> Canvas {
        let mut canvas = Canvas::new(width, height);
        canvas.fill(RECT { left: 0, top: -above, right: width, bottom: whole - above }, &self.shades);
        canvas
    }

    /// The colour of a surface that scrolls, where shades would move along.
    pub fn flat(&self) -> u32 {
        mix(self.shades[0], self.shades[1], 128)
    }

    pub fn draw_button(&self, canvas: &mut Canvas, area: RECT, button: Button, accent: u32, dpi: i32) {
        let pixel = (dpi / 96).max(1);
        let mut round = Round::all(button.round * dpi / 96);
        let (mut shades, border) = if button.blue { CHOSEN } else { (self.raised, self.border) };
        if button.pressed {
            shades.reverse();
        }
        if button.blue && button.focus {
            // The accent colour doesn't stand out against blue, but a white line inside the border does.
            canvas.shape(area, round, &[border], 256);
            round.radius -= pixel;
            canvas.framed(inside(area, pixel), round, pixel, 0xFFFFFF, &shades);
        } else {
            canvas.framed(area, round, pixel, if button.focus { accent } else { border }, &shades);
        }
    }

    /// Draws what is behind the text of an item in this area.
    pub fn draw_behind(&self, canvas: &mut Canvas, area: RECT, behind: Behind, dpi: i32) {
        let scale = |size: i32| (size * dpi / 96).max(1);
        let pixel = scale(1);
        match behind {
            Behind::Nothing => {}
            Behind::Chosen => {
                let area = RECT { left: area.left + scale(EDGE), right: area.right - scale(EDGE), ..area };
                canvas.framed(area, Round::all(scale(ROUND)), pixel, CHOSEN.1, &CHOSEN.0);
            }
            Behind::Line => {
                let middle = (area.top + area.bottom) / 2;
                let (left, right) = (area.left + scale(8), area.right - scale(8));
                canvas.fill(RECT { left, top: middle - pixel, right, bottom: middle }, &self.line[..1]);
                canvas.fill(RECT { left, top: middle, right, bottom: middle + pixel }, &self.line[1..]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(width: i32, height: i32) -> RECT {
        RECT { left: 0, top: 0, right: width, bottom: height }
    }

    #[test]
    fn the_items_of_a_menu_join_into_one_surface() {
        for gloss in [&DARK, &LIGHT] {
            let whole = gloss.surface(4, 100, 0, 100);
            let item = gloss.surface(4, 28, 40, 100);
            assert_eq!([whole.at(0, 0), whole.at(0, 99)], gloss.shades);
            assert!((0..28).all(|y| item.at(2, y) == whole.at(2, 40 + y)));
        }
    }

    #[test]
    fn a_chosen_item_is_blue_with_round_corners() {
        let plain = DARK.surface(200, 28, 0, 28);
        let mut canvas = DARK.surface(200, 28, 0, 28);
        DARK.draw_behind(&mut canvas, area(200, 28), Behind::Chosen, 96);
        assert_eq!([canvas.at(4, 0), canvas.at(100, 0)], [plain.at(4, 0), CHOSEN.1]);
        assert_eq!([canvas.at(100, 1), canvas.at(100, 26)], [CHOSEN.0[0], CHOSEN.0[2]]);
        assert_eq!(canvas.at(1, 14), plain.at(1, 14));
    }

    #[test]
    fn buttons_show_that_they_are_pressed_or_have_the_focus() {
        const ACCENT: u32 = 0x123456;
        let column = |blue, pressed, focus| {
            let mut canvas = Canvas::new(60, 30);
            let button = Button { blue, pressed, focus, round: 6 };
            DARK.draw_button(&mut canvas, area(60, 30), button, ACCENT, 96);
            [0, 1, 28].map(|y| canvas.at(30, y))
        };
        let raised = DARK.raised;
        assert_eq!(column(false, false, false), [DARK.border, raised[0], raised[2]]);
        assert_eq!(column(false, true, false), [DARK.border, raised[2], raised[0]]);
        assert_eq!(column(false, false, true), [ACCENT, raised[0], raised[2]]);
        assert_eq!(column(true, false, false), [CHOSEN.1, CHOSEN.0[0], CHOSEN.0[2]]);
        assert_eq!(column(true, false, true), [CHOSEN.1, 0xFFFFFF, 0xFFFFFF]);
    }

    #[test]
    fn a_separator_is_a_dark_and_a_bright_line() {
        let mut canvas = DARK.surface(200, 9, 0, 9);
        DARK.draw_behind(&mut canvas, area(200, 9), Behind::Line, 96);
        assert_eq!([canvas.at(100, 3), canvas.at(100, 4)], DARK.line);
        assert_ne!(canvas.at(2, 3), DARK.line[0]);
    }
}
