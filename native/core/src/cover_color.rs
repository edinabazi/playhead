//! The color a cover is mostly made of.

use std::path::Path;

use crate::desktop_colors::Rgb;

/// Covers are read at this size: enough to weigh colors by the area they fill.
const SAMPLE: u32 = 64;
/// Hues are counted in slices of 15 degrees.
const HUES: usize = 24;
/// Below this distance between its strongest and weakest channel a pixel is black, white or grey.
const MIN_CHROMA: f32 = 0.15;
/// The part of a cover its color has to fill. Less is a detail on a black-and-white cover.
const MIN_AREA: f32 = 0.03;

/// The most common color in the picture at `path`, leaving out black, white and grey. `None` when
/// the picture can't be read or has next to no color.
pub fn read(path: &Path) -> Option<Rgb> {
    let picture = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    dominant(&picture.thumbnail_exact(SAMPLE, SAMPLE).to_rgba8())
}

#[derive(Clone, Copy, Default)]
struct Slice {
    pixels: f32,
    weight: f32,
    sum: [f32; 3],
}

fn dominant(picture: &image::RgbaImage) -> Option<Rgb> {
    let mut slices = [Slice::default(); HUES];
    for pixel in picture.pixels() {
        let [r, g, b, a] = pixel.0;
        if a < 128 {
            continue;
        }
        let rgb = [r, g, b].map(f32::from);
        let Some((hue, chroma)) = hue(rgb).filter(|(_, chroma)| *chroma >= MIN_CHROMA) else {
            continue;
        };
        let slice = &mut slices[(hue * HUES as f32) as usize % HUES];
        slice.pixels += 1.0;
        // A vivid area says more about a cover than a dull one of the same size.
        slice.weight += chroma;
        for (sum, channel) in slice.sum.iter_mut().zip(rgb) {
            *sum += channel * chroma;
        }
    }
    // One color often straddles two slices, so each is judged with its neighbours.
    let around = |at: usize| {
        [at + HUES - 1, at, at + 1]
            .map(|at| slices[at % HUES])
            .into_iter()
            .fold(Slice::default(), |total, slice| Slice {
                pixels: total.pixels + slice.pixels,
                weight: total.weight + slice.weight,
                sum: [0, 1, 2].map(|channel| total.sum[channel] + slice.sum[channel]),
            })
    };
    let best = (0..HUES)
        .map(around)
        .max_by(|a, b| a.weight.total_cmp(&b.weight))?;
    let area = (picture.width() * picture.height()) as f32;
    (best.pixels > 0.0 && best.pixels >= area * MIN_AREA)
        .then(|| best.sum.map(|sum| (sum / best.weight).round() as u8))
}

/// A color's hue as a turn from 0 to 1, and its chroma. `None` for a pure grey.
fn hue([r, g, b]: [f32; 3]) -> Option<(f32, f32)> {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let spread = most - least;
    if spread <= 0.0 {
        return None;
    }
    let sixths = if most == r {
        ((g - b) / spread).rem_euclid(6.0)
    } else if most == g {
        (b - r) / spread + 2.0
    } else {
        (r - g) / spread + 4.0
    };
    Some((sixths / 6.0, spread / 255.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    /// A cover in vertical bands, each `(columns, color)`.
    fn bands(bands: &[(u32, Rgb)]) -> RgbaImage {
        let width = bands.iter().map(|(columns, _)| columns).sum();
        RgbaImage::from_fn(width, 10, |x, _| {
            let mut end = 0;
            let (_, [r, g, b]) = bands
                .iter()
                .find(|(columns, _)| {
                    end += columns;
                    x < end
                })
                .unwrap();
            Rgba([*r, *g, *b, 255])
        })
    }

    #[test]
    fn the_color_that_fills_most_wins() {
        let (red, blue) = ([200, 20, 20], [20, 40, 200]);
        assert_eq!(dominant(&bands(&[(70, red), (30, blue)])), Some(red));
        assert_eq!(dominant(&bands(&[(30, red), (70, blue)])), Some(blue));
    }

    #[test]
    fn black_white_and_grey_do_not_count() {
        let green = [30, 160, 60];
        let mostly_black = bands(&[(60, [8, 8, 10]), (25, [250, 250, 248]), (15, green)]);
        assert_eq!(dominant(&mostly_black), Some(green));
        assert_eq!(dominant(&bands(&[(50, [0; 3]), (50, [180; 3])])), None);
        // A spot of color on a black-and-white cover.
        assert_eq!(dominant(&bands(&[(99, [20; 3]), (1, green)])), None);
        assert_eq!(dominant(&RgbaImage::new(10, 10)), None);
    }

    #[test]
    fn shades_of_one_color_count_together() {
        // Reds on both sides of hue 0, against one block of blue larger than either.
        let cover = bands(&[
            (30, [200, 20, 40]),
            (30, [200, 40, 20]),
            (40, [20, 40, 200]),
        ]);
        let [r, g, b] = dominant(&cover).unwrap();
        assert!(r > 190 && g < 60 && b < 60);
    }

    #[test]
    fn reads_a_stored_cover_and_nothing_else() {
        let folder =
            std::env::temp_dir().join(format!("playhead-cover-color-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // The name says PNG whatever the bytes are, as the artwork folder's can.
        let cover = folder.join("cover.png");
        image::RgbImage::from_pixel(300, 200, image::Rgb([20, 40, 200]))
            .save_with_format(&cover, image::ImageFormat::Bmp)
            .unwrap();
        assert_eq!(read(&cover), Some([20, 40, 200]));
        std::fs::write(&cover, b"not a picture").unwrap();
        assert_eq!(read(&cover), None);
        assert_eq!(read(&folder.join("missing.png")), None);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
