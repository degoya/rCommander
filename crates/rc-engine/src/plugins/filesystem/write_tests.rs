use super::*;

const MIB: usize = 1024 * 1024;

/// A source of `size` bytes, each its own megabyte's number, written by a task.
fn stream(size: usize) -> Stream {
    let (mut writer, reader) = tokio::io::duplex(PIPE);
    let progress = Arc::new(Progress::default());
    progress.whole.store(true, Ordering::SeqCst);
    tokio::spawn(async move {
        for number in 0..size.div_ceil(MIB) {
            let bytes = vec![u8::try_from(number).expect("a small file"); MIB];
            if writer.write_all(&bytes).await.is_err() {
                return;
            }
        }
    });
    Stream {
        info: info_of(Path::new("/a.bin"), size as u64),
        pipe: tokio::sync::Mutex::new(Pipe {
            reader,
            kept: Vec::new(),
            start: 0,
            ended: false,
        }),
        held_from: AtomicU64::new(u64::MAX),
        progress,
        may_end_early: false,
    }
}

async fn part(source: &Stream, from: usize, length: usize) -> io::Result<()> {
    for at in (from..from + length).step_by(MIB) {
        let read = source.read_at(at as u64, MIB).await?;
        assert_eq!(read, vec![u8::try_from(at / MIB).expect("small"); MIB]);
    }
    Ok(())
}

/// A part whose request got lost is sent again: its bytes are still there, and no more than its
/// bytes and the last megabyte before it.
#[tokio::test]
async fn a_part_is_read_again_until_the_next_one() {
    let source = stream(12 * MIB);
    source.hold_from(0);
    part(&source, 0, 4 * MIB).await.expect("the first part");
    source.hold_from(4 * MIB as u64);
    part(&source, 4 * MIB, 4 * MIB).await.expect("the second");
    part(&source, 4 * MIB, 4 * MIB).await.expect("once more");
    assert!(part(&source, 0, MIB).await.is_err(), "the first is let go");
    source.hold_from(8 * MIB as u64);
    part(&source, 8 * MIB, 4 * MIB).await.expect("the third");
    let kept = source.pipe.lock().await.kept.len();
    assert!(kept <= 5 * MIB + CHUNK, "{kept} bytes are kept");
}

/// A plugin that names the first part and then reads on keeps no more than one part of the file.
#[tokio::test]
async fn a_part_named_long_ago_keeps_no_whole_file() {
    let part_mib = usize::try_from(MAX_PART_BYTES).expect("small") / MIB;
    let source = stream((part_mib + 8) * MIB);
    source.hold_from(0);
    part(&source, 0, part_mib * MIB).await.expect("a part");
    part(&source, 0, MIB).await.expect("its start once more");
    part(&source, part_mib * MIB, 8 * MIB).await.expect("on");
    let kept = source.pipe.lock().await.kept.len();
    let most = (part_mib + 2) * MIB + CHUNK;
    assert!(kept <= most, "{kept} bytes are kept");
    assert!(part(&source, 0, MIB).await.is_err(), "the start is let go");
}

/// A plugin that names no part goes front to back with a megabyte behind it.
#[tokio::test]
async fn without_a_part_little_is_kept() {
    let source = stream(4 * MIB);
    part(&source, 0, 4 * MIB).await.expect("the file");
    assert!(source.pipe.lock().await.kept.len() <= 2 * MIB + CHUNK);
    assert!(part(&source, 0, MIB).await.is_err());
}
