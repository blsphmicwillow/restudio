//! The colour wheel, and a small Studio that shows the chosen colours at once.
//! Around the wheel goes the hue, from the middle outwards the strength.

use std::f32::consts::TAU;
use std::sync::{Arc, LazyLock};

use gpui::{
    Bounds, Div, Image, ImageFormat, IntoElement, ParentElement, Pixels, Point, Rgba, Styled,
    canvas, div, img, px, rgb, white,
};
use restudio::colours::{self, from_hsl, to_hsl};
use restudio::config::{Colour, Panels};

use super::theme::{self, Theme};

/// Bright enough to tell every hue apart. Studio's own brightness is kept anyway.
const LIGHTNESS: f32 = 0.58;
/// Sharp on screens with twice the pixels too.
const DOTS: usize = 320;

static PICTURE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    let mut dots = Vec::with_capacity(DOTS * DOTS * 4);
    let half = DOTS as f32 / 2.;
    for y in 0..DOTS {
        for x in 0..DOTS {
            let (dx, dy) = (x as f32 + 0.5 - half, y as f32 + 0.5 - half);
            let solid = (half - dx.hypot(dy)).clamp(0., 1.);
            dots.extend(colour_at(dx / half, dy / half).0);
            dots.push((solid * 255.) as u8);
        }
    }
    let mut file = Vec::new();
    let mut png = png::Encoder::new(&mut file, DOTS as u32, DOTS as u32);
    png.set_color(png::ColorType::Rgba);
    png.write_header()
        .and_then(|mut w| w.write_image_data(&dots))
        .expect("a picture in memory can be written");
    Arc::new(Image::from_bytes(ImageFormat::Png, file))
});

/// The colour at a place on the wheel, where the edge is 1 from the middle.
/// Outside, the nearest one.
fn colour_at(x: f32, y: f32) -> Colour {
    from_hsl(
        (y.atan2(x) / TAU).rem_euclid(1.),
        x.hypot(y).min(1.),
        LIGHTNESS,
    )
}

fn place_of(colour: Colour) -> (f32, f32) {
    let (hue, strength, _) = to_hsl(colour);
    let (y, x) = (hue * TAU).sin_cos();
    (x * strength, y * strength)
}

/// The colour under the pointer.
pub fn pointed(wheel: Bounds<Pixels>, at: Point<Pixels>) -> Colour {
    let middle = wheel.center();
    let half = f32::from(wheel.size.width).max(1.) / 2.;
    colour_at(
        f32::from(at.x - middle.x) / half,
        f32::from(at.y - middle.y) / half,
    )
}

/// The colour a step further around, or outwards.
pub fn nudged(colour: Colour, around: f32, outwards: f32) -> Colour {
    let (hue, strength, _) = to_hsl(colour);
    from_hsl(
        (hue + around).rem_euclid(1.),
        (strength + outwards).clamp(0., 1.),
        LIGHTNESS,
    )
}

fn paint(c: Colour) -> Rgba {
    let [r, g, b] = c.0.map(u32::from);
    rgb(r << 16 | g << 8 | b)
}

pub fn wheel(colour: Colour, drawn: impl Fn(Bounds<Pixels>) + 'static) -> Div {
    let half = theme::WHEEL / 2.;
    let (x, y) = place_of(colour);
    let knob = theme::SWATCH;
    div()
        .relative()
        .size(theme::WHEEL)
        .child(img(PICTURE.clone()).size_full())
        .child(
            canvas(move |b, _, _| drawn(b), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .left(half + half * x - knob / 2.)
                .top(half + half * y - knob / 2.)
                .size(knob)
                .rounded_full()
                .border_2()
                .border_color(white())
                .bg(paint(colour)),
        )
}

/// Studio in small, in the colours it gets.
pub fn preview(accent: Colour, panels: Panels, t: Theme) -> impl IntoElement {
    let studio = |c: [u8; 3]| paint(colours::change(Colour(c), accent, panels));
    let [ground, panel, edge] = theme::STUDIO_GREYS.map(studio);
    let button = studio(Colour::ROBLOX.0);
    let line = |width: f32| {
        div()
            .h(px(4.))
            .w(px(width))
            .rounded_full()
            .bg(paint(Colour(theme::STUDIO_TEXT)))
    };
    let side = || {
        div()
            .w(px(64.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(7.))
            .bg(panel)
    };
    div()
        .h(theme::WHEEL)
        .w(px(300.))
        .flex_none()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(theme::RADIUS)
        .border_1()
        .border_color(t.line)
        .bg(ground)
        .child(
            div()
                .h(px(22.))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .children([18., 14., 20.].map(line)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .gap(px(2.))
                .bg(edge)
                .child(
                    side()
                        .child(line(30.))
                        .child(line(40.))
                        .child(div().h(px(14.)).rounded(px(3.)).bg(button)),
                )
                .child(div().flex_1().bg(paint(Colour(theme::STUDIO_SKY))))
                .child(side().children([36., 28., 42., 24.].map(line)))
                .border_t_2()
                .border_color(edge),
        )
        .child(div().h(px(16.)).bg(panel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_knob_sits_on_its_own_colour() {
        for (_, colour) in theme::ACCENTS {
            let (x, y) = place_of(colour);
            let (hue, strength, _) = to_hsl(colour);
            let (found, found_strength, _) = to_hsl(colour_at(x, y));
            let apart = (hue - found).abs().min(1. - (hue - found).abs());
            assert!(apart < 0.01, "{colour}");
            assert!((strength - found_strength).abs() < 0.02, "{colour}");
        }
    }

    #[test]
    fn dragging_past_the_edge_keeps_the_hue() {
        assert_eq!(colour_at(3., 3.), colour_at(0.7072, 0.7072));
    }

    #[test]
    fn the_wheel_can_be_drawn() {
        assert!(PICTURE.bytes.starts_with(b"\x89PNG"));
    }
}
