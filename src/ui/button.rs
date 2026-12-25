//! Turns the blue "Sign in" button on Studio's sign-in page into a purple brick.
//!
//! The button's colour is inside a file that Roblox signed. So a small window
//! with our drawing lies over it. It belongs to Studio's window, which keeps it
//! right above Studio and below everything else, and it lets the pointer through
//! to the real button. The letters are read from the real button.

use std::time::{Duration, Instant};

use anyhow::Result;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{Rectangle, Window};

use super::overlay::{Desk, Overlay};
use super::theme::BRICK;

/// Places have their name in the title. The sign-in page has only this.
const TITLE: &[u8] = b"Roblox Studio";
/// Roblox's colour for the button.
const BLUE: [u8; 3] = [51, 95, 255];
/// Far enough apart to be cheap, close enough to hit the button beside its text.
const COLUMN_STEP: usize = 48;
const HEIGHTS: std::ops::RangeInclusive<usize> = 24..=96;
const WIDTHS: std::ops::RangeInclusive<usize> = 160..=800;
const SEARCH: Duration = Duration::from_millis(500);
const FOLLOW: Duration = Duration::from_millis(50);

/// How far the brick reaches past the real button, so that no blue shows.
const REACH: usize = 5;
const STUD: usize = 5;
/// The part of the brick's side that shows below its face.
const DEPTH: usize = 4;
/// How far the face goes down when pressed. Less than `REACH`, or blue would show.
const SINK: usize = 2;
const STUDS: usize = 8;
/// Room for the light around the brick.
const GLOW: usize = 12;
/// From the window's edge to the real button.
const LEFT: usize = GLOW + REACH;
const ABOVE: usize = GLOW + STUD + REACH;

/// One sweep of light when the pointer arrives. Nothing moves by itself.
const SHINE: Duration = Duration::from_millis(450);
const FRAME: Duration = Duration::from_millis(16);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Look {
    Rest,
    Hover,
    Pressed,
}

struct Cover {
    overlay: Overlay,
    /// Size of Studio's window. The button moves when it changes.
    size: (u16, u16),
    area: Rectangle,
    /// How much of each pixel of the button is letter.
    letters: Vec<f32>,
    look: Look,
    /// When the sweep of light began.
    shine: Option<Instant>,
}

/// Runs until the display is gone. Meant for a thread of its own.
pub fn run() -> Result<()> {
    let Some(desk) = Desk::open()? else {
        return Ok(());
    };
    let mut cover: Option<Cover> = None;
    loop {
        if let Some(c) = &mut cover {
            let pause = if c.shine.is_some() { FRAME } else { FOLLOW };
            for event in desk.events(pause)? {
                match event {
                    Event::ConfigureNotify(e) if e.window == c.overlay.studio => {
                        let _ = desk.place(&c.overlay);
                    }
                    // A desktop that does not let the pointer through must not
                    // cost the button.
                    Event::ButtonPress(_) => return Ok(()),
                    _ => {}
                }
            }
            if !follow(&desk, c).unwrap_or(false) {
                desk.remove(&c.overlay)?;
                cover = None;
            }
            continue;
        }
        for studio in desk.studio_windows(|title| title == TITLE)? {
            // A window can close or be hidden at any moment. Then there is no button.
            cover = cover_button(&desk, studio).unwrap_or(None);
            if cover.is_some() {
                break;
            }
        }
        if cover.is_none() {
            std::thread::sleep(SEARCH);
        }
    }
}

fn is_blue(p: &[u8; 3]) -> bool {
    p.iter().zip(BLUE).all(|(a, b)| a.abs_diff(b) <= 4)
}

/// Roblox's white is 247, 247, 248.
fn is_letter(p: &[u8; 3]) -> bool {
    p.iter().all(|&v| v >= 240)
}

/// Start and length of the first unbroken blue run that is as high as a button.
fn button_in_column(column: &[[u8; 3]]) -> Option<(usize, usize)> {
    let mut start = 0;
    column
        .chunk_by(|a, b| is_blue(a) == is_blue(b))
        .find_map(|run| {
            let at = start;
            start += run.len();
            (is_blue(&run[0]) && HEIGHTS.contains(&run.len())).then_some((at, run.len()))
        })
}

/// The button's area in a window of this size.
fn find_button(desk: &Desk, w: Window, size: (u16, u16)) -> Result<Option<Rectangle>> {
    for column in (0..size.0).step_by(COLUMN_STEP) {
        let strip = Rectangle {
            x: column as i16,
            y: 0,
            width: 1,
            height: size.1,
        };
        let Some((top, height)) = button_in_column(&desk.pixels(w, strip)?) else {
            continue;
        };
        let middle = Rectangle {
            x: 0,
            y: (top + height / 2) as i16,
            width: size.0,
            height: 1,
        };
        let row = desk.pixels(w, middle)?;
        let (Some(left), Some(right)) = (
            row.iter().position(is_blue),
            row.iter().rposition(is_blue).map(|r| r + 1),
        ) else {
            continue;
        };
        if WIDTHS.contains(&(right - left)) {
            return Ok(Some(Rectangle {
                x: left as i16,
                y: top as i16,
                width: (right - left) as u16,
                height: height as u16,
            }));
        }
    }
    Ok(None)
}

/// How much of a pixel is white letter and not button.
fn letter_part(p: [u8; 3], button: [u8; 3]) -> f32 {
    let part = f32::from(p[0]) - f32::from(button[0]);
    (part / (247. - f32::from(button[0]))).clamp(0., 1.)
}

fn cover_button(desk: &Desk, studio: Window) -> Result<Option<Cover>> {
    let size = desk.size(studio)?;
    let Some(area) = find_button(desk, studio, size)? else {
        return Ok(None);
    };
    let picture = desk.pixels(studio, area)?;
    // Without letters there is no way to tell when the button goes away.
    if picture.iter().filter(|p| is_letter(p)).count() < 20 {
        return Ok(None);
    }
    let letters: Vec<f32> = picture.iter().map(|&p| letter_part(p, BLUE)).collect();
    let (width, height) = brick_size(area);
    let overlay = desk.cover(
        studio,
        (area.x - LEFT as i16, area.y - ABOVE as i16),
        (width as u16, height as u16),
        "restudio-button",
        false,
        &draw(
            &letters,
            area.width.into(),
            area.height.into(),
            Look::Rest,
            None,
        ),
    )?;
    Ok(Some(Cover {
        overlay,
        size,
        area,
        letters,
        look: Look::Rest,
        shine: None,
    }))
}

fn brick_size(area: Rectangle) -> (usize, usize) {
    (
        usize::from(area.width) + 2 * LEFT,
        usize::from(area.height) + ABOVE + REACH + DEPTH + GLOW,
    )
}

fn paint(desk: &Desk, c: &Cover) -> Result<()> {
    let shine = c
        .shine
        .map(|s| s.elapsed().as_secs_f32() / SHINE.as_secs_f32());
    let (width, height) = (c.area.width.into(), c.area.height.into());
    desk.paint(&c.overlay, &draw(&c.letters, width, height, c.look, shine))
}

/// Shows what the real button does. False once the button is not there any more.
fn follow(desk: &Desk, c: &mut Cover) -> Result<bool> {
    if desk.size(c.overlay.studio)? != c.size {
        return Ok(false);
    }
    let now = desk.pixels(c.overlay.studio, c.area)?;
    let whole = c.letters.iter().zip(&now).filter(|(l, _)| **l >= 0.97);
    let (kept, all) = whole.fold((0, 0), |(kept, all), (_, p)| {
        (kept + usize::from(is_letter(p)), all + 1)
    });
    if kept * 10 < all * 9 {
        return Ok(false);
    }
    // Beside the letters, half way down.
    let look = look_of(now[now.len() / 2 + usize::from(c.area.width) / 16]);
    let changed = look != c.look;
    if changed {
        // Not again when the button is let go.
        c.shine = (look == Look::Hover && c.look == Look::Rest).then(Instant::now);
        c.look = look;
    }
    if changed || c.shine.is_some() {
        if c.shine.is_some_and(|s| s.elapsed() >= SHINE) {
            c.shine = None;
        }
        paint(desk, c)?;
    }
    Ok(true)
}

fn look_of(p: [u8; 3]) -> Look {
    let light = |p: [u8; 3]| p.iter().map(|&v| i32::from(v)).sum::<i32>();
    match light(p) - light(BLUE) {
        13.. => Look::Hover,
        ..=-13 => Look::Pressed,
        _ => Look::Rest,
    }
}

/// Distance from a point to a rounded box, negative inside.
fn distance(px: f32, py: f32, [left, top, right, bottom]: [f32; 4], radius: f32) -> f32 {
    let dx = (left + radius - px).max(px - (right - radius));
    let dy = (top + radius - py).max(py - (bottom - radius));
    dx.max(0.).hypot(dy.max(0.)) + dx.max(dy).min(0.) - radius
}

/// The brick, as the premultiplied pixels the server wants. `shine` is how far
/// the sweep of light has come, from 0 to 1.
fn draw(letters: &[f32], width: usize, height: usize, look: Look, shine: Option<f32>) -> Vec<u8> {
    let (shade, light, sink) = match look {
        Look::Rest => (1., BRICK.glow, 0),
        Look::Hover => (BRICK.hover, BRICK.hover_glow, 0),
        Look::Pressed => (BRICK.pressed, BRICK.glow, SINK),
    };
    let (w, h) = (width + 2 * LEFT, height + ABOVE + REACH + DEPTH + GLOW);
    let (left, right) = (GLOW as f32, (w - GLOW) as f32);
    let top = (GLOW + STUD + sink) as f32;
    let end = (ABOVE + height + REACH) as f32;
    let whole = [left, top, right, end + DEPTH as f32];
    let front = [left, top, right, end + sink as f32];
    let pitch = (right - left) / STUDS as f32;
    let mix = |a: [f32; 3], b: [f32; 3], part: f32| -> [f32; 3] {
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
    };
    let float = |c: [u8; 3]| c.map(f32::from);
    let covered = |distance: f32| (0.5 - distance).clamp(0., 1.);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let middle = left + (((px - left) / pitch).floor() + 0.5) * pitch;
            let (l, r) = (middle - pitch / 4., middle + pitch / 4.);
            let stud = if (left..right).contains(&px) {
                covered(distance(px, py, [l, top - STUD as f32, r, top + 4.], 2.))
            } else {
                0.
            };
            let away = distance(px, py, whole, 7.);
            let face = covered(distance(px, py, front, 7.));

            let down = ((py - top) / (end - top)).clamp(0., 1.);
            let mut paint =
                mix(float(BRICK.top), float(BRICK.bottom), down).map(|v| (v * shade).min(255.));
            if let Some(at) = shine {
                // A slanted band that comes in from the left and leaves on the right.
                let band = left - 60. + (right - left + 120.) * at;
                let near = 1. - ((px + py * 0.5 - band - h as f32 / 4.).abs() / 34.).min(1.);
                paint = mix(paint, [255.; 3], near * near * BRICK.shine);
            }
            // The side of the brick, then its face and studs, then the letters.
            let mut colour = mix(float(BRICK.edge), paint, face.max(stud));
            let row = y.checked_sub(ABOVE + sink).filter(|&r| r < height);
            let column = x.checked_sub(LEFT).filter(|&c| c < width);
            if let (Some(row), Some(column)) = (row, column) {
                colour = mix(colour, float(BRICK.letter), letters[row * width + column]);
            }

            let solid = covered(away).max(stud);
            let fade = (1. - away.max(0.) / GLOW as f32).max(0.);
            let glow = (1. - solid) * light * fade * fade;
            let halo = float(BRICK.top);
            let [r, g, b]: [f32; 3] = std::array::from_fn(|i| colour[i] * solid + halo[i] * glow);
            out.extend([b, g, r, 255. * (solid + glow)].map(|v| v.round() as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: [u8; 3] = [18, 18, 21];

    #[test]
    fn letters_are_told_from_the_button_and_the_page() {
        assert_eq!(letter_part(BLUE, BLUE), 0.);
        assert_eq!(letter_part([247, 247, 248], BLUE), 1.);
        assert_eq!(letter_part(PAGE, BLUE), 0.);
        assert!((0.4..0.6).contains(&letter_part([149, 171, 251], BLUE)));
    }

    #[test]
    fn a_button_is_found_by_its_height() {
        let column = |blue: usize| {
            let mut c = vec![PAGE; 100];
            c[30..30 + blue].fill(BLUE);
            c
        };
        assert_eq!(button_in_column(&column(40)), Some((30, 40)));
        assert_eq!(button_in_column(&column(5)), None);
        assert_eq!(button_in_column(&[BLUE; 500]), None);
        assert_eq!(button_in_column(&[]), None);
    }

    #[test]
    fn the_brick_always_hides_the_whole_button() {
        let (w, h) = (320, 40);
        let full = w + 2 * LEFT;
        for look in [Look::Rest, Look::Hover, Look::Pressed] {
            let data = draw(&vec![0.; w * h], w, h, look, Some(0.5));
            // One pixel more on each side, for the button's soft edge.
            for (x, y) in (0..h + 2).flat_map(|y| (0..w + 2).map(move |x| (x, y))) {
                let at = (y + ABOVE - 1) * full + x + LEFT - 1;
                assert_eq!(data[at * 4 + 3], 255, "{look:?} {x} {y}");
            }
        }
    }

    #[test]
    fn colours_never_exceed_their_transparency() {
        let data = draw(&[1.; 200 * 40], 200, 40, Look::Hover, Some(0.3));
        assert!(
            data.as_chunks::<4>()
                .0
                .iter()
                .all(|p| p[..3].iter().all(|&v| v <= p[3]))
        );
        assert_eq!(data[3], 0, "the corner of the window is empty");
    }

    #[test]
    fn the_brick_follows_the_real_button() {
        assert_eq!(look_of(BLUE), Look::Rest);
        assert_eq!(look_of([90, 125, 255]), Look::Hover);
        assert_eq!(look_of([35, 70, 200]), Look::Pressed);
    }
}
