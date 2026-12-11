//! The demo photos of `--screenshots` (RC-100-89's scene `thumbnails`): six made-up landscapes
//! drawn here - a sky, a sun or a moon, two rows of hills in the light of a time of day - and
//! saved as JPEGs, so the thumbnails show pictures and not icons. Nothing is read from anywhere,
//! and every run draws the same bytes.

use anyhow::{Context, Result};
use image::{ExtendedColorType, ImageEncoder, codecs::jpeg::JpegEncoder};

/// A photo's size, 3:2 as a camera's.
pub const WIDTH: u32 = 600;
pub const HEIGHT: u32 = 400;
const QUALITY: u8 = 85;

/// Where the sky meets the near hills, as a fraction of the height.
const HORIZON: f32 = 0.62;
/// The sun's radius and its glow's, as fractions of the height.
const SUN_RADIUS: f32 = 0.06;
const GLOW: f32 = 0.22;

/// The light of one photo.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    /// The sky at the top and at the horizon.
    pub zenith: [u8; 3],
    pub horizon: [u8; 3],
    /// The sun's or the moon's colour, and where it stands as fractions of width and height.
    pub sun: [u8; 3],
    pub sun_at: (f32, f32),
    /// The far and the near hills.
    pub far: [u8; 3],
    pub near: [u8; 3],
    /// Stars in the sky, for the night.
    pub stars: bool,
    /// Shifts the hills' ridges, so no two photos share a skyline.
    pub phase: f32,
}

/// The photos by their path below the demo folder: dawn, noon, an autumn afternoon, a sunset, a
/// night and a winter day.
pub const PHOTOS: [(&str, Light); 6] = [
    (
        "Photos/IMG_2041.jpg",
        Light {
            zenith: [70, 90, 160],
            horizon: [250, 180, 140],
            sun: [255, 220, 170],
            sun_at: (0.25, 0.55),
            far: [120, 110, 150],
            near: [60, 70, 90],
            stars: false,
            phase: 0.0,
        },
    ),
    (
        "Photos/IMG_2042.jpg",
        Light {
            zenith: [60, 130, 220],
            horizon: [170, 210, 240],
            sun: [255, 255, 235],
            sun_at: (0.7, 0.15),
            far: [110, 150, 120],
            near: [60, 120, 60],
            stars: false,
            phase: 1.3,
        },
    ),
    (
        "Photos/IMG_2043.jpg",
        Light {
            zenith: [90, 150, 210],
            horizon: [220, 220, 200],
            sun: [255, 245, 210],
            sun_at: (0.82, 0.3),
            far: [170, 120, 70],
            near: [140, 80, 40],
            stars: false,
            phase: 2.1,
        },
    ),
    (
        "Photos/IMG_2044.jpg",
        Light {
            zenith: [60, 50, 110],
            horizon: [255, 130, 70],
            sun: [255, 200, 90],
            sun_at: (0.5, 0.58),
            far: [110, 60, 80],
            near: [50, 30, 50],
            stars: false,
            phase: 3.4,
        },
    ),
    (
        "Photos/IMG_2045.jpg",
        Light {
            zenith: [10, 15, 40],
            horizon: [40, 50, 90],
            sun: [230, 230, 210],
            sun_at: (0.75, 0.2),
            far: [30, 35, 60],
            near: [15, 20, 35],
            stars: true,
            phase: 4.2,
        },
    ),
    (
        "Photos/IMG_2046.jpg",
        Light {
            zenith: [150, 180, 210],
            horizon: [230, 235, 240],
            sun: [255, 255, 250],
            sun_at: (0.3, 0.25),
            far: [200, 210, 225],
            near: [240, 242, 248],
            stars: false,
            phase: 5.0,
        },
    ),
];

/// `light`'s landscape as a JPEG of [`WIDTH`] by [`HEIGHT`].
///
/// # Errors
///
/// The encoder refuses the picture.
pub fn jpeg(light: &Light) -> Result<Vec<u8>> {
    let pixels = draw(light);
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, QUALITY)
        .write_image(&pixels, WIDTH, HEIGHT, ExtendedColorType::Rgb8)
        .context("a demo photo cannot be encoded")?;
    Ok(out)
}

/// `light`'s landscape as RGB rows from the top.
#[must_use]
pub fn draw(light: &Light) -> Vec<u8> {
    let (width, height) = (WIDTH as f32, HEIGHT as f32);
    let mut pixels = Vec::with_capacity(WIDTH as usize * HEIGHT as usize * 3);
    for y in 0..HEIGHT {
        let v = y as f32 / height;
        for x in 0..WIDTH {
            let u = x as f32 / width;
            let colour = if v > near_ridge(u, light.phase) {
                // Darker towards the bottom, as the ground in front lies in shadow.
                shade(light.near, 1.0 - 0.45 * (v - HORIZON).max(0.0))
            } else if v > far_ridge(u, light.phase) {
                // The far hills take a little of the horizon's haze.
                mix(light.far, light.horizon, 0.25)
            } else {
                sky(light, u, v, x, y)
            };
            pixels.extend_from_slice(&colour);
        }
    }
    pixels
}

/// The sky at `u`, `v`: the gradient, the sun's glow and disc, and the stars of a night.
fn sky(light: &Light, u: f32, v: f32, x: u32, y: u32) -> [u8; 3] {
    let mut colour = mix(light.zenith, light.horizon, (v / HORIZON).clamp(0.0, 1.0));
    let dx = (u - light.sun_at.0) * WIDTH as f32 / HEIGHT as f32;
    let dy = v - light.sun_at.1;
    let distance = (dx * dx + dy * dy).sqrt();
    if distance < SUN_RADIUS {
        return light.sun;
    }
    let glow = (-(distance * distance) / (GLOW * GLOW)).exp() * 0.6;
    colour = mix(colour, light.sun, glow);
    if light.stars && v < HORIZON * 0.8 && star(x, y) {
        colour = [235, 235, 245];
    }
    colour
}

/// Where the far hills begin at `u`, as a fraction of the height from the top.
fn far_ridge(u: f32, phase: f32) -> f32 {
    0.5 + 0.06 * (u * 5.1 + phase).sin() + 0.025 * (u * 13.7 + phase * 2.0).sin()
}

/// Where the near hills begin at `u`.
fn near_ridge(u: f32, phase: f32) -> f32 {
    HORIZON + 0.07 * (u * 3.3 + phase + 1.0).sin() + 0.02 * (u * 17.0 + phase).sin()
}

/// About one pixel in five hundred is a star, always the same ones.
fn star(x: u32, y: u32) -> bool {
    (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)).is_multiple_of(500)
}

/// `from` towards `to` by `by` (0 to 1).
fn mix(from: [u8; 3], to: [u8; 3], by: f32) -> [u8; 3] {
    let by = by.clamp(0.0, 1.0);
    std::array::from_fn(|at| {
        let (from, to) = (f32::from(from[at]), f32::from(to[at]));
        (from + (to - from) * by).round().clamp(0.0, 255.0) as u8
    })
}

/// `colour` darkened to `by` (0 to 1) of itself.
fn shade(colour: [u8; 3], by: f32) -> [u8; 3] {
    mix([0, 0, 0], colour, by)
}

#[cfg(test)]
#[path = "photos_tests.rs"]
mod tests;
