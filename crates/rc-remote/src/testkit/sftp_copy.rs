//! The extensions of the test server that a copy within it needs (RC-130-87): `copy-data` as
//! OpenSSH's `sftp-server` answers it, and `statvfs@openssh.com` for a server with a second file
//! system ([`super::SftpServe::mounted`]).

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
};

use russh_sftp::protocol::{SftpHandle, StatusCode};

use super::SftpFaults;

pub(super) const COPY_DATA: &str = "copy-data";
pub(super) const STATVFS: &str = "statvfs@openssh.com";

/// One `copy-data` request.
#[derive(Debug)]
pub(super) struct CopyData {
    pub(super) from: SftpHandle,
    pub(super) to: SftpHandle,
    read_at: u64,
    length: u64,
    write_at: u64,
}

impl CopyData {
    /// The request in `data`: a handle, an offset, a length, a handle, an offset.
    pub(super) fn parse(data: &[u8]) -> Option<Self> {
        let mut rest = data;
        let request = Self {
            from: wire_string(&mut rest)?.into(),
            read_at: wire_number(&mut rest)?,
            length: wire_number(&mut rest)?,
            to: wire_string(&mut rest)?.into(),
            write_at: wire_number(&mut rest)?,
        };
        rest.is_empty().then_some(request)
    }

    /// Copies the range as the server does: refused between two handles of one file, "end of file"
    /// where the source ends before the range does, what there was being copied. A fault set for it
    /// copies half of the range first.
    pub(super) async fn run(
        &self,
        mut from: fs::File,
        mut to: fs::File,
        faults: &SftpFaults,
    ) -> Result<(), StatusCode> {
        let fault = faults.piece(self.read_at, self.length);
        if let Some(wait) = fault.wait {
            tokio::time::sleep(wait).await;
        }
        if self.from == self.to || same_file(&from, &to) {
            return Err(StatusCode::Failure);
        }
        let wanted = match (fault.answer, self.length) {
            (Some(_), length) => length / 2,
            (None, 0) => u64::MAX,
            (None, length) => length,
        };
        let copied = copy_range(&mut from, self.read_at, wanted, &mut to, self.write_at)
            .map_err(|_| StatusCode::Failure)?;
        match fault.answer {
            Some(answer) => Err(answer),
            None if self.length != 0 && copied < self.length => Err(StatusCode::Eof),
            None => Ok(()),
        }
    }
}

fn copy_range(
    from: &mut fs::File,
    read_at: u64,
    length: u64,
    to: &mut fs::File,
    write_at: u64,
) -> io::Result<u64> {
    from.seek(SeekFrom::Start(read_at))?;
    to.seek(SeekFrom::Start(write_at))?;
    let copied = io::copy(&mut from.take(length), to)?;
    to.flush()?;
    Ok(copied)
}

#[cfg(unix)]
fn same_file(one: &fs::File, other: &fs::File) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    match (one.metadata(), other.metadata()) {
        (Ok(one), Ok(other)) => (one.dev(), one.ino()) == (other.dev(), other.ino()),
        _ => false,
    }
}

#[cfg(not(unix))]
fn same_file(_one: &fs::File, _other: &fs::File) -> bool {
    false
}

/// The next string of an extended request's data: a length and its bytes.
pub(super) fn wire_string(rest: &mut &[u8]) -> Option<String> {
    let all = *rest;
    let (len, tail) = all.split_first_chunk::<4>()?;
    let len = usize::try_from(u32::from_be_bytes(*len)).ok()?;
    let (text, tail) = tail.split_at_checked(len)?;
    *rest = tail;
    String::from_utf8(text.to_vec()).ok()
}

fn wire_number(rest: &mut &[u8]) -> Option<u64> {
    let all = *rest;
    let (number, tail) = all.split_first_chunk::<8>()?;
    *rest = tail;
    Some(u64::from_be_bytes(*number))
}

/// The answer of `statvfs` for a path on the file system `fs_id`: eleven numbers, of which only
/// that one says something.
pub(super) fn statvfs(fs_id: u64) -> Vec<u8> {
    let mut numbers = [0_u64; 11];
    numbers[0] = 4096;
    numbers[1] = 4096;
    numbers[8] = fs_id;
    numbers[10] = 255;
    numbers
        .iter()
        .flat_map(|number| number.to_be_bytes())
        .collect()
}
