//! Turns "Studio" into "ReStudio" in the logo on Studio's sign-in page.
//!
//! The picture is made from the one Roblox shipped: its logo and its "Studio"
//! are kept as they are, and "Re" goes into the gap between them. The picture
//! behind the page turns from blue to purple.

use anyhow::{Context, Result, bail, ensure};

/// "Re" in Light, white on black, cut to its capital height.
const RE: &[u8] = include_bytes!("../assets/re.png");
/// Marks our pictures, so that they are not changed twice.
const MARK: (&str, &str) = ("Software", "ReStudio");
/// Drawn at twice the size for sharp screens.
const SCALE: usize = 2;

/// An alpha channel. The logo is one colour, so this is all that varies.
struct Mask {
    width: usize,
    height: usize,
    alpha: Vec<u8>,
}

impl Mask {
    fn at(&self, x: isize, y: isize) -> f32 {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return 0.;
        }
        f32::from(self.alpha[y as usize * self.width + x as usize])
    }

    /// The mean over the square of side `size` around a point.
    fn sample(&self, x: f32, y: f32, size: f32) -> f32 {
        const STEPS: usize = 4;
        let mut sum = 0.;
        for i in 0..STEPS * STEPS {
            let offset = |n: usize| ((n as f32 + 0.5) / STEPS as f32 - 0.5) * size - 0.5;
            let (px, py) = (x + offset(i % STEPS), y + offset(i / STEPS));
            let (fx, fy) = (px - px.floor(), py - py.floor());
            let (ix, iy) = (px.floor() as isize, py.floor() as isize);
            let top = self.at(ix, iy) * (1. - fx) + self.at(ix + 1, iy) * fx;
            let low = self.at(ix, iy + 1) * (1. - fx) + self.at(ix + 1, iy + 1) * fx;
            sum += top * (1. - fy) + low * fy;
        }
        sum / (STEPS * STEPS) as f32
    }

    /// Whether a column has anything to see.
    fn inked(&self, x: usize) -> bool {
        (0..self.height).any(|y| self.alpha[y * self.width + x] > 8)
    }
}

struct Picture {
    mask: Mask,
    colour: [u8; 3],
    ours: bool,
}

fn decode(bytes: &[u8]) -> Result<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    let mut data = vec![
        0;
        reader
            .output_buffer_size()
            .context("the picture is too large")?
    ];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    let ours = is_ours(reader.info());
    let (width, height) = (info.width as usize, info.height as usize);
    let (alpha, colour) = match info.color_type {
        png::ColorType::Grayscale => (data, [255; 3]),
        png::ColorType::Rgba => {
            let solid = data.as_chunks::<4>().0.iter().max_by_key(|p| p[3]);
            let colour = solid.map_or([255; 3], |p| [p[0], p[1], p[2]]);
            (
                data.as_chunks::<4>().0.iter().map(|p| p[3]).collect(),
                colour,
            )
        }
        other => bail!("the logo has an unexpected format: {other:?}"),
    };
    Ok(Picture {
        mask: Mask {
            width,
            height,
            alpha,
        },
        colour,
        ours,
    })
}

/// The renamed logo, or nothing if `original` is already one.
pub fn rename(original: &[u8]) -> Result<Option<Vec<u8>>> {
    let Picture {
        mask: logo,
        colour,
        ours,
    } = decode(original)?;
    if ours {
        return Ok(None);
    }
    let re = decode(RE)?.mask;

    // The widest gap is the one between the two words.
    let inked: Vec<usize> = (0..logo.width).filter(|&x| logo.inked(x)).collect();
    let (left, right) = inked
        .windows(2)
        .map(|w| (w[0], w[1]))
        .max_by_key(|(a, b)| b - a)
        .context("the logo is empty")?;
    ensure!(
        right - left > logo.height / 5 && left > logo.width / 3 && logo.width > 4 * logo.height,
        "the logo does not look like two words any more"
    );

    // The top of the S and the line the letters stand on.
    let rows = |y: &usize| (right..logo.width).any(|x| logo.alpha[y * logo.width + x] > 100);
    let top = (0..logo.height).find(rows).context("no second word")?;
    let base = (0..logo.height)
        .rev()
        .find(rows)
        .context("no second word")?
        + 1;
    let re_scale = (base - top) as f32 / re.height as f32;
    let re_width = re.width as f32 * re_scale;
    let space = logo.height as f32 / 9.;

    // Studio shows the picture in a box of the old shape, so all of it shrinks a little.
    let moved = re_width + space;
    let shrink = (logo.width as f32 + moved) / logo.width as f32;
    let step = shrink / SCALE as f32;
    let (width, height) = (logo.width * SCALE, logo.height * SCALE);
    let above = (logo.height as f32 * shrink - logo.height as f32) / 2.;
    let mut out = Vec::with_capacity(width * height * 4);
    for i in 0..width * height {
        let x = ((i % width) as f32 + 0.5) * step;
        let y = ((i / width) as f32 + 0.5) * step - above;
        let alpha = if x < right as f32 - 0.5 {
            logo.sample(x, y, step)
        } else if x < right as f32 + re_width + space / 2. {
            let (rx, ry) = (x - right as f32, y - top as f32);
            re.sample(rx / re_scale, ry / re_scale, step / re_scale)
        } else {
            logo.sample(x - moved, y, step)
        };
        out.extend([colour[0], colour[1], colour[2], alpha.round() as u8]);
    }

    encode(width as u32, height as u32, png::ColorType::Rgba, &out).map(Some)
}

fn encode(width: u32, height: u32, color: png::ColorType, pixels: &[u8]) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(color);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.add_text_chunk(MARK.0.into(), MARK.1.into())?;
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(bytes)
}

fn is_ours(info: &png::Info) -> bool {
    info.uncompressed_latin1_text
        .iter()
        .any(|t| t.keyword == MARK.0 && t.text == MARK.1)
}

/// The picture in purple, or nothing if `original` already is.
pub fn purple(original: &[u8]) -> Result<Option<Vec<u8>>> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(original));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info()?;
    if is_ours(reader.info()) {
        return Ok(None);
    }
    let size = reader.output_buffer_size();
    let mut data = vec![0; size.context("the picture is too large")?];
    let info = reader.next_frame(&mut data)?;
    data.truncate(info.buffer_size());
    ensure!(
        matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba),
        "the background has an unexpected format: {:?}",
        info.color_type
    );
    // Blue has more green than red. The other way round it is violet, and greys stay.
    for pixel in data.chunks_exact_mut(info.color_type.samples()) {
        pixel.swap(0, 1);
    }
    encode(info.width, info.height, info.color_type, &data).map(Some)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Two solid words, 100x12, with a gap from 60 to 66.
    pub fn sample_logo() -> Vec<u8> {
        let pixels: Vec<u8> = (0..1200)
            .flat_map(|i| {
                let (x, y) = (i % 100, i / 100);
                let on = !(60..66).contains(&x) && (1..11).contains(&y);
                [250, 250, 250, if on { 255 } else { 0 }]
            })
            .collect();
        let mut bytes = Vec::new();
        let mut e = png::Encoder::new(&mut bytes, 100, 12);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&pixels).unwrap();
        bytes
    }

    #[test]
    fn re_goes_between_the_words() {
        let new = rename(&sample_logo()).unwrap().unwrap();
        let p = decode(&new).unwrap();
        assert_eq!((p.mask.width, p.mask.height, p.colour), (200, 24, [250; 3]));
        let gaps = (0..200).filter(|&x| !p.mask.inked(x)).count();
        assert!(gaps > 8, "the first gap stays, and R and e stand apart");
        assert!(p.mask.inked(0) && p.mask.inked(199), "both words are whole");
    }

    #[test]
    fn a_renamed_logo_is_left_alone() {
        let new = rename(&sample_logo()).unwrap().unwrap();
        assert!(rename(&new).unwrap().is_none());
    }

    #[test]
    fn blue_turns_purple_once_and_grey_stays() {
        let pixels = [80, 130, 240, 255, 20, 20, 20, 128];
        let mut blue = Vec::new();
        let mut e = png::Encoder::new(&mut blue, 2, 1);
        e.set_color(png::ColorType::Rgba);
        e.write_header().unwrap().write_image_data(&pixels).unwrap();
        let new = purple(&blue).unwrap().unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&new))
            .read_info()
            .unwrap();
        let mut data = [0; 8];
        reader.next_frame(&mut data).unwrap();
        assert_eq!(data, [130, 80, 240, 255, 20, 20, 20, 128]);
        assert!(purple(&new).unwrap().is_none());
        assert!(purple(b"not a picture").is_err());
    }

    #[test]
    fn something_that_is_not_the_logo_is_refused() {
        assert!(rename(RE).is_err());
        assert!(rename(b"not a picture").is_err());
    }
}
