//! A stand-in for the system's drives, for the tests: drives that answer at once, slowly or
//! not at all, and a count of the questions; network drives mapped, disconnected and connected
//! again as Windows would, with files open on some; network shares mounted under `/Volumes` and
//! unmounted as macOS would (RC-110-40); portable devices behind a [`FakeHub`].

use std::{
    collections::HashMap,
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc::Receiver,
    },
    time::Duration,
};

use rc_vfs::{DeviceHub, PortableDevice, Vfs};

use super::{Details, DriveKind, DriveSource, DriveSpace, RawDrive, devices::NoDevices};

use crate::recover::LockOrRecover as _;

#[derive(Default)]
pub(crate) struct FakeDrives {
    drives: Mutex<Vec<RawDrive>>,
    /// How long a drive takes to answer, by id.
    slow: HashMap<String, Duration>,
    /// Drives that answer only once the test drops the sender, by id.
    held: HashMap<String, Mutex<Receiver<()>>>,
    /// Drives that answer "not ready".
    failing: Vec<String>,
    /// The ids asked, in order.
    asked: Mutex<Vec<String>>,
    /// Network drives with files open: disconnected only with force.
    busy: Vec<String>,
    /// Remembered network drives not connected: not ready until restored.
    disconnected: Mutex<Vec<String>>,
    /// How long the list takes.
    list_delay: Option<Duration>,
    /// How often the list was asked.
    listed: AtomicUsize,
    /// The portable devices; none unless set.
    devices: Option<Arc<FakeHub>>,
    /// Network shares are mounted at mount points, as on macOS.
    mount_points: bool,
}

impl FakeDrives {
    /// A drive `id` (also its label) of `kind` at `root`.
    pub(crate) fn with(self, id: &str, kind: DriveKind, root: impl Into<PathBuf>) -> Self {
        self.drives.lock_or_recover("fake.drives").push(RawDrive {
            id: id.to_owned(),
            label: id.to_owned(),
            kind,
            root: root.into(),
            remote: None,
        });
        self
    }

    /// A network drive `id` at `root`, mapped to `remote`.
    pub(crate) fn network(self, id: &str, root: impl Into<PathBuf>, remote: &str) -> Self {
        let fake = self.with(id, DriveKind::Network, root);
        if let Some(drive) = lock(&fake.drives).last_mut() {
            drive.remote = Some(remote.to_owned());
        }
        fake
    }

    /// Files on `id` are open.
    pub(crate) fn busy(mut self, id: &str) -> Self {
        self.busy.push(id.to_owned());
        self
    }

    /// The network drive `id` is remembered but not connected.
    pub(crate) fn disconnected(self, id: &str) -> Self {
        lock(&self.disconnected).push(id.to_owned());
        self
    }

    /// `id` takes `delay` to answer.
    pub(crate) fn slow(mut self, id: &str, delay: Duration) -> Self {
        self.slow.insert(id.to_owned(), delay);
        self
    }

    /// `id` answers only once the sender of `until` is dropped.
    pub(crate) fn held(mut self, id: &str, until: Receiver<()>) -> Self {
        self.held.insert(id.to_owned(), Mutex::new(until));
        self
    }

    /// Network shares are mounted under `/Volumes`, as on macOS.
    pub(crate) fn mount_points(mut self) -> Self {
        self.mount_points = true;
        self
    }

    /// The portable devices of `hub`.
    pub(crate) fn with_devices(mut self, hub: Arc<FakeHub>) -> Self {
        self.devices = Some(hub);
        self
    }

    /// The list takes `delay`.
    pub(crate) fn slow_list(mut self, delay: Duration) -> Self {
        self.list_delay = Some(delay);
        self
    }

    /// How often the list was asked.
    pub(crate) fn listed(&self) -> usize {
        self.listed.load(Ordering::SeqCst)
    }

    /// `id` answers that it is not ready.
    pub(crate) fn failing(mut self, id: &str) -> Self {
        self.failing.push(id.to_owned());
        self
    }

    /// The drive `id` is gone.
    pub(crate) fn unplug(&self, id: &str) {
        self.drives
            .lock_or_recover("fake.drives")
            .retain(|drive| drive.id != id);
    }

    /// The drive `id` of `kind` at `root` is there from now on.
    pub(crate) fn plug(&self, id: &str, kind: DriveKind, root: impl Into<PathBuf>) {
        lock(&self.drives).push(RawDrive {
            id: id.to_owned(),
            label: id.to_owned(),
            kind,
            root: root.into(),
            remote: None,
        });
    }

    /// How often `id` was asked.
    pub(crate) fn asked(&self, id: &str) -> usize {
        self.asked
            .lock_or_recover("fake.asked")
            .iter()
            .filter(|asked| *asked == id)
            .count()
    }
}

impl DriveSource for FakeDrives {
    fn drives(&self) -> Vec<RawDrive> {
        self.listed.fetch_add(1, Ordering::SeqCst);
        if let Some(delay) = self.list_delay {
            std::thread::sleep(delay);
        }
        lock(&self.drives).clone()
    }

    fn details(&self, root: &Path) -> io::Result<Details> {
        let id = lock(&self.drives)
            .clone()
            .into_iter()
            .find(|drive| drive.root == root)
            .map(|drive| drive.id)
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        self.asked.lock_or_recover("fake.asked").push(id.clone());
        if let Some(delay) = self.slow.get(&id) {
            std::thread::sleep(*delay);
        }
        if let Some(until) = self.held.get(&id) {
            let _ = lock(until).recv();
        }
        if self.failing.contains(&id) || lock(&self.disconnected).contains(&id) {
            return Err(io::Error::other("no medium"));
        }
        Ok(Details {
            volume: Some(format!("Volume {id}")),
            space: Some(DriveSpace {
                free: 1_000,
                total: 4_000,
            }),
        })
    }

    /// Maps as Windows does: a letter in use is `ERROR_ALREADY_ASSIGNED`, a server `offline`
    /// `ERROR_BAD_NETPATH`, a share `cancel` the person closing the credential dialog.
    fn map_network(&self, letter: char, remote: &str, _reconnect: bool) -> Result<(), u32> {
        let id = format!("{letter}:");
        let mut drives = lock(&self.drives);
        if drives.iter().any(|drive| drive.id == id) {
            return Err(85);
        }
        if remote.starts_with(r"\\offline\") {
            return Err(53);
        }
        if remote.ends_with(r"\cancel") {
            return Err(1223);
        }
        drives.push(RawDrive {
            id: id.clone(),
            label: id,
            kind: DriveKind::Network,
            root: PathBuf::from(format!("{letter}:\\")),
            remote: Some(remote.to_owned()),
        });
        Ok(())
    }

    /// Disconnects as Windows does: `ERROR_NOT_CONNECTED` for a drive that is no network
    /// drive, `ERROR_OPEN_FILES` for a busy one without force.
    fn unmap_network(&self, letter: char, force: bool) -> Result<(), u32> {
        let id = format!("{letter}:");
        let mut drives = lock(&self.drives);
        let Some(at) = drives
            .iter()
            .position(|drive| drive.id == id && drive.kind == DriveKind::Network)
        else {
            return Err(2250);
        };
        if !force && self.busy.contains(&id) {
            return Err(2401);
        }
        drives.remove(at);
        Ok(())
    }

    /// Connects as Windows does: `ERROR_NOT_CONNECTED` for a drive that is no network drive,
    /// `ERROR_BAD_NETPATH` for a share on a server `offline`.
    fn restore_network(&self, letter: char) -> Result<(), u32> {
        let id = format!("{letter}:");
        let remote = lock(&self.drives)
            .iter()
            .find(|drive| drive.id == id && drive.kind == DriveKind::Network)
            .and_then(|drive| drive.remote.clone())
            .ok_or(2250u32)?;
        if remote.starts_with(r"\\offline\") {
            return Err(53);
        }
        lock(&self.disconnected).retain(|drive| *drive != id);
        Ok(())
    }

    fn mounts_shares(&self) -> bool {
        self.mount_points
    }

    /// Mounts as macOS does: a server `offline` is `fnfErr`, a share `cancel` the person closing
    /// the credential dialog, a share `secret` `EAUTH`; a share mounted already stays as it is.
    fn mount_share(&self, url: &str) -> Result<(), i32> {
        let Some((_, share)) = url.rsplit_once('/') else {
            return Err(22);
        };
        if url.starts_with("smb://offline/") {
            return Err(-43);
        }
        match share {
            "cancel" => return Err(-128),
            "secret" => return Err(80),
            _ => {}
        }
        let id = format!("/Volumes/{share}");
        let mut drives = lock(&self.drives);
        if drives.iter().all(|drive| drive.id != id) {
            drives.push(RawDrive {
                id: id.clone(),
                label: share.to_owned(),
                kind: DriveKind::Network,
                root: PathBuf::from(&id),
                remote: Some(url.to_owned()),
            });
        }
        Ok(())
    }

    /// Unmounts as macOS does: `EINVAL` where no network share is mounted, `EBUSY` for a busy
    /// one without force.
    fn unmount_share(&self, point: &Path, force: bool) -> Result<(), i32> {
        let mut drives = lock(&self.drives);
        let Some(at) = drives
            .iter()
            .position(|drive| drive.root == point && drive.kind == DriveKind::Network)
        else {
            return Err(22);
        };
        if !force && self.busy.contains(&drives[at].id) {
            return Err(16);
        }
        drives.remove(at);
        Ok(())
    }

    fn device_hub(&self) -> Arc<dyn DeviceHub> {
        match &self.devices {
            Some(hub) => Arc::<FakeHub>::clone(hub),
            None => Arc::new(NoDevices),
        }
    }
}

/// Portable devices for the tests: each opens as `backend`, a file system of the test's (its
/// root's backend says which), or on the local backend for a root there (gvfs).
#[derive(Default)]
pub(crate) struct FakeHub {
    pub(crate) devices: Mutex<Vec<PortableDevice>>,
    pub(crate) backend: Option<Arc<dyn Vfs>>,
    /// How often a device was opened.
    pub(crate) opened: AtomicUsize,
}

impl DeviceHub for FakeHub {
    fn devices(&self) -> Vec<PortableDevice> {
        lock(&self.devices).clone()
    }

    fn open(&self, device: &PortableDevice) -> rc_vfs::Result<Option<Arc<dyn Vfs>>> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        if device.root.backend == rc_vfs::BackendId::Local {
            return Ok(None);
        }
        Ok(self.backend.clone())
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock_or_recover("fake.mutex")
}
