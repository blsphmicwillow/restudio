//! Adds "ReStudio" to Studio's menu bar, after the last menu if there is room. Studio has no way
//! to add a menu, so this is a small window of ours over the empty part of the
//! bar. A click opens ReStudio's settings.

use std::process::Command;
use std::time::Duration;

use anyhow::Result;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::Rectangle;

use super::overlay::{Desk, Overlay};
use super::theme::MENU;

/// How much of each pixel is letter: "ReStudio" in Rubik at the size of the bar.
/// shortcut: drawn for normal scaling, draw it again when Wine's scale changes.
const WORD: &[u8] = include_bytes!("../../assets/menu.png");
const TITLE: &[u8] = b"Roblox Studio";
/// The part of Studio's window the menus are in, below the window's own edge.
const TOP: i16 = 4;
const DEPTH: u16 = 30;
const HEIGHT: u16 = 24;
/// The row of our picture that its letters stand on.
const BASE: i16 = 16;
/// Letters are closer together than this, and menus further apart.
const WORD_GAP: usize = 10;
/// The logo, File, Plugins and Help on the start page. Places have more menus,
/// and Studio's other windows have none.
const LEAST: usize = 4;
/// Between a word and the edge of its lit area.
const SIDE: usize = 10;
const SEARCH: Duration = Duration::from_millis(500);

struct Item {
    overlay: Overlay,
    /// Size of Studio's window. The bar may change with it.
    studio_size: (u16, u16),
    /// Pixels that belong to the menus' letters.
    letters: Vec<usize>,
}

/// Runs until the display is gone. Meant for a thread of its own.
pub fn run() -> Result<()> {
    let Some(desk) = Desk::open()? else {
        return Ok(());
    };
    let word = Word::load()?;
    let mut items: Vec<Item> = Vec::new();
    loop {
        for event in desk.events(SEARCH)? {
            for Item { overlay: o, .. } in &items {
                // Studio can close at any moment. The check below notices.
                let _ = match &event {
                    Event::ConfigureNotify(e) if e.window == o.studio => desk.place(o),
                    Event::EnterNotify(e) if e.event == o.window => desk.paint(o, &word.draw(true)),
                    Event::LeaveNotify(e) if e.event == o.window => {
                        desk.paint(o, &word.draw(false))
                    }
                    Event::ButtonPress(e) if e.event == o.window && e.detail == 1 => {
                        open_settings()
                    }
                    _ => Ok(()),
                };
            }
        }
        items.retain(|i| {
            let there = still_there(&desk, i).unwrap_or(false);
            if !there {
                let _ = desk.remove(&i.overlay);
            }
            there
        });
        for studio in desk.studio_windows(|title| title.ends_with(TITLE))? {
            if items.iter().all(|i| i.overlay.studio != studio)
                && let Ok(Some(item)) = add(&desk, studio, &word)
            {
                items.push(item);
            }
        }
    }
}

fn open_settings() -> Result<()> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg("settings")
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

fn bar(studio_size: (u16, u16)) -> Rectangle {
    Rectangle {
        x: 0,
        y: TOP,
        width: studio_size.0,
        height: DEPTH,
    }
}

fn is_letter(p: &[u8; 3]) -> bool {
    p.iter().all(|&v| v >= 110)
}

/// A menu that is open or lit keeps its letters.
fn still_there(desk: &Desk, i: &Item) -> Result<bool> {
    if desk.size(i.overlay.studio)? != i.studio_size {
        return Ok(false);
    }
    let now = desk.pixels(i.overlay.studio, bar(i.studio_size))?;
    let kept = i.letters.iter().filter(|&&at| is_letter(&now[at])).count();
    Ok(kept * 10 >= i.letters.len() * 7)
}

/// Where the word before the first gap of at least `needed` ends: the last menu,
/// or the title when it leaves too little room.
fn free_place(bar: &[[u8; 3]], width: usize, needed: usize) -> Option<usize> {
    let inked: Vec<usize> = (0..width)
        .filter(|&x| bar.iter().skip(x).step_by(width).any(is_letter))
        .collect();
    let mut words = 0;
    for (n, &x) in inked.iter().enumerate() {
        let gap = inked.get(n + 1).unwrap_or(&width) - x;
        words += usize::from(gap >= WORD_GAP);
        if gap > needed {
            return (words >= LEAST).then_some(x + 1);
        }
    }
    None
}

/// The last row of the first word after the logo.
fn foot_of_second_word(bar: &[[u8; 3]], width: usize) -> Option<usize> {
    let inked = |x: &usize| bar.iter().skip(*x).step_by(width).any(is_letter);
    let columns: Vec<usize> = (0..width).filter(inked).collect();
    let word = columns.chunk_by(|a, b| b - a < WORD_GAP).nth(1)?;
    let (from, to) = (*word.first()?, *word.last()?);
    bar.chunks_exact(width)
        .rposition(|row| row[from..=to].iter().any(is_letter))
}

fn add(desk: &Desk, studio: u32, word: &Word) -> Result<Option<Item>> {
    let studio_size = desk.size(studio)?;
    let area = bar(studio_size);
    let picture = desk.pixels(studio, area)?;
    let width = usize::from(area.width);
    let size = (word.width + 2 * SIDE, usize::from(HEIGHT));
    let Some(end) = free_place(&picture, width, size.0 + 2 * SIDE) else {
        return Ok(None);
    };
    // "File" stands on the line. "Plugins" and the title reach below it.
    let Some(base) = foot_of_second_word(&picture, width) else {
        return Ok(None);
    };
    let letters = (0..picture.len())
        .filter(|at| at % width < end && is_letter(&picture[*at]))
        .collect();
    let overlay = desk.cover(
        studio,
        ((end + SIDE) as i16, TOP + base as i16 - BASE),
        (size.0 as u16, HEIGHT),
        "restudio-menu",
        true,
        &word.draw(false),
    )?;
    Ok(Some(Item {
        overlay,
        studio_size,
        letters,
    }))
}

struct Word {
    width: usize,
    /// As high as the bar.
    letters: Vec<u8>,
}

impl Word {
    fn load() -> Result<Self> {
        let mut picture = png::Decoder::new(std::io::Cursor::new(WORD)).read_info()?;
        let (width, height) = picture.info().size();
        anyhow::ensure!(height == u32::from(HEIGHT), "the word does not fit the bar");
        let mut letters = vec![0; (width * height) as usize];
        picture.next_frame(&mut letters)?;
        Ok(Self {
            width: width as usize,
            letters,
        })
    }

    /// Solid, because a click only lands on what is there.
    fn draw(&self, lit: bool) -> Vec<u8> {
        let ground = if lit { MENU.lit } else { MENU.ground };
        self.letters
            .chunks_exact(self.width)
            .flat_map(|row| {
                let side = [0; SIDE];
                side.into_iter().chain(row.iter().copied()).chain(side)
            })
            .flat_map(|part| {
                let part = f32::from(part) / 255.;
                let mix = |i: usize| {
                    let (a, b) = (f32::from(ground[i]), f32::from(MENU.text[i]));
                    (a + (b - a) * part).round() as u8
                };
                [mix(2), mix(1), mix(0), 255]
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(words: &[(usize, usize)], width: usize) -> Vec<[u8; 3]> {
        let mut bar = vec![[18, 18, 21]; width * 3];
        for &(from, to) in words {
            // Letters with small gaps between them.
            for x in (from..to).step_by(3) {
                bar[width + x] = [230; 3];
            }
        }
        bar
    }

    #[test]
    fn the_word_goes_after_the_last_menu() {
        let words = [
            (10, 26),
            (44, 62),
            (85, 107),
            (126, 153),
            (173, 214),
            (234, 258),
            (277, 322),
            (341, 366),
            (745, 1174),
        ];
        let bar = drawn(&words, 1300);
        assert_eq!(free_place(&bar, 1300, 92), Some(366));
        assert_eq!(foot_of_second_word(&bar, 1300), Some(1));
        assert_eq!(free_place(&bar, 1300, 400), None);
        // A long title is closer to the menus than the word is wide.
        let long: Vec<_> = words[..8].iter().copied().chain([(420, 900)]).collect();
        assert_eq!(free_place(&drawn(&long, 1300), 1300, 92), Some(898));
        assert_eq!(free_place(&drawn(&words[..2], 1300), 1300, 92), None);
        assert_eq!(free_place(&drawn(&[], 1300), 1300, 92), None);
    }

    #[test]
    fn the_picture_fills_the_window() {
        let word = Word::load().unwrap();
        let size = (word.width + 2 * SIDE) * usize::from(HEIGHT) * 4;
        assert_eq!(word.draw(false).len(), size);
        assert_ne!(word.draw(false), word.draw(true));
    }
}
