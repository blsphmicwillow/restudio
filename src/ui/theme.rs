//! Every colour, size and font in the interface. Change the look here.
//!
//! The greys are tinted purple and the one accent is violet, used only
//! for the main action, the current choice, and bricks an update replaced.

use gpui::{Hsla, Pixels, px, rgb};
use restudio::config::Colour;

#[derive(Clone, Copy)]
pub struct Theme {
    pub ground: Hsla,
    /// Controls and the row under the pointer.
    pub raised: Hsla,
    pub pressed: Hsla,
    pub line: Hsla,
    pub text: Hsla,
    pub quiet: Hsla,
    /// A brick kept from the version before.
    pub brick: Hsla,
    /// A brick waiting for its download.
    pub empty: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_pressed: Hsla,
    pub on_accent: Hsla,
    /// Keyboard focus. Has to stand out on the ground and on the accent.
    pub focus: Hsla,
    pub problem: Hsla,
}

/// The brick over Studio's "Sign in" button, in red, green and blue.
pub struct BrickButton {
    pub top: [u8; 3],
    pub bottom: [u8; 3],
    /// The side of the brick, seen below its face.
    pub edge: [u8; 3],
    pub letter: [u8; 3],
    /// How much lighter or darker the face gets.
    pub hover: f32,
    pub pressed: f32,
    /// Strength of the light around the brick, and of the sweep across it.
    pub glow: f32,
    pub hover_glow: f32,
    pub shine: f32,
}

pub const BRICK: BrickButton = BrickButton {
    top: [0x88, 0x48, 0xf0],
    bottom: [0x6d, 0x28, 0xd9],
    edge: [0x43, 0x16, 0x8a],
    letter: [0xff, 0xff, 0xff],
    hover: 1.1,
    pressed: 0.85,
    glow: 0.3,
    hover_glow: 0.6,
    shine: 0.35,
};

/// "ReStudio" in Studio's menu bar, in the bar's own colours.
pub struct Menu {
    pub ground: [u8; 3],
    pub lit: [u8; 3],
    pub text: [u8; 3],
}

pub const MENU: Menu = Menu {
    ground: [0x12, 0x12, 0x15],
    lit: [0x2b, 0x26, 0x38],
    text: [0xf7, 0xf7, 0xf8],
};

/// Accents to pick from for Studio itself.
pub const ACCENTS: [(&str, Colour); 7] = [
    ("Purple", Colour::PURPLE),
    ("Pink", Colour([0xdb, 0x27, 0x77])),
    ("Red", Colour([0xdc, 0x26, 0x26])),
    ("Orange", Colour([0xea, 0x58, 0x0c])),
    ("Green", Colour([0x16, 0xa3, 0x4a])),
    ("Teal", Colour([0x0d, 0x94, 0x88])),
    ("Roblox blue", Colour::ROBLOX),
];
pub const SWATCH: Pixels = px(18.);
pub const WHEEL: Pixels = px(160.);
/// Studio's own colours, for the small Studio in the settings: background,
/// panels, edges, text and the sky of a new place.
pub const STUDIO_GREYS: [[u8; 3]; 3] = [[0x19, 0x1a, 0x1f], [0x20, 0x22, 0x27], [0x35, 0x37, 0x41]];
pub const STUDIO_TEXT: [u8; 3] = [0xbc, 0xbe, 0xc8];
pub const STUDIO_SKY: [u8; 3] = [0x7c, 0xc8, 0xee];

pub const FONT: &str = "Rubik";
/// The first of these that is installed is used for the log.
pub const MONO: [&str; 6] = [
    "JetBrains Mono",
    "Adwaita Mono",
    "Noto Sans Mono",
    "Ubuntu Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
];

pub const TEXT: Pixels = px(15.);
pub const SMALL: Pixels = px(13.);
pub const VERSION: Pixels = px(60.);
pub const NAME: Pixels = px(34.);
pub const BUILD: Pixels = px(20.);
/// Puts the build number on the same baseline as the version.
pub const BUILD_LINE: Pixels = px(38.);

pub const GUTTER: Pixels = px(32.);
pub const BAR: Pixels = px(48.);
pub const CONTROL: Pixels = px(34.);
pub const MAIN_ACTION: Pixels = px(46.);
pub const RADIUS: Pixels = px(6.);

pub const STRIP: Pixels = px(76.);
pub const STUD: Pixels = px(5.);
pub const BRICK_GAP: Pixels = px(3.);
pub const BRICK_MIN: Pixels = px(7.);

impl Theme {
    /// Always dark, whatever the desktop says.
    pub fn new() -> Self {
        Self {
            ground: rgb(0x1d1a26).into(),
            raised: rgb(0x2b2638).into(),
            pressed: rgb(0x383148).into(),
            line: rgb(0x3d3650).into(),
            text: rgb(0xf4f1fa).into(),
            quiet: rgb(0xb0a8c0).into(),
            brick: rgb(0x625a75).into(),
            empty: rgb(0x363046).into(),
            accent: rgb(0xa374ff).into(),
            accent_hover: rgb(0xb48dff).into(),
            accent_pressed: rgb(0x9565f2).into(),
            on_accent: rgb(0x160a2b).into(),
            focus: rgb(0xffffff).into(),
            problem: rgb(0xff9b85).into(),
        }
    }
}
