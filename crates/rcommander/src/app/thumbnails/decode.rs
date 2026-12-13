//! A tile's pixels: a picture decoded with the Lister's decoder and its limits
//! (`viewer/picture.rs`: a file's dimensions read from its header first, a decompression bomb
//! refused before a byte is decoded), scaled down to fit the tile, proportions kept. A JPEG goes
//! the shorter way first: its EXIF thumbnail or a decode at a fraction of its size (`jpeg.rs`,
//! RC-110-67). Blocking: run it off the UI thread.

use std::io::Cursor;

use ::image::{ImageDecoder as _, ImageReader, RgbaImage, imageops};
use rc_engine::viewer::{ImageFormat, sniff};

use super::{
    gate::Budget,
    jpeg,
    stages::{self, Stage},
};
use crate::app::viewer::picture;

/// A tile's pixels, RGBA rows, at most the tile's side either way.
#[derive(Clone, PartialEq, Eq)]
pub struct Tile {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Tile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tile")
            .field("width", &self.width)
            .field("height", &self.height)
            .finish_non_exhaustive()
    }
}

/// `bytes`, a whole file, as a tile of at most `side` pixels a side: `None` for a file that is
/// no picture rCommander decodes, a damaged one, or one past the picture limits. What the decode
/// will hold is taken from `room` first, and waited for there (RC-120-48).
pub fn picture(bytes: &[u8], side: u32, room: &Budget) -> Option<Tile> {
    let format = sniff::sniff_image(bytes)?;
    if format == ImageFormat::Jpeg
        && let Some(tile) = jpeg::tile(bytes, side, room)
    {
        return Some(tile);
    }
    // Decoded whole, then scaled down to about the tile's area and fitted into its square.
    let shown = u64::from(side) * u64::from(side);
    let _held = room.take(whole_bytes(bytes));
    let pixels = stages::timed(Stage::Decode, || picture::decode(bytes, format, shown)).ok()?;
    fit(pixels.rgba, pixels.shown_width, pixels.shown_height, side)
}

/// What decoding the picture in `bytes` whole holds: its pixels in the colour type the decoder
/// hands them out in, by the decoder's own count from the header. A header that cannot be read
/// counts as everything: that decode runs alone, and ends at the same header.
fn whole_bytes(bytes: &[u8]) -> u64 {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_decoder().ok())
        .map_or(u64::MAX, |decoder| decoder.total_bytes())
}

/// RGBA pixels of `width` by `height` scaled down to fit a square of `side`; a smaller picture
/// stays as it is. `None` when the buffer does not match the size.
pub fn fit(rgba: Vec<u8>, width: u32, height: u32, side: u32) -> Option<Tile> {
    let image = RgbaImage::from_raw(width, height, rgba)?;
    let (fit_width, fit_height) = fitted(width, height, side);
    let image = if (fit_width, fit_height) == (width, height) {
        image
    } else {
        stages::timed(Stage::Scale, || {
            imageops::thumbnail(&image, fit_width, fit_height)
        })
    };
    Some(Tile {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    })
}

/// The size of a picture of `width` by `height` fitted into a square of `side`: itself when it
/// fits, else scaled down by its longer side; never below one pixel.
pub fn fitted(width: u32, height: u32, side: u32) -> (u32, u32) {
    let side = side.max(1);
    if width <= side && height <= side {
        return (width.max(1), height.max(1));
    }
    let scale = f64::from(side) / f64::from(width.max(height));
    let length = |length: u32| ((f64::from(length) * scale).round() as u32).clamp(1, side);
    (length(width), length(height))
}

/// A bitmap of `width` by `height` in BGRA rows from the top - what Windows hands out - as a
/// tile: an image with no alpha at all is opaque.
#[cfg_attr(
    not(windows),
    allow(
        dead_code,
        reason = "only Explorer's thumbnails come as BGRA; tested everywhere"
    )
)]
pub fn from_bgra(width: u32, height: u32, bgra: &[u8], side: u32) -> Option<Tile> {
    let len = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if bgra.len() != len || width == 0 || height == 0 {
        return None;
    }
    let pixels = bgra.as_chunks::<4>().0;
    let has_alpha = pixels.iter().any(|pixel| pixel[3] != 0);
    let mut rgba = Vec::with_capacity(len);
    for pixel in pixels {
        let alpha = if has_alpha { pixel[3] } else { 255 };
        rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], alpha]);
    }
    fit(rgba, width, height, side)
}

#[cfg(test)]
#[path = "decode_tests.rs"]
mod tests;
