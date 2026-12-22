//! The queue's case of the measurements (RC-120-88, `scripts/perf.sh --cases`): F5 on many
//! selected files, which becomes one job per file (RC-010-14).
//!
//! `perf queue-batch <files>` prints `queue_batch_files`, `queue_batch_submit` - the jobs accepted
//! into a stopped list, so none of them runs beside the measurement - and `queue_batch_read` - one
//! reading of the whole queue, as the queue window takes it - in milliseconds. No file is touched.

use std::{error::Error, sync::Arc, time::Instant};

use rc_ops::{Backend, JobKind, JobOptions, JobSpec, Queue, QueueConfig, per_item};
use rc_vfs::{BackendId, LocalFs, VfsPath};

pub(super) fn run(files: usize) -> Result<(), Box<dyn Error>> {
    let queue = Queue::new(QueueConfig::default(), Arc::new(|_| {}));
    queue.register(BackendId::Local, Backend::new(Arc::new(LocalFs::new())));
    let list = queue.create_list("held")?.id;
    let specs = per_item(JobSpec {
        kind: JobKind::Copy {
            sources: (0..files)
                .map(|index| VfsPath::local(format!("/rc-perf-from/file-{index:06}.txt")))
                .collect(),
            target: VfsPath::local("/rc-perf-to"),
        },
        options: JobOptions::default(),
    });
    let millis = |started: Instant| started.elapsed().as_secs_f64() * 1000.0;
    let started = Instant::now();
    queue.submit_batch(specs, list)?;
    let submitted = millis(started);
    let started = Instant::now();
    let read = queue.entries().len();
    let reading = millis(started);
    if read != files {
        return Err(format!("{read} jobs in the queue, not {files}").into());
    }
    println!("queue_batch_files\t{files}");
    println!("queue_batch_submit\t{submitted:.1}");
    println!("queue_batch_read\t{reading:.1}");
    Ok(())
}
