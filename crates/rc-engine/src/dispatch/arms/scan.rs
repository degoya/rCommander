//! `Engine::dispatch` for the `scan` group (`registry/scan.rs`, RC-130-63).

/// The `scan` group's arms, in the order of its rows (`dispatch/arms.rs`).
macro_rules! arms {
    ($next:ident, $state:tt, $self:ident, { $($done:tt)* }) => {
        $next! { $state, $self, { $($done)*
            Command::ScanFiles { panel, paths, archives } => {
                on_heap(|| $self.scan_files(panel, &paths, archives)).await
            }
            Command::SaveScanReport { job, path } => {
                on_heap(|| $self.scan_save_report(job, &path)).await
            }
            Command::TestScanner {} => on_heap(|| $self.scan_test_scanner()).await,
        } }
    };
}
pub(crate) use arms;
