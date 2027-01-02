//! The glass of what is chosen, and the look of menus and lists. The glossy theme has more of it than the matte one.
use windows::Win32::Foundation::RECT;

use mdcore::settings::{Accent, Design};

use crate::canvas::{Canvas, Glass, Round, inside, mix};
use crate::theme::{DARK as DARK_THEME, LIGHT as LIGHT_THEME, Theme};

/// Colours. Several shades go from top to bottom.
#[derive(Clone, Copy)]
pub struct Gloss {
    /// The surface of a menu or an opened list.
    pub shades: [u32; 2],
    /// A raised button or field, and one that is pressed.
    pub raised: [u32; 3],
    pub pushed: [u32; 3],
    pub border: u32,
    /// The bright line along the top.
    pub shine: u32,
    /// The two lines of a separator.
    pub line: [u32; 2],
    /// Text of shortcuts, and of items that can't be chosen.
    pub muted: u32,
    pub faint: u32,
    /// What is chosen or turned on is glass in the colour that the user likes. And the text on it.
    pub glass: Glass,
    pub on_glass: u32,
    /// The rim of glass with the focus.
    pub focus: u32,
    /// The frame of anything else with the focus.
    pub accent: u32,
}

pub const DARK: Gloss = Gloss {
    shades: [0x434950, 0x2A2D32],
    raised: [0x555C65, 0x3F454C, 0x373C43],
    pushed: [0x373C43, 0x3F454C, 0x555C65],
    border: 0x14161A,
    shine: 0x5C646E,
    line: [0x1D2023, 0x4E555E],
    muted: 0xB4BCC6,
    faint: 0x848D98,
    glass: Glass {
        tint: [0x4A98FF, 0x1A56C4], body: [150, 214], reach: 11, light: 0x62A6FA, rim: [190, 150],
    },
    on_glass: 0xFFFFFF,
    focus: 0xB0D2FC,
    accent: DARK_THEME.accent,
};
pub const LIGHT: Gloss = Gloss {
    shades: [0xFFFFFF, 0xE0E4EA],
    raised: [0xFFFFFF, 0xF1F3F6, 0xE2E6EB],
    pushed: [0xE2E6EB, 0xF1F3F6, 0xFFFFFF],
    border: 0x9DA5B0,
    shine: 0xFFFFFF,
    line: [0xBCC3CD, 0xFFFFFF],
    muted: 0x59636E,
    faint: 0x8F98A3,
    glass: Glass {
        tint: [0x2F80F0; 2], body: [52, 128], reach: 11, light: 0x2A6FD0, rim: [130, 180],
    },
    on_glass: 0x0B2A55,
    focus: 0x0B2A55,
    accent: LIGHT_THEME.accent,
};

/// The same colour without the gloss: a surface, its border and the text on it.
#[derive(Clone, Copy)]
pub struct Flat {
    pub fill: u32,
    pub border: u32,
    pub text: u32,
}

impl Flat {
    pub fn new(theme: &Theme, accent: Accent) -> Flat {
        match (accent, theme.dark) {
            // The gold of the logo, which is softer than that of the glass.
            (Accent::Gold, true) => Flat { fill: 0x453B34, border: 0xB08A68, text: 0xFBD2B1 },
            (Accent::Gold, false) => Flat { fill: 0xFCEBDC, border: 0xC07F40, text: 0x7A4310 },
            (_, true) => {
                let ([middle, _, light], box_colour) = (on_dark(accent), 0x30343A);
                Flat {
                    fill: mix(box_colour, middle, 56),
                    border: mix(box_colour, light, 160),
                    text: mix(light, 0xFFFFFF, 150),
                }
            }
            (_, false) => {
                let [tint, border, text] = on_light(accent);
                Flat { fill: mix(0xF4F7FB, tint, 40), border, text }
            }
        }
    }
}

/// Glass in the dark theme: its middle, its edges and its rim.
fn on_dark(accent: Accent) -> [u32; 3] {
    match accent {
        Accent::Blue => [0x4A98FF, 0x1A56C4, 0x62A6FA],
        Accent::Teal => [0x22A89E, 0x0B6A66, 0x4CC4B8],
        Accent::Green => [0x38A84A, 0x1B702A, 0x6CCB78],
        Accent::Gold => [0xC08A18, 0x85580A, 0xEDBB55],
        Accent::Orange => [0xEE7434, 0xAE420E, 0xFFA273],
        Accent::Rose => [0xF24E92, 0xB02060, 0xFF8DB8],
        Accent::Purple => [0xA27CFF, 0x5F36C4, 0xB99CFF],
        Accent::Graphite => [0x8492A3, 0x4C5764, 0xB4C0CD],
    }
}

/// Glass in the light theme: its colour, its rim and the text on it.
fn on_light(accent: Accent) -> [u32; 3] {
    match accent {
        Accent::Blue => [0x2F80F0, 0x2A6FD0, 0x0B2A55],
        Accent::Teal => [0x16A79B, 0x12857C, 0x06302D],
        Accent::Green => [0x3BAA4A, 0x2E8A3B, 0x0C3314],
        Accent::Gold => [0xE8A91C, 0xB98212, 0x3F2A02],
        Accent::Orange => [0xF47A34, 0xCC5A18, 0x4A1C04],
        Accent::Rose => [0xEE4C8B, 0xCB3470, 0x4E0A28],
        Accent::Purple => [0x8A5CF0, 0x7446D8, 0x2A1160],
        Accent::Graphite => [0x5D6C80, 0x56657A, 0x1D2630],
    }
}

/// Clear glass for what is under the mouse in the matte toolbar, which only has to be noticed.
pub fn clear(theme: &Theme, dpi: i32) -> Glass {
    let glass = if theme.dark {
        Glass { tint: [0x9AA6B4, 0x5E6A78], body: [44, 84], reach: 11, light: 0xB4C0CD, rim: [96, 56] }
    } else {
        Glass { tint: [0x6F8196; 2], body: [28, 66], reach: 11, light: 0x64788F, rim: [90, 120] }
    };
    Glass { reach: (glass.reach * dpi / 96).max(1), ..glass }
}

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
    /// Of glass, like a chosen item.
    pub is_glass: bool,
    pub pressed: bool,
    pub focus: bool,
    /// How round it is, at 96 dots per inch.
    pub round: i32,
}

/// How far the light around a field with the focus reaches, and how round a field is, at 96 dots per inch.
pub const GLOW: i32 = 3;
pub const FIELD_ROUND: i32 = 6;

/// A field to write in, or one that opens a list.
#[derive(Clone, Copy)]
pub struct Field<'a> {
    pub frame: u32,
    /// Whether there is light around it, as it has the focus.
    pub has_glow: bool,
    pub fill: &'a [u32],
    /// How many pixels the shadow along its upper edge has. It must not reach the text.
    pub shadow: i32,
}

/// The frame of a field without the focus. It has to be seen on every surface.
pub fn field_border(theme: &Theme) -> u32 {
    mix(theme.border, theme.faint, 192)
}

/// How wide the frame of a field is, in pixels.
pub fn field_line(dpi: i32) -> i32 {
    ((3 * dpi + 96) / 192).max(1)
}

impl Gloss {
    pub fn of(design: Design, theme: &Theme, accent: Accent) -> Gloss {
        match design {
            Design::Glossy => Gloss::new(theme, accent),
            Design::Matte => Gloss::soft(theme, accent),
        }
    }

    pub fn new(theme: &Theme, accent: Accent) -> Gloss {
        let all = if theme.dark { DARK } else { LIGHT };
        if accent == Accent::Blue {
            return all;
        }
        if theme.dark {
            let [middle, edge, light] = on_dark(accent);
            let glass = Glass { tint: [middle, edge], light, ..all.glass };
            Gloss { glass, focus: mix(light, 0xFFFFFF, 128), accent: light, ..all }
        } else {
            let [tint, light, text] = on_light(accent);
            let glass = Glass { tint: [tint; 2], light, ..all.glass };
            Gloss { glass, on_glass: text, focus: text, accent: light, ..all }
        }
    }

    /// For matte: surfaces are even, and the glass has less colour and light.
    pub fn soft(theme: &Theme, accent: Accent) -> Gloss {
        let [middle, edge, light] = match (accent, theme.dark) {
            (Accent::Gold, true) => [0xC89A74, 0x55391F, 0xE2B68F],
            (Accent::Gold, false) => [0xF0A259, 0xF0A259, 0xC07F40],
            (_, true) => {
                // On an even surface, the edges have to be deeper to be seen.
                let [middle, edge, light] = on_dark(accent);
                [middle, mix(edge, 0, 72), light]
            }
            (_, false) => {
                let [tint, light, _] = on_light(accent);
                [tint, tint, light]
            }
        };
        let (body, rim) = if theme.dark { ([112, 172], [168, 84]) } else { ([34, 88], [110, 150]) };
        let Flat { border, text, .. } = Flat::new(theme, accent);
        let text = if theme.dark { mix(text, 0xFFFFFF, 72) } else { text };
        Gloss {
            shades: [theme.bar; 2],
            raised: [theme.bar; 3],
            pushed: [theme.hover; 3],
            border: theme.border,
            shine: theme.bar,
            line: [theme.border, theme.bar],
            muted: theme.muted,
            faint: theme.faint,
            glass: Glass { tint: [middle, edge], body, reach: 11, light, rim },
            on_glass: text,
            focus: text,
            accent: border,
        }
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

    pub fn draw_button(&self, canvas: &mut Canvas, area: RECT, button: Button, dpi: i32) {
        let pixel = (dpi / 96).max(1);
        let round = Round::all(button.round * dpi / 96);
        if button.is_glass {
            return self.lay_glass(canvas, area, round, button.pressed, button.focus, dpi);
        }
        let shades = if button.pressed { self.pushed } else { self.raised };
        canvas.framed(area, round, pixel, if button.focus { self.accent } else { self.border }, &shades);
    }

    /// Draws a field that is let into the surface.
    pub fn draw_field(&self, canvas: &mut Canvas, area: RECT, field: Field, theme: &Theme, dpi: i32) {
        let (line, radius) = (field_line(dpi), FIELD_ROUND * dpi / 96);
        if field.has_glow {
            // The shapes lie on each other, so there is the most light at the frame.
            let steps = (GLOW * dpi / 96).max(1);
            for step in 1..=steps {
                canvas.shape(inside(area, -step), Round::all(radius + step), &[field.frame], (96 / steps) as u32);
            }
        } else if self.shades[0] != self.shades[1] {
            // An edge of something glossy catches the light.
            let pixel = (dpi / 96).max(1);
            let below = RECT { top: area.top + pixel, bottom: area.bottom + pixel, ..area };
            canvas.shape(below, Round::all(radius), &[self.shine], 80);
        }
        canvas.framed(area, Round::all(radius), line, field.frame, field.fill);
        let area = inside(area, line);
        for row in 0..field.shadow {
            let left = (field.shadow - row) * if theme.dark { 110 } else { 34 } / field.shadow;
            let fill = [mix(field.fill[0], 0, left as u32)];
            canvas.shape(RECT { top: area.top + row, ..area }, Round::all(radius - line), &fill, 256);
        }
        if field.shadow > 0 {
            let below = RECT { top: area.top + field.shadow, ..area };
            canvas.shape(below, Round::all(radius - line), field.fill, 256);
        }
    }

    /// Lays the glass over an area. With the focus, its rim stands out.
    pub fn lay_glass(&self, canvas: &mut Canvas, area: RECT, round: Round, pressed: bool, focus: bool, dpi: i32) {
        let mut glass = Glass { reach: (self.glass.reach * dpi / 96).max(1), ..self.glass };
        if pressed {
            // More colour, and that of the edges everywhere, as if it were pushed in.
            glass.tint[0] = glass.tint[1];
            glass.body[0] = (glass.body[0] + glass.body[1]) / 2;
            glass.rim.reverse();
        }
        if focus {
            (glass.light, glass.rim) = (self.focus, [256; 2]);
        }
        canvas.glass(area, round, (dpi / 96).max(1), &glass);
    }

    /// Makes glass stand out a little more, for the mouse on it. Its edges glow, but not its middle, where the text has
    /// to be read.
    pub fn light_up(&self, canvas: &mut Canvas, area: RECT, round: Round, dpi: i32) {
        let light = self.glass.light;
        let glass = Glass { tint: [light; 2], body: [0, 110], reach: (6 * dpi / 96).max(1), light, rim: [150; 2] };
        canvas.glass(area, round, (dpi / 96).max(1), &glass);
    }

    /// Draws what is behind the text of an item in this area.
    pub fn draw_behind(&self, canvas: &mut Canvas, area: RECT, behind: Behind, dpi: i32) {
        let scale = |size: i32| (size * dpi / 96).max(1);
        let pixel = scale(1);
        match behind {
            Behind::Nothing => {}
            Behind::Chosen => {
                let area = RECT { left: area.left + scale(EDGE), right: area.right - scale(EDGE), ..area };
                self.lay_glass(canvas, area, Round::all(scale(ROUND)), false, false, dpi);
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
    use crate::canvas::contrast;

    fn area(width: i32, height: i32) -> RECT {
        RECT { left: 0, top: 0, right: width, bottom: height }
    }

    fn all() -> Vec<Gloss> {
        let with = |theme: &Theme| Accent::ALL.map(|(_, accent)| Gloss::new(theme, accent));
        [with(&DARK_THEME), with(&LIGHT_THEME)].concat()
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
    fn a_chosen_item_is_glass_with_round_corners() {
        for gloss in [&DARK, &LIGHT] {
            let plain = gloss.surface(200, 28, 0, 28);
            let mut canvas = gloss.surface(200, 28, 0, 28);
            gloss.draw_behind(&mut canvas, area(200, 28), Behind::Chosen, 96);
            assert_eq!([canvas.at(4, 0), canvas.at(1, 14)], [plain.at(4, 0), plain.at(1, 14)]);
            let [red, blue] = [16, 0].map(|shift| canvas.at(100, 14) >> shift & 0xFF);
            assert!(blue > red + 40);
        }
    }

    #[test]
    fn glass_is_brighter_in_the_middle_and_is_deeper_at_the_edges() {
        for gloss in all() {
            let mut canvas = Canvas::new(200, 28);
            canvas.fill(area(200, 28), &[gloss.flat()]);
            gloss.lay_glass(&mut canvas, area(200, 28), Round::all(5), false, false, 96);
            let [edge, middle] = [1, 100].map(|x| canvas.at(x, 14));
            // Against black, the brighter colour stands out more.
            assert!(contrast(middle, 0) > contrast(edge, 0), "{edge:x} {middle:x}");
        }
    }

    fn soft() -> Vec<(&'static Theme, Gloss, Gloss)> {
        let with = |theme: &'static Theme| {
            Accent::ALL.map(|(_, accent)| (theme, Gloss::soft(theme, accent), Gloss::new(theme, accent)))
        };
        [with(&DARK_THEME), with(&LIGHT_THEME)].concat()
    }

    #[test]
    fn soft_glass_is_glass_with_less_colour() {
        for (theme, soft, glossy) in soft() {
            assert_eq!(soft.surface(2, 40, 0, 40).at(1, 20), theme.bar);
            assert!((0..2).all(|part| soft.glass.body[part] < glossy.glass.body[part]));
            let mut canvas = Canvas::new(200, 28);
            canvas.fill(area(200, 28), &[theme.bar]);
            soft.lay_glass(&mut canvas, area(200, 28), Round::all(5), false, false, 96);
            let [rim, edge, middle] = [0, 1, 14].map(|y| canvas.at(100, y));
            assert!(rim != edge && middle != theme.bar);
            assert!(contrast(middle, edge) >= 1.12, "{} {middle:x} {edge:x}", contrast(middle, edge));
        }
    }

    #[test]
    fn text_on_soft_glass_can_be_read() {
        for (theme, soft, _) in soft() {
            // Menus and the settings, opened lists, and the boxes of the toolbar.
            for under in [theme.bar, theme.editor, if theme.dark { 0x30343A } else { 0xF4F7FB }] {
                for (pressed, focus) in [(false, false), (true, false), (false, true)] {
                    let mut canvas = Canvas::new(200, 28);
                    canvas.fill(area(200, 28), &[under]);
                    soft.lay_glass(&mut canvas, area(200, 28), Round::all(5), pressed, focus, 96);
                    if !pressed {
                        soft.light_up(&mut canvas, area(200, 28), Round::all(5), 96);
                    }
                    let least = (6..22).map(|y| contrast(canvas.at(100, y), soft.on_glass)).fold(99.0, f32::min);
                    assert!(least >= 4.5, "{least} on {under:x}, pressed {pressed}, focus {focus}");
                }
            }
        }
    }

    #[test]
    fn frames_stand_out_from_the_editor() {
        for (gloss, editor) in [(0, DARK_THEME.editor), (1, LIGHT_THEME.editor)].iter().flat_map(|(half, editor)| {
            all().into_iter().skip(half * Accent::ALL.len()).take(Accent::ALL.len()).map(|gloss| (gloss, *editor))
        }) {
            assert!(contrast(gloss.accent, editor) >= 3.0, "{:x}", gloss.accent);
        }
    }

    #[test]
    fn flat_colours_can_be_read_too() {
        for theme in [&DARK_THEME, &LIGHT_THEME] {
            let mut fills: Vec<_> = Accent::ALL.map(|(_, accent)| {
                let Flat { fill, border, text } = Flat::new(theme, accent);
                assert!(contrast(text, fill) >= 4.5 && contrast(theme.text, fill) >= 4.5, "{accent:?}");
                assert!(contrast(border, theme.editor) >= 3.0, "{accent:?}");
                fill
            }).into();
            fills.sort();
            fills.dedup();
            assert_eq!(fills.len(), Accent::ALL.len());
        }
    }

    #[test]
    fn every_colour_looks_different() {
        let mut middles: Vec<_> = all().iter().map(|gloss| gloss.glass.tint).collect();
        middles.sort();
        middles.dedup();
        assert_eq!(middles.len(), 2 * Accent::ALL.len());
        // The tables also have the blue, which the glossy look starts with.
        assert_eq!(on_dark(Accent::Blue), [DARK.glass.tint[0], DARK.glass.tint[1], DARK.glass.light]);
        assert_eq!(on_light(Accent::Blue), [LIGHT.glass.tint[0], LIGHT.glass.light, LIGHT.on_glass]);
    }

    #[test]
    fn text_on_glass_can_be_read() {
        for gloss in all() {
            // Menus, opened lists, and buttons in the toolbar.
            for under in [&gloss.shades[..], &[gloss.flat()], &gloss.raised] {
                for (pressed, focus) in [(false, false), (true, false), (false, true)] {
                    let mut canvas = Canvas::new(200, 28);
                    canvas.fill(area(200, 28), under);
                    gloss.lay_glass(&mut canvas, area(200, 28), Round::all(5), pressed, focus, 96);
                    if !pressed {
                        gloss.light_up(&mut canvas, area(200, 28), Round::all(5), 96);
                    }
                    // Where the letters are.
                    let least = (6..22).map(|y| contrast(canvas.at(100, y), gloss.on_glass)).fold(99.0, f32::min);
                    assert!(least >= 4.5, "{least} on {under:x?}, pressed {pressed}, focus {focus}");
                }
            }
        }
    }

    #[test]
    fn glass_under_the_mouse_looks_different() {
        for (theme, soft, glossy) in soft() {
            for gloss in [soft, glossy] {
                let mut canvas = Canvas::new(60, 30);
                canvas.fill(area(60, 30), &[theme.editor]);
                gloss.lay_glass(&mut canvas, area(60, 30), Round::all(5), false, false, 96);
                let before = [0, 2, 15].map(|y| canvas.at(30, y));
                gloss.light_up(&mut canvas, area(60, 30), Round::all(5), 96);
                let after = [0, 2, 15].map(|y| canvas.at(30, y));
                assert!(contrast(before[0], after[0]) > 1.08, "{before:x?} {after:x?}");
                assert!(before[1] != after[1] && before[2] == after[2]);
            }
        }
    }

    #[test]
    fn buttons_show_that_they_are_pressed_or_have_the_focus() {
                let column = |is_glass, pressed, focus| {
            let mut canvas = Canvas::new(60, 30);
            let button = Button { is_glass, pressed, focus, round: 6 };
            DARK.draw_button(&mut canvas, area(60, 30), button, 96);
            [0, 1, 28].map(|y| canvas.at(30, y))
        };
        let raised = DARK.raised;
        assert_eq!(column(false, false, false), [DARK.border, raised[0], raised[2]]);
        assert_eq!(column(false, true, false), [DARK.border, raised[2], raised[0]]);
        assert_eq!(column(false, false, true), [DARK.accent, raised[0], raised[2]]);
        assert_eq!(column(true, false, true)[0], DARK.focus);
        assert_ne!(column(true, true, false), column(true, false, false));
    }

    #[test]
    fn a_field_can_be_seen_and_shows_where_the_keyboard_is() {
        for theme in [&DARK_THEME, &LIGHT_THEME] {
            for (gloss, dpi, line) in [
                (Gloss::new(theme, Accent::Blue), 96, 2), (Gloss::soft(theme, Accent::Gold), 144, 2),
                (Gloss::new(theme, Accent::Rose), 192, 3), (Gloss::soft(theme, Accent::Teal), 288, 5),
            ] {
                let draw = |focus| {
                    let mut canvas = Canvas::new(200, 130);
                    canvas.fill(area(200, 130), &[theme.bar]);
                    let frame = if focus { gloss.accent } else { field_border(theme) };
                    let field = Field { frame, has_glow: focus, fill: &[theme.editor], shadow: 3 };
                    gloss.draw_field(&mut canvas, inside(area(200, 130), 20), field, theme, dpi);
                    canvas
                };
                let (rest, focus) = (draw(false), draw(true));
                let border = field_border(theme);
                assert!(contrast(border, theme.editor) >= 2.0 && contrast(border, theme.bar) >= 1.7, "{border:x}");
                let across = |canvas: &Canvas, x| canvas.at(x, 65);
                for x in 20..20 + line {
                    assert_eq!([across(&rest, x), across(&focus, x)], [border, gloss.accent], "{dpi}");
                }
                assert_eq!([across(&rest, 20 + line), across(&focus, 20 + line)], [theme.editor; 2]);
                // It is let into the surface: there is a shadow along the top, but none behind the text.
                assert_ne!(rest.at(100, 20 + line), theme.editor);
                assert_eq!(rest.at(100, 20 + line + 3), theme.editor);
                // The light around it gets weaker with the distance.
                let away = |x| contrast(across(&focus, x), theme.bar);
                assert!(away(19) > away(18) && away(18) > 1.0, "{dpi}");
                assert_eq!([across(&rest, 19), across(&focus, 5)], [theme.bar; 2]);
            }
        }
    }

    #[test]
    fn a_separator_is_a_dark_and_a_bright_line() {
        let mut canvas = DARK.surface(200, 9, 0, 9);
        DARK.draw_behind(&mut canvas, area(200, 9), Behind::Line, 96);
        assert_eq!([canvas.at(100, 3), canvas.at(100, 4)], DARK.line);
        assert_ne!(canvas.at(2, 3), DARK.line[0]);
    }
}
