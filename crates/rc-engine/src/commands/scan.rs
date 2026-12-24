//! The virus check's commands (RC-130-63): `scan.files` starts a check as a job of the queue,
//! `scan.test_scanner` is a person's trial of the scanner, `scan.save_report` writes a finished
//! check's report. While `scan.enabled` is off the first two answer `scan_off`; a report that is
//! there can still be saved, which checks nothing.

use std::io::Write;

use rc_ops::{Arrived, JobId, JobKind, JobOptions, JobReport, JobSpec, OpsError};
use rc_vfs::{BackendId, VfsError, VfsPath};

use crate::{
    Engine, EngineError, Outcome, PanelId, ScanError, ScanOutcome, read_guard, recover::LogPanic,
    scans::report_text,
};

impl Engine {
    /// `scan.files`: the files and folders of `panel` - the named ones, else the selection, else
    /// the entry under the cursor - are read one after the other and shown to the scanner. Under
    /// MCP only what lies on this computer, an archive's file included, and nothing the read guard
    /// keeps: what is named is judged here, what lies in a folder or an archive by the job.
    ///
    /// A person's files may lie on a server or a plugin's drive (RC-130-65). The job counts them and
    /// asks with their number and size (`rc_ops::Question::ScanVolume`) before it loads one.
    pub(crate) async fn scan_files(
        &self,
        panel: Option<PanelId>,
        paths: &[String],
        archives: bool,
    ) -> Result<Outcome, EngineError> {
        self.refuse_scan_off().await?;
        let sources = self.located_sources(self.resolve(panel), paths).await?;
        if read_guard::from_mcp() {
            refuse_kept(&sources).await?;
        }
        let scanner = self.scanner().await;
        let there = scanner.info().await;
        scanner.close().await;
        there.map_err(|reason| OpsError::ScanNoScanner { reason })?;
        self.ready_for_scan(&sources).await?;
        let spec = JobSpec {
            kind: JobKind::Scan {
                sources,
                archives,
                written: None,
            },
            options: JobOptions::default(),
        };
        let list = self.tool_list().await;
        Ok(Outcome::job(self.submit_job(spec, None, list)?))
    }

    /// Checks the files an operation has just brought to this computer (RC-130-66): they are there,
    /// so nothing is opened first, and whether a scanner answers the job itself finds out.
    pub(crate) async fn check_arrived(&self, arrived: Arrived) -> Result<(), EngineError> {
        let list = self.tool_list().await;
        self.inner.ops.check_arrived(arrived, list)?;
        Ok(())
    }

    /// What the job reads its files with: the limits for archives and the UnRAR program as they are
    /// set now, the retries of a lost connection, and the file system of every source.
    async fn ready_for_scan(&self, sources: &[VfsPath]) -> Result<(), EngineError> {
        self.read_archive_limits().await;
        self.unrar_program().await;
        self.apply_transfer_settings().await;
        for source in sources {
            if let BackendId::Archive { outer, .. } = &source.backend {
                self.open_server(outer).await?;
            }
        }
        self.open_sources(sources).await
    }

    /// `scan.test_scanner`: the harmless test pattern and a harmless text, from memory.
    pub(crate) async fn scan_test_scanner(&self) -> Result<Outcome, EngineError> {
        let test = self.try_scanner().await?;
        Ok(Outcome::Scan(Box::new(ScanOutcome::Tested(test))))
    }

    /// `scan.save_report`: the report of the check `job` into the new file `path` on this machine,
    /// UTF-8. A file that is there stays.
    pub(crate) async fn scan_save_report(
        &self,
        job: JobId,
        path: &str,
    ) -> Result<Outcome, EngineError> {
        let Some(JobReport::Scanned { report }) = self.inner.ops.job(job)?.report else {
            return Err(ScanError::NoReport.into());
        };
        let file = self
            .local_list_file(self.resolve(None), path)
            .map_err(|_| ScanError::ReportNotLocal)?;
        let written = {
            let file = file.clone();
            tokio::task::spawn_blocking(move || {
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&file)?
                    .write_all(report_text(&report).as_bytes())
            })
            .await
            .log_panic("engine.scan_save_report")
        };
        match written {
            Ok(Ok(())) => Ok(Outcome::Scan(Box::new(ScanOutcome::ReportSaved {
                path: VfsPath::local(file),
            }))),
            Ok(Err(error)) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                Err(ScanError::ReportExists.into())
            }
            Ok(Err(error)) => Err(VfsError::from_io(error, file).into()),
            Err(error) => {
                Err(VfsError::from_io(std::io::Error::other(error.to_string()), file).into())
            }
        }
    }
}

/// Refuses what an agent names that is not on this computer - an archive lies where its file does -
/// or that the read guard keeps from it: the archive file and the entry alike.
async fn refuse_kept(sources: &[VfsPath]) -> Result<(), EngineError> {
    let mut files = Vec::with_capacity(sources.len());
    let mut entries = Vec::new();
    for source in sources {
        let file = match &source.backend {
            BackendId::Archive { outer, .. } => {
                entries.push(source.path.clone());
                outer.as_ref()
            }
            _ => source,
        };
        if file.backend != BackendId::Local {
            return Err(ScanError::LocalOnly.into());
        }
        files.push(file.path.clone());
    }
    let Some(guard) = read_guard::current(&BackendId::Local) else {
        return Ok(());
    };
    guard.check_all(files).await?;
    guard.by_name().check_all(entries).await
}

#[cfg(test)]
#[path = "scan_tests.rs"]
mod tests;
