# Image facts

rCommander's bundled content plugin for pictures (RC-120-42). It fills columns of a panel and
shows nothing of its own: a person adds one in the column set editor.

| Field | Type | What it is |
| --- | --- | --- |
| `image.width` | integer | the width in pixels, as stored (a camera's rotation flag is not applied) |
| `image.height` | integer | the height in pixels |
| `image.depth` | integer | bits per pixel over all channels: 24 for a photo, 32 with transparency, 8 for a palette of up to 256 colours |
| `image.megapixels` | float | width times height in millions, to two decimals |

All four sort largest first.

| Files | Read from |
| --- | --- |
| `png` | the `IHDR` chunk |
| `jpg`, `jpeg`, `jpe`, `jfif` | the frame header (`SOF`), found by stepping over the segments before it |
| `gif` | the logical screen descriptor; the depth is the global palette's, empty without one |
| `bmp`, `dib` | the info header, or the core header of old files |
| `webp` | the first chunk: `VP8X`, `VP8L` or `VP8 ` |

The format is told by the first bytes, not by the extension. A file that starts as none of the
five has empty cells; one that starts as one and whose header is cut off or impossible is an
error (`bad_header`).

It needs no capability: it reads the file it is handed and nothing else.

## Large and hostile files

Only headers are read, never a picture: one read of 32 bytes for PNG, GIF, BMP and WebP. A JPEG
is stepped through segment by segment with 16 bytes each and at most 1024 reads, so a
file made of nothing but tiny segments or fill bytes ends in `bad_header`. No number of a file
decides how much is read or allocated.

## What is here

- `src/lib.rs` - the fields and their values
- `src/header.rs` - the five readers
- `src/types.rs` - the content world's shapes; the `source` interface from `rc-plugin-kit`
- `src/guest.rs` - the translation into the content world of `crates/rc-plugin-api/wit`, only for
  `wasm32`
- `manifest.toml`, `locales/` (`en`, `de`, `fr`, `es`), `CHANGES.md`

## Test and build

```bash
cargo test -p rc-plugin-image-info
scripts/build-plugins.sh image-info      # component, signed package
```

Licence: MIT.
