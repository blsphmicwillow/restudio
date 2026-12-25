//! Studio's own colours. Roblox packs its two themes into Studio's program and
//! names them `:/Platform/...`, where the colon means "inside this program".
//! With a dot in its place Studio reads them from its folder instead, where they
//! can be changed. Those two characters are all that differs from Roblox's file.

use std::fs;
use std::io::Read;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use flate2::read::ZlibDecoder;

use crate::config::{Colour, Config, Panels};
use crate::store::write_atomic;

const THEMES: [&str; 2] = ["Light", "Dark"];
/// Roblox's own themes, kept to start from. Written last, so while they are
/// missing the work was never finished.
const ORIGINALS: &str = "restudio-themes";

fn inside(theme: &str) -> String {
    format!("Platform/Base/QtUI/themes/Foundation{theme}Theme.json")
}

/// Gives Studio the chosen colours. Studio must be closed.
pub fn apply(program: &Path, config: &Config) -> Result<()> {
    let studio = program.parent().context("Studio has no folder")?;
    let original = |theme: &str| studio.join(ORIGINALS).join(format!("{theme}.json"));
    let change = |text: &str, theme: &str| {
        let panels = if theme == "Dark" {
            config.panels
        } else {
            Panels::Grey
        };
        recolour(text, config.accent, panels)
    };
    if THEMES.iter().all(|t| original(t).is_file()) {
        for theme in THEMES {
            let text = change(&fs::read_to_string(original(theme))?, theme);
            write_atomic(&studio.join(inside(theme)), text.as_bytes())?;
        }
        return Ok(());
    }
    // Someone who wants Roblox's colours keeps Roblox's file as it is.
    if config.accent == Colour::ROBLOX && config.panels == Panels::Grey {
        return Ok(());
    }
    let mut bytes = fs::read(program)?;
    let mut found = Vec::new();
    for theme in THEMES {
        found.push((theme, unpack(&bytes, theme)?));
        look_outside(&mut bytes, theme)?;
    }
    for (theme, text) in &found {
        write_atomic(&studio.join(inside(theme)), change(text, theme).as_bytes())?;
    }
    write_atomic(program, &bytes)?;
    for (theme, text) in &found {
        write_atomic(&original(theme), text.as_bytes())?;
    }
    Ok(())
}

/// Finds a theme among the packed files: its size, then zlib data.
fn unpack(program: &[u8], theme: &str) -> Result<String> {
    let start = format!("\"Name\": \"{theme}\"");
    for at in 4..program.len().saturating_sub(2) {
        if program[at] != 0x78 || ![0x01, 0x9c, 0xda].contains(&program[at + 1]) {
            continue;
        }
        let size = u32::from_be_bytes(program[at - 4..at].try_into()?);
        if !(100..1_000_000).contains(&size) {
            continue;
        }
        let mut data = ZlibDecoder::new(&program[at..]);
        let mut head = [0; 40];
        if data.read_exact(&mut head).is_err() || !String::from_utf8_lossy(&head).contains(&start) {
            continue;
        }
        let mut text = String::from_utf8(head.to_vec())?;
        data.take(size.into()).read_to_string(&mut text)?;
        ensure!(text.len() == size as usize, "the {theme} theme is damaged");
        serde_json::from_str::<serde_json::Value>(&text)?;
        return Ok(text);
    }
    anyhow::bail!("this Studio has no {theme} theme where it used to be")
}

fn look_outside(program: &mut [u8], theme: &str) -> Result<()> {
    let name = format!("/{}\0", inside(theme));
    let places: Vec<usize> = program
        .windows(name.len())
        .enumerate()
        .filter(|(_, w)| w[0] == b'/' && *w == name.as_bytes())
        .map(|(at, _)| at)
        .collect();
    let [at] = places[..] else {
        anyhow::bail!("the {theme} theme is named {} times", places.len());
    };
    // Already a dot when an update reused this file from the version before.
    ensure!(
        at > 0 && b":.".contains(&program[at - 1]),
        "unknown theme name"
    );
    program[at - 1] = b'.';
    Ok(())
}

/// Changes the blues to the accent, and the dark greys to the chosen panels.
fn recolour(theme: &str, accent: Colour, panels: Panels) -> String {
    let mut out = String::with_capacity(theme.len());
    let mut code = false;
    for line in theme.split_inclusive('\n') {
        let key = line.trim_start();
        if key.starts_with("\"Presets\"") {
            code = true;
        } else if key.starts_with("\"Colors\"") {
            code = false;
        }
        // Colours of code are chosen in Studio's own settings.
        let words = code
            && ![
                "\"Hint\"",
                "\"SelectionBackground\"",
                "\"MenuSelectedBackground\"",
            ]
            .iter()
            .any(|k| key.starts_with(k));
        match line.split_once("\"#") {
            Some((before, rest)) if !words => {
                let (value, after) = rest.split_once('"').unwrap_or((rest, ""));
                // Eight digits start with the transparency.
                let cut = value.len().saturating_sub(6);
                let new = value
                    .get(cut..)
                    .filter(|_| cut == 0 || cut == 2)
                    .and_then(|v| format!("#{v}").parse::<Colour>().ok())
                    .map(|c| change(c, accent, panels));
                match new {
                    Some(c) => {
                        out += &format!(
                            "{before}\"#{}{}\"{after}",
                            &value[..cut],
                            &c.to_string()[1..]
                        );
                    }
                    None => out += line,
                }
            }
            _ => out += line,
        }
    }
    out
}

/// What one of Studio's colours becomes.
pub fn change(colour: Colour, accent: Colour, panels: Panels) -> Colour {
    let (hue, saturation, lightness) = to_hsl(colour);
    let (accent_hue, accent_saturation, _) = to_hsl(accent);
    let spread = colour.0.iter().max().unwrap() - colour.0.iter().min().unwrap();
    if saturation >= 0.5 && (0.52..0.70).contains(&hue) && spread > 25 {
        if accent == Colour::ROBLOX {
            return colour;
        }
        // As bright as the blue was, so the text on it stays as readable.
        let wanted = luminance(colour);
        let (mut low, mut high) = (0., 1.);
        for _ in 0..16 {
            let middle = (low + high) / 2.;
            if luminance(from_hsl(accent_hue, accent_saturation, middle)) < wanted {
                low = middle;
            } else {
                high = middle;
            }
        }
        return from_hsl(accent_hue, accent_saturation, (low + high) / 2.);
    }
    if spread <= 25 && lightness > 0. && lightness < 0.35 {
        return match panels {
            Panels::Grey => colour,
            Panels::Tinted => from_hsl(accent_hue, accent_saturation.min(0.22), lightness),
            Panels::Black => from_hsl(hue, saturation, lightness * 0.5),
        };
    }
    colour
}

fn luminance(c: Colour) -> f32 {
    let [r, g, b] = c.0.map(|v| {
        let v = f32::from(v) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// Hue, saturation and lightness, each from 0 to 1.
pub fn to_hsl(c: Colour) -> (f32, f32, f32) {
    let [r, g, b] = c.0.map(|v| f32::from(v) / 255.);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (lightness, d) = ((max + min) / 2., max - min);
    if d == 0. {
        return (0., 0., lightness);
    }
    let hue = if max == r {
        ((g - b) / d).rem_euclid(6.)
    } else if max == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    (hue / 6., d / (1. - (2. * lightness - 1.).abs()), lightness)
}

pub fn from_hsl(hue: f32, saturation: f32, lightness: f32) -> Colour {
    let reach = saturation * lightness.min(1. - lightness);
    Colour([0., 8., 4.].map(|n| {
        let k = (n + hue * 12.) % 12.;
        let v = lightness - reach * (k - 3.).min(9. - k).clamp(-1., 1.);
        (v * 255.).round() as u8
    }))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    fn theme(name: &str) -> String {
        format!(
            "{{\n    \"Name\": \"{name}\",\n    \"Presets\": {{\n        \"Type\": \"#528BFF\",\n        \
             \"Hint\": \"#335FFF\"\n    }},\n    \"Colors\": {{\n        \"Main\": \"#335FFF\",\n        \
             \"Clear\": \"#FF00A2FF\",\n        \"Panel\": \"#202227\",\n        \"Error\": \"#DF281F\",\n        \
             \"Typo\": \"#FFFFFFF\"\n    }}\n}}\n"
        )
    }

    fn program() -> Vec<u8> {
        let mut out = b"MZ code \x78\x9c more code".to_vec();
        for name in THEMES {
            let text = theme(name);
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
            z.write_all(text.as_bytes()).unwrap();
            out.extend((text.len() as u32).to_be_bytes());
            out.extend(z.finish().unwrap());
        }
        for name in THEMES {
            out.extend(format!("\0:/{}\0", inside(name)).bytes());
        }
        out
    }

    #[test]
    fn only_two_characters_of_studio_change() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Studio.exe");
        let dark = dir.path().join(inside("Dark"));
        fs::write(&exe, program()).unwrap();

        let mut config = Config {
            accent: Colour::ROBLOX,
            panels: Panels::Grey,
            ..Default::default()
        };
        apply(&exe, &config).unwrap();
        assert_eq!(
            fs::read(&exe).unwrap(),
            program(),
            "Roblox's colours need no change"
        );

        apply(&exe, &Config::default()).unwrap();
        let changed = fs::read(&exe).unwrap();
        let differ: Vec<_> = changed
            .iter()
            .zip(program())
            .filter(|(a, b)| **a != *b)
            .collect();
        assert_eq!(
            (changed.len(), differ),
            (program().len(), vec![(&b'.', b':'); 2])
        );
        assert_ne!(fs::read_to_string(&dark).unwrap(), theme("Dark"));

        // An update may reuse the changed file without the themes beside it.
        fs::remove_dir_all(dir.path().join(ORIGINALS)).unwrap();
        apply(&exe, &Config::default()).unwrap();
        assert_eq!(fs::read(&exe).unwrap(), changed);

        config.panels = Panels::Grey;
        apply(&exe, &config).unwrap();
        assert_eq!(
            fs::read_to_string(&dark).unwrap(),
            theme("Dark"),
            "and back again"
        );
    }

    #[test]
    fn a_studio_without_the_themes_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("Studio.exe");
        fs::write(&exe, b"something new").unwrap();
        assert!(apply(&exe, &Config::default()).is_err());
        assert_eq!(fs::read(&exe).unwrap(), b"something new");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn blue_becomes_the_accent_and_the_rest_stays() {
        let out = recolour(&theme("Dark"), "#7c3aed".parse().unwrap(), Panels::Grey);
        assert!(
            out.contains("\"Type\": \"#528BFF\""),
            "code keeps its colours"
        );
        assert_eq!(out.matches("#335FFF").count(), 0, "{out}");
        assert!(!out.contains("00A2FF") && out.contains("\"Clear\": \"#FF"));
        for same in ["#202227", "#DF281F", "#FFFFFFF"] {
            assert!(out.contains(same), "{same}");
        }
        serde_json::from_str::<serde_json::Value>(&out).unwrap();
    }

    #[test]
    fn text_on_the_accent_stays_readable() {
        let blue = luminance(Colour::ROBLOX);
        for accent in ["#7c3aed", "#e11d48", "#16a34a", "#facc15", "#808080"] {
            let new = change(Colour::ROBLOX, accent.parse().unwrap(), Panels::Grey);
            assert!((luminance(new) - blue).abs() < 0.01, "{accent} gave {new}");
        }
    }
}
