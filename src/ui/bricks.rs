//! The brick strip: one brick per Studio package, wide by download size.
//! A brick fills from the bottom as its download arrives.

use gpui::{Bounds, IntoElement, Pixels, Styled, canvas, fill, point, px, size};

use super::theme::{self, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Brick {
    /// Download size in bytes.
    pub weight: u64,
    /// Whether this version brought a new copy.
    pub replaced: bool,
    /// How much of it is in place, from 0 to 1.
    pub filled: f32,
}

/// Left edge and width of each brick. Square roots keep small packages visible
/// next to ones a thousand times their size.
pub fn layout(weights: &[u64], width: f32, gap: f32, min: f32) -> Vec<(f32, f32)> {
    let n = weights.len() as f32;
    let spare = (width - gap * (n - 1.).max(0.) - min * n).max(0.);
    let total: f32 = weights.iter().map(|&w| (w as f32).sqrt()).sum();
    let mut x = 0.;
    weights
        .iter()
        .map(|&w| {
            let share = if total > 0. {
                (w as f32).sqrt() / total
            } else {
                1. / n
            };
            let brick = (x, min + spare * share);
            x += brick.1 + gap;
            brick
        })
        .collect()
}

pub fn index_at(edges: &[(f32, f32)], x: f32) -> Option<usize> {
    edges
        .iter()
        .position(|&(left, w)| (left..left + w).contains(&x))
}

pub fn edges(bricks: &[Brick], width: Pixels) -> Vec<(f32, f32)> {
    let weights: Vec<u64> = bricks.iter().map(|b| b.weight).collect();
    layout(
        &weights,
        width.into(),
        theme::BRICK_GAP.into(),
        theme::BRICK_MIN.into(),
    )
}

pub fn strip(
    bricks: Vec<Brick>,
    pointed: Option<usize>,
    theme: Theme,
    measured: impl Fn(Bounds<Pixels>) + 'static,
) -> impl IntoElement {
    canvas(
        move |bounds, _, _| measured(bounds),
        move |bounds, _, window, _| {
            let top = bounds.origin.y + theme::STUD;
            let height = bounds.size.height - theme::STUD;
            for (i, (brick, (x, w))) in bricks
                .iter()
                .zip(edges(&bricks, bounds.size.width))
                .enumerate()
            {
                let left = bounds.origin.x + px(x);
                let width = px(w);
                let mut color = if brick.replaced {
                    theme.accent
                } else {
                    theme.brick
                };
                if pointed.is_some_and(|p| p != i) {
                    color = color.opacity(0.45);
                }
                let radius = px(2.);
                if brick.filled < 1. {
                    window.paint_quad(
                        fill(
                            Bounds::new(point(left, top), size(width, height)),
                            theme.empty,
                        )
                        .corner_radii(radius),
                    );
                }
                let full = height * brick.filled.clamp(0., 1.);
                window.paint_quad(
                    fill(
                        Bounds::new(point(left, top + height - full), size(width, full)),
                        color,
                    )
                    .corner_radii(radius),
                );
                // Studs appear once the brick is in place.
                if brick.filled >= 1. {
                    let (stud, step) = (px(6.), px(12.));
                    let count = ((width - px(2.)) / step).floor().max(1.);
                    let margin = (width - step * (count - 1.) - stud) / 2.;
                    for s in 0..count as usize {
                        let x = left + margin.max(px(0.)) + step * s as f32;
                        window.paint_quad(fill(
                            Bounds::new(
                                point(x, bounds.origin.y),
                                size(stud.min(width), theme::STUD + px(1.)),
                            ),
                            color,
                        ));
                    }
                }
            }
        },
    )
    .w_full()
    .h(theme::STRIP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bricks_fill_the_width_and_stay_in_order() {
        let e = layout(&[1, 129_000_000, 4_807, 0], 800., 3., 7.);
        let (x, w) = *e.last().unwrap();
        assert!((x + w - 800.).abs() < 0.01);
        assert!(e.iter().all(|&(_, w)| w >= 7.));
        assert!(e.windows(2).all(|p| p[1].0 > p[0].0 + p[0].1));
    }

    #[test]
    fn nothing_is_drawn_for_an_empty_version() {
        assert!(layout(&[], 800., 3., 7.).is_empty());
    }

    #[test]
    fn the_pointer_finds_a_brick_but_not_a_gap() {
        let e = [(0., 10.), (13., 10.)];
        assert_eq!(index_at(&e, 5.), Some(0));
        assert_eq!(index_at(&e, 11.), None);
        assert_eq!(index_at(&e, 13.), Some(1));
    }
}
