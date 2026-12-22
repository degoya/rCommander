//! The five readers against headers built byte by byte, the good and the hostile.

use rc_plugin_kit::test_support::{Repeated, TestSource};

use super::{HEAD_BYTES, MAX_SEGMENTS, Picture, read};
use crate::BAD_HEADER;
use crate::types::{Failure, FailureKind};

fn picture(width: u32, height: u32, depth: u32) -> Picture {
    Picture {
        width,
        height,
        depth: Some(depth),
    }
}

fn of(bytes: &[u8]) -> Result<Option<Picture>, Failure> {
    read(&mut TestSource::new(bytes.to_vec()))
}

fn good(bytes: &[u8]) -> Picture {
    of(bytes).expect("a good header").expect("a picture")
}

fn assert_bad(bytes: &[u8], why: &str) {
    let failure = of(bytes).expect_err(why);
    assert_eq!(failure.kind, FailureKind::BadData, "{why}");
    assert_eq!(failure.code.as_deref(), Some(BAD_HEADER), "{why}");
}

fn png(width: u32, height: u32, bits: u8, colour: u8) -> Vec<u8> {
    let mut data = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    data.extend(width.to_be_bytes());
    data.extend(height.to_be_bytes());
    data.extend([bits, colour, 0, 0, 0, 1, 2, 3, 4]);
    data
}

fn gif(width: u16, height: u16, packed: u8) -> Vec<u8> {
    let mut data = b"GIF89a".to_vec();
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    data.extend([packed, 0, 0]);
    data
}

fn bmp(width: i32, height: i32, bits: u16) -> Vec<u8> {
    let mut data = b"BM".to_vec();
    data.extend([0; 12]);
    data.extend(40_u32.to_le_bytes());
    data.extend(width.to_le_bytes());
    data.extend(height.to_le_bytes());
    data.extend(1_u16.to_le_bytes());
    data.extend(bits.to_le_bytes());
    data
}

fn webp(chunk: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut file = b"RIFF\0\0\0\0WEBP".to_vec();
    file.extend(chunk);
    file.extend((data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

fn vp8l(width: u32, height: u32, alpha: u32) -> Vec<u8> {
    let bits = (width - 1) | ((height - 1) << 14) | (alpha << 28);
    let mut data = vec![0x2f];
    data.extend(bits.to_le_bytes());
    webp(b"VP8L", &data)
}

/// A segment with its marker and length.
fn segment(marker: u8, data: &[u8]) -> Vec<u8> {
    let mut segment = vec![0xff, marker];
    segment.extend((data.len() as u16 + 2).to_be_bytes());
    segment.extend(data);
    segment
}

fn sof(marker: u8, width: u16, height: u16, components: u8) -> Vec<u8> {
    let mut data = vec![8];
    data.extend(height.to_be_bytes());
    data.extend(width.to_be_bytes());
    data.push(components);
    data.extend(vec![0; usize::from(components) * 3]);
    segment(marker, &data)
}

fn jpeg(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut data = vec![0xff, 0xd8];
    data.extend(parts.concat());
    data
}

#[test]
fn a_png_says_its_size_and_its_channels() {
    assert_eq!(good(&png(640, 480, 8, 2)), picture(640, 480, 24));
    assert_eq!(good(&png(1, 1, 8, 6)), picture(1, 1, 32));
    assert_eq!(good(&png(9, 9, 16, 6)), picture(9, 9, 64));
    assert_eq!(good(&png(9, 9, 4, 3)), picture(9, 9, 4));
    assert_eq!(good(&png(9, 9, 1, 0)), picture(9, 9, 1));
    assert_eq!(good(&png(9, 9, 8, 4)), picture(9, 9, 16));
}

#[test]
fn a_gif_has_the_depth_of_its_palette_when_it_has_one() {
    assert_eq!(good(&gif(320, 200, 0xf7)), picture(320, 200, 8));
    assert_eq!(good(&gif(320, 200, 0x80)), picture(320, 200, 1));
    assert_eq!(good(&gif(320, 200, 0x07)).depth, None);
}

#[test]
fn a_bmp_is_read_from_either_header_whichever_way_up() {
    assert_eq!(good(&bmp(800, 600, 24)), picture(800, 600, 24));
    assert_eq!(good(&bmp(800, -600, 32)), picture(800, 600, 32));
    assert_eq!(good(&bmp(8, 6, 0)).depth, None);
    let mut core = b"BM".to_vec();
    core.extend([0; 12]);
    core.extend(12_u32.to_le_bytes());
    for value in [100_u16, 50, 1, 8] {
        core.extend(value.to_le_bytes());
    }
    assert_eq!(good(&core), picture(100, 50, 8));
}

#[test]
fn a_webp_is_read_from_each_of_its_three_headers() {
    let extended = |flags| webp(b"VP8X", &[flags, 0, 0, 0, 0xff, 0x0f, 0, 0xb7, 0x0b, 0]);
    assert_eq!(good(&extended(0x10)), picture(4096, 3000, 32));
    assert_eq!(good(&extended(0)), picture(4096, 3000, 24));
    assert_eq!(good(&vp8l(16384, 1, 1)), picture(16384, 1, 32));
    assert_eq!(good(&vp8l(7, 5, 0)), picture(7, 5, 24));
    // The two upper bits of a side are a scale, not its size.
    let lossy = webp(
        b"VP8 ",
        &[0x10, 0, 0, 0x9d, 1, 0x2a, 0x80, 0x42, 0xe0, 0x01],
    );
    assert_eq!(good(&lossy), picture(640, 480, 24));
}

#[test]
fn a_jpeg_is_stepped_through_to_its_frame() {
    let thumbnail = jpeg(&[sof(0xc0, 160, 120, 3)]);
    let photo = jpeg(&[
        segment(0xe0, b"JFIF\0"),
        segment(0xe1, &thumbnail),
        segment(0xc4, &[0; 20]),
        sof(0xc2, 4032, 3024, 3),
    ]);
    assert_eq!(good(&photo), picture(4032, 3024, 24));
    assert_eq!(good(&jpeg(&[sof(0xc0, 9, 8, 1)])), picture(9, 8, 8));
    assert_eq!(good(&jpeg(&[sof(0xc1, 9, 8, 4)])), picture(9, 8, 32));
}

#[test]
fn fill_bytes_before_a_marker_are_stepped_over() {
    for fill in 0..40 {
        for wanted in [
            jpeg(&[vec![0xff; fill], sof(0xc0, 9, 8, 3)]),
            jpeg(&[
                vec![0xff; fill],
                segment(0xfe, b"a comment"),
                sof(0xc0, 9, 8, 3),
            ]),
        ] {
            assert_eq!(good(&wanted), picture(9, 8, 24), "{fill} fill bytes");
        }
    }
}

#[test]
fn another_file_is_no_picture_and_no_failure() {
    for other in [
        &b""[..],
        b"B",
        b"hello, this is a text of some length",
        b"RIFF\0\0\0\0WAVEfmt ",
        b"\0\0\0\x20ftypheic\0\0\0\0mif1heic",
    ] {
        assert_eq!(of(other), Ok(None), "{other:?}");
    }
}

/// Every good header cut anywhere behind its signature is damaged, never a panic or a wrong size.
#[test]
fn a_header_cut_off_is_bad() {
    for (file, signature, needed) in [
        (png(640, 480, 8, 2), 8, 26),
        (gif(320, 200, 0xf7), 6, 11),
        (bmp(800, 600, 24), 2, 30),
        (vp8l(7, 5, 0), 12, 25),
        (jpeg(&[segment(0xe0, b"JFIF\0"), sof(0xc0, 9, 8, 3)]), 3, 21),
    ] {
        for length in signature..needed {
            assert_bad(&file[..length], &format!("{length} of {:?}", &file[..4]));
        }
        assert!(of(&file[..needed]).is_ok_and(|found| found.is_some()));
    }
}

#[test]
fn an_impossible_header_is_bad() {
    assert_bad(&png(0, 480, 8, 2), "no column");
    assert_bad(&png(640, 0, 8, 2), "no row");
    assert_bad(&png(u32::MAX, 1, 8, 2), "wider than the format");
    assert_bad(&png(1, 1, 3, 2), "no such bit depth");
    assert_bad(&png(1, 1, 8, 5), "no such colour type");
    assert_bad(&png(1, 1, 255, 255), "neither");
    let mut other_chunk = png(1, 1, 8, 2);
    other_chunk[12..16].copy_from_slice(b"IDAT");
    assert_bad(&other_chunk, "IHDR is not first");
    assert_bad(&gif(0, 1, 0), "no column");
    assert_bad(&bmp(-1, 1, 24), "a negative width");
    assert_bad(&bmp(0, i32::MIN, 24), "no column");
    assert_bad(&bmp(1, 1, 7), "no such bit depth");
    assert_bad(&webp(b"ICCP", &[0; 12]), "a chunk that is no picture's");
    assert_bad(&webp(b"VP8L", &[0; 12]), "no signature");
    assert_bad(&webp(b"VP8 ", &[0; 12]), "no start code");
    assert_bad(
        &webp(b"VP8 ", &[1, 0, 0, 0x9d, 1, 0x2a, 1, 0, 1, 0]),
        "no key frame",
    );
}

#[test]
fn a_bmp_of_the_least_height_does_not_overflow() {
    assert_eq!(good(&bmp(1, i32::MIN, 24)).height, 1 << 31);
}

#[test]
fn a_jpeg_without_a_frame_is_bad() {
    assert_bad(&jpeg(&[vec![0xff, 0xd9]]), "the end first");
    assert_bad(&jpeg(&[segment(0xda, &[0; 8])]), "the picture's data first");
    assert_bad(
        &jpeg(&[vec![0xff, 0xe0, 0, 1]]),
        "a length under its own two bytes",
    );
    assert_bad(
        &jpeg(&[vec![0xff, 0xe0, 0xff, 0xff]]),
        "a segment past the end",
    );
    assert_bad(&jpeg(&[segment(0xe0, b"x"), vec![0; 8]]), "no marker");
    assert_bad(&jpeg(&[sof(0xc0, 9, 0, 3)]), "no row");
    assert_bad(&jpeg(&[sof(0xc0, 9, 8, 0)]), "no component");
    assert_bad(&jpeg(&[sof(0xc0, 9, 8, 200)]), "too many components");
}

/// A 100 MiB file of nothing but tiny segments, or of fill bytes, ends after a fixed number of
/// small reads.
#[test]
fn a_jpeg_without_an_end_is_given_up() {
    for body in [vec![0xff, 0xfe, 0, 2], vec![0xff; 4], vec![0xff, 0xd0]] {
        let times = 100 * 1024 * 1024 / body.len() as u64;
        let mut src = TestSource::new(Repeated {
            head: vec![0xff, 0xd8],
            body,
            times,
            tail: Vec::new(),
        });
        let failure = read(&mut src).expect_err("no frame");
        assert_eq!(failure.code.as_deref(), Some(BAD_HEADER));
        assert!(src.reads <= MAX_SEGMENTS as u64 + 1, "{} reads", src.reads);
        assert!(src.largest_read <= HEAD_BYTES);
    }
}

#[test]
fn moving_on_cancels_a_jpeg() {
    let mut src = TestSource::new(jpeg(&[segment(0xe0, b"x"), sof(0xc0, 9, 8, 3)]));
    src.stop_after = Some(2);
    let failure = read(&mut src).expect_err("cancelled");
    assert_eq!(failure.kind, FailureKind::Cancelled);
}
