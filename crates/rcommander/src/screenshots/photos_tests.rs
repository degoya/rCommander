use rc_engine::viewer::{ImageFormat, sniff};

use super::{HEIGHT, PHOTOS, WIDTH, draw, jpeg};

/// RC-100-89: each demo photo is a JPEG the thumbnails decode - by its bytes, not its name - at
/// its full size.
#[test]
fn every_photo_is_a_jpeg_of_its_size() {
    for (name, light) in &PHOTOS {
        let bytes = jpeg(light).expect(name);
        assert_eq!(
            sniff::sniff_image(&bytes),
            Some(ImageFormat::Jpeg),
            "{name}"
        );
        let decoded = image::load_from_memory(&bytes).expect(name);
        assert_eq!(
            (decoded.width(), decoded.height()),
            (WIDTH, HEIGHT),
            "{name}"
        );
    }
}

/// No two photos look alike, and every run draws the same pixels.
#[test]
fn the_photos_differ_and_are_drawn_the_same_each_time() {
    let drawn: Vec<Vec<u8>> = PHOTOS.iter().map(|(_, light)| draw(light)).collect();
    for (at, pixels) in drawn.iter().enumerate() {
        assert_eq!(pixels.len(), (WIDTH * HEIGHT * 3) as usize);
        assert!(
            drawn[at + 1..].iter().all(|other| other != pixels),
            "{} has a twin",
            PHOTOS[at].0
        );
    }
    assert_eq!(draw(&PHOTOS[0].1), drawn[0]);
}

#[test]
fn the_photos_lie_in_the_photos_folder_once_each() {
    for (at, (name, _)) in PHOTOS.iter().enumerate() {
        assert!(
            name.starts_with("Photos/") && name.ends_with(".jpg"),
            "{name}"
        );
        assert!(PHOTOS[at + 1..].iter().all(|(other, _)| other != name));
    }
}
