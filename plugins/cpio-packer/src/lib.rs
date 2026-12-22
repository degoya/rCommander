//! rCommander's bundled cpio packer (RC-120-40): archives of the "newc" format opened like a
//! folder, unpacked and tested, packed, added to and deleted from. It is the example of a packer
//! that writes; `sdk/templates/packer` is the smaller one a new plugin starts from.
//!
//! The format: every entry is a header of 110 ASCII characters - the magic and thirteen fields of
//! eight hexadecimal digits -, its name with a closing NUL, and its contents, name and contents
//! each padded to four bytes. An entry named `TRAILER!!!` ends the archive.
//!
//! - `read.rs`: the entries of an archive, and the contents of one. Everything in a header is the
//!   archive's word: each length is held against the file before it is used.
//! - `write.rs`: a new archive, one with entries added, one without some. Kept entries are copied
//!   as they are stored.
//! - `time.rs`: seconds since 1970 as the contract's text and back.
//!
//! The logic is plain Rust over the shapes of `types.rs`; `guest.rs` translates it into the
//! contract.

pub mod read;
pub mod time;
pub mod types;
pub mod write;

#[cfg(target_arch = "wasm32")]
mod guest;

/// Not the newc format; `locales/en.json` has the texts of the codes.
pub const NOT_NEWC: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.not_newc";
/// A header or a length that does not fit the file.
pub const BROKEN: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.broken";
/// The sum of a file's bytes is not the one its header states.
pub const CHECKSUM: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.checksum";
/// More entries than the plugin's memory holds.
pub const TOO_MANY: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.too_many";
/// A name the format cannot hold.
pub const NAME: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.name";
/// A file larger than the format's 32 bits.
pub const TOO_LARGE: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.too_large";
/// An entry to delete holds the contents of a hard link that stays.
pub const HARD_LINKS: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.hard_links";
/// Something follows the archive in its file, which writing it anew would lose.
pub const MORE_DATA: &str = "01a29e6f-2a34-7e25-b881-981bb624fb57.more_data";

/// The magic of the newc format.
pub const NEWC: &[u8; 6] = b"070701";
/// The magic of the newc format with a sum of the bytes of each file.
pub const NEWC_CRC: &[u8; 6] = b"070702";
/// The name of the entry that ends an archive.
pub const TRAILER: &str = "TRAILER!!!";
/// The size of an entry's header.
pub const HEADER: u64 = 110;
/// The longest name with its NUL, as Linux takes it.
pub const MAX_NAME: u64 = 4096;

/// The most bytes one `read-at` or `write-at` moves.
const WINDOW: u32 = 1024 * 1024;

/// `at` rounded up to the next multiple of four.
const fn padded(at: u64) -> u64 {
    at.next_multiple_of(4)
}

/// The sum the format with checksums keeps of a file: its bytes added up, 32 bits of it.
fn add_up(sum: u32, bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .fold(sum, |sum, byte| sum.wrapping_add(u32::from(*byte)))
}

/// Copies `size` bytes of `src` from `offset` to `out` from `target`, window by window; the sum of
/// them when `summed`, else 0.
fn copy(
    src: &mut impl types::Source,
    (offset, size): (u64, u64),
    out: &mut impl types::Sink,
    target: u64,
    summed: bool,
) -> Result<u32, types::Failure> {
    let mut done = 0_u64;
    let mut sum = 0;
    while done < size {
        if src.should_stop() {
            return Err(types::Failure::of(types::FailureKind::Cancelled));
        }
        let want = u32::try_from(size - done).map_or(WINDOW, |left| left.min(WINDOW));
        let bytes = src.read_at(offset + done, want)?;
        if bytes.is_empty() || bytes.len() > want as usize {
            return Err(types::Failure::bad(BROKEN));
        }
        if summed {
            sum = add_up(sum, &bytes);
        }
        out.write_at(target + done, &bytes)?;
        done += bytes.len() as u64;
    }
    Ok(sum)
}

#[cfg(test)]
#[path = "test_support.rs"]
mod test_support;
