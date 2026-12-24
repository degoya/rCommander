//! What a real virus protection answers (RC-130-61, RC-130-67), as lines `scan-measure <key>=<value> ...`
//! for `scripts/scan-measure.ps1`, which runs these tests one by one on a runner of GitHub's that is
//! thrown away. No answer is a result too: they fail only over a number taken for something else.

use std::{
    fs,
    io::{Cursor, Read, Write},
    thread,
    time::{Duration, Instant},
};

use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

use super::{Dll, Failure, Library};
use crate::{Scanned, amsi::verdict, test_pattern};

const MIB: usize = 1024 * 1024;

/// How the script names the state of the computer.
fn state() -> String {
    std::env::var("RC_SCAN_MEASURE_STATE").unwrap_or_else(|_| "unnamed".to_owned())
}

/// One call with its own context and session, and its line.
fn measure(what: &str, name: &str, bytes: &[u8]) {
    let mut took = Duration::ZERO;
    let answer = Dll.has_provider().and_then(|registered| {
        if !registered {
            return Err(Failure::NoProvider);
        }
        let mut context = Dll.open("rCommander measurement")?;
        context.open_session()?;
        let started = Instant::now();
        let answer = context.scan(name, bytes);
        took = started.elapsed();
        answer
    });
    let (code, number, scanned) = match answer {
        Ok(number) => ("0x00000000".to_owned(), number.to_string(), verdict(number)),
        Err(failure) => {
            let code = match failure {
                Failure::Call { call, code } => format!("{code:#010x}({call})"),
                other => format!("{other:?}").replace(' ', ""),
            };
            let scanned = Scanned::Unchecked(failure.reason());
            (code, "none".to_owned(), scanned)
        }
    };
    let shown = match &scanned {
        Scanned::Clear => "no_finding",
        Scanned::Found { policy: true, .. } => "policy",
        Scanned::Found { .. } => "finding",
        Scanned::Unchecked(reason) => reason.code(),
    };
    println!(
        "scan-measure state={} what={what} bytes={} hresult={code} amsi={number} verdict={shown} ms={}",
        state(),
        bytes.len(),
        took.as_millis()
    );
    match answer {
        Ok(number) if number >= 32_768 => assert_eq!(shown, "finding"),
        Ok(number) if (16_384..=20_479).contains(&number) => assert_eq!(shown, "policy"),
        Ok(number) if number >= 0 => assert_eq!(shown, "no_finding"),
        _ => assert!(matches!(scanned, Scanned::Unchecked(_)), "{shown}"),
    }
}

#[test]
#[ignore = "a measurement: scripts/scan-measure.ps1"]
fn the_pattern_and_a_harmless_text() {
    measure("pattern", "rc-scan-measure.com", &test_pattern());
    let harmless = b"A harmless text.\n".repeat(100);
    measure("harmless", "rc-scan-measure.txt", &harmless);
}

/// A zip of `size` bytes, stored, with the pattern as its last entry: a protection that stops
/// halfway does not find it.
fn archive(size: usize) -> Vec<u8> {
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut zip = ZipWriter::new(Cursor::new(Vec::with_capacity(size + MIB)));
    zip.start_file("filler.bin", options).expect("an entry");
    let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
    let mut block = vec![0_u8; MIB];
    // Room for the pattern and the zip's own records.
    let mut left = size - 1024;
    while left > 0 {
        for chunk in block.as_chunks_mut::<8>().0 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            *chunk = seed.to_le_bytes();
        }
        let part = left.min(MIB);
        zip.write_all(&block[..part]).expect("writes");
        left -= part;
    }
    zip.start_file("pattern.com", options).expect("an entry");
    zip.write_all(&test_pattern()).expect("writes");
    zip.finish().expect("a zip").into_inner()
}

#[test]
#[ignore = "a measurement: scripts/scan-measure.ps1"]
fn an_archive_with_the_pattern() {
    let mib: usize = std::env::var("RC_SCAN_MEASURE_MIB")
        .expect("RC_SCAN_MEASURE_MIB: the archive's size")
        .parse()
        .expect("a number");
    let archive = archive(mib * MIB);
    measure(&format!("zip-{mib}"), "rc-scan-measure.zip", &archive);
}

/// Windows' error of an attempt, or `ok`.
fn code<T>(attempt: &std::io::Result<T>) -> String {
    match attempt {
        Ok(_) => "ok".to_owned(),
        Err(error) => error
            .raw_os_error()
            .map_or_else(|| format!("{:?}", error.kind()), |code| code.to_string()),
    }
}

/// The only place that puts the pattern on a disk, and only where the job says that the computer is
/// thrown away.
#[test]
#[ignore = "a measurement: scripts/scan-measure.ps1"]
fn a_file_with_the_pattern_on_the_disk() {
    let state = state();
    if std::env::var("RC_SCAN_MEASURE_DISK").as_deref() != Ok("throwaway") {
        println!(
            "scan-measure state={state} what=disk not-measured=RC_SCAN_MEASURE_DISK-is-not-set"
        );
        return;
    }
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("rc-scan-measure.com");
    let written = fs::write(&path, test_pattern());
    println!(
        "scan-measure state={state} what=disk write={}",
        code(&written)
    );
    for after in [0, 2, 8] {
        thread::sleep(Duration::from_secs(after));
        let mut opened = fs::File::open(&path);
        let read = match &mut opened {
            Ok(file) => code(&file.read_to_end(&mut Vec::new())),
            Err(_) => "none".to_owned(),
        };
        println!(
            "scan-measure state={state} what=disk waited={after} open={} read={read} exists={}",
            code(&opened),
            code(&fs::symlink_metadata(&path))
        );
    }
}
