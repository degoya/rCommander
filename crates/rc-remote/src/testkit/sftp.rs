//! The test server's `sftp` subsystem: a directory on disk served as `/`, answering the way
//! OpenSSH's `sftp-server` does - a path that is not a directory is "no such file", "exists",
//! "is a directory" and "not empty" are a bare "failure", and `RENAME` does not replace.
//!
//! [`SftpServe::hostile_names`] are listed in every directory before its real entries, as a
//! hostile server would; [`SftpServe::block`] is how many names one `READDIR` answers.
//! [`SftpServe::fold_case`] makes it a server that folds case on any disk, as OpenSSH on NTFS
//! or APFS does (RC-080-60). [`SftpServe::requests`] notes what was asked (RC-120-27).

use std::{
    collections::{HashMap, VecDeque},
    fs::{self, OpenOptions},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};

use russh::{Channel, server::Msg};
use russh_sftp::protocol::{
    Attrs, Data, ExtendedReply, File, FileAttributes, Handle, Name, OpenFlags, Packet, SftpHandle,
    Status, StatusCode, Version,
};

use super::{
    SftpFaults, SftpRequests,
    sftp_copy::{self, COPY_DATA, CopyData, STATVFS, wire_string},
    sftp_files as files,
};

/// The rename that replaces its target; version "1".
const POSIX_RENAME: &str = "posix-rename@openssh.com";

/// The most bytes one `READ` answers.
const READ_MAX: u32 = 256 * 1024;

/// What the subsystem serves.
#[derive(Debug, Clone)]
pub struct SftpServe {
    /// The directory served as `/`.
    pub root: PathBuf,
    /// The home directory, what `realpath(".")` answers.
    pub home: String,
    /// Names listed in every directory before its real entries.
    pub hostile_names: Vec<String>,
    /// Names per `READDIR` answer.
    pub block: usize,
    /// Each name of a path finds an existing entry that differs from it only in ASCII case.
    pub fold_case: bool,
    /// Offers `posix-rename@openssh.com`, the rename that replaces, as OpenSSH does (RC-110-25).
    pub posix_rename: bool,
    /// Offers `copy-data`, a copy the server makes itself (RC-130-87).
    pub copy_data: bool,
    /// A folder that is a file system of its own, told through `statvfs@openssh.com`: nothing is
    /// renamed into or out of it. Without one that extension is not offered.
    pub mounted: Option<String>,
    /// Every request but the data (`READ`, `WRITE`, `READDIR`), as it arrives.
    pub requests: SftpRequests,
    /// What it does wrong, set while it runs (RC-130-82).
    pub faults: SftpFaults,
    /// `sudo` on the same server, for its files as root (RC-120-78); none when `None`.
    pub sudo: Option<super::Sudo>,
}

impl SftpServe {
    /// `root` served as `/`, home `/`, 100 names per block, nothing hostile.
    #[must_use]
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            home: "/".to_owned(),
            hostile_names: Vec::new(),
            block: 100,
            fold_case: false,
            posix_rename: false,
            copy_data: false,
            mounted: None,
            requests: SftpRequests::default(),
            faults: SftpFaults::default(),
            sudo: None,
        }
    }
}

/// Serves SFTP on `channel` until the client closes it.
pub(super) fn serve(channel: Channel<Msg>, options: SftpServe) {
    let handler = Served {
        options,
        handles: HashMap::new(),
        next: 0,
    };
    tokio::spawn(russh_sftp::server::run(channel.into_stream(), handler));
}

enum Opened {
    File(fs::File),
    Dir(VecDeque<File>),
}

struct Served {
    options: SftpServe,
    handles: HashMap<SftpHandle, Opened>,
    next: u64,
}

/// The status `sftp-server` answers for an error of the file system.
fn status(error: &io::Error) -> StatusCode {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => StatusCode::NoSuchFile,
        io::ErrorKind::PermissionDenied => StatusCode::PermissionDenied,
        io::ErrorKind::InvalidInput | io::ErrorKind::InvalidFilename => StatusCode::BadMessage,
        io::ErrorKind::Unsupported => StatusCode::OpUnsupported,
        _ => StatusCode::Failure,
    }
}

fn ok(id: u32) -> Status {
    Status {
        id,
        status_code: StatusCode::Ok,
        error_message: "Ok".to_owned(),
        language_tag: "en-US".to_owned(),
    }
}

fn done(id: u32, result: io::Result<()>) -> Result<Status, StatusCode> {
    result.map(|()| ok(id)).map_err(|error| status(&error))
}

fn attrs(metadata: io::Result<fs::Metadata>) -> Result<FileAttributes, StatusCode> {
    metadata
        .map(|metadata| FileAttributes::from(&metadata))
        .map_err(|error| status(&error))
}

impl Served {
    /// `wire` made absolute against the home directory and folded, as the server names it.
    fn absolute(&self, wire: &str) -> String {
        let joined = if wire.starts_with('/') {
            wire.to_owned()
        } else {
            format!("{}/{wire}", self.options.home)
        };
        let mut parts: Vec<&str> = Vec::new();
        for part in joined.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    parts.pop();
                }
                name => parts.push(name),
            }
        }
        format!("/{}", parts.join("/"))
    }

    /// Where `wire` lies on disk; never above the root.
    fn local(&self, wire: &str) -> PathBuf {
        let mut path = self.options.root.clone();
        for component in Path::new(&self.absolute(wire)).components() {
            if let Component::Normal(name) = component {
                let found = if self.options.fold_case {
                    files::folded(&path, name)
                } else {
                    None
                };
                path.push(found.as_deref().unwrap_or(name));
            }
        }
        path
    }

    fn handle(&mut self, opened: Opened) -> SftpHandle {
        self.next += 1;
        let handle = SftpHandle::from(format!("h{}", self.next));
        self.handles.insert(handle.clone(), opened);
        handle
    }

    fn file(&mut self, handle: &SftpHandle) -> Result<&mut fs::File, StatusCode> {
        match self.handles.get_mut(handle) {
            Some(Opened::File(file)) => Ok(file),
            _ => Err(StatusCode::Failure),
        }
    }

    /// The open file of `handle` once more, for a request on two of them.
    fn shared(&mut self, handle: &SftpHandle) -> Result<fs::File, StatusCode> {
        let file = self.file(handle)?;
        file.try_clone().map_err(|error| status(&error))
    }

    /// Whether `wire` lies on the second file system ([`SftpServe::mounted`]).
    fn on_mounted(&self, wire: &str) -> bool {
        let mounted = self.options.mounted.as_deref();
        mounted.is_some_and(|mounted| Path::new(&self.absolute(wire)).starts_with(mounted))
    }

    fn entry(&self, dir: &Path, name: String) -> File {
        let found = attrs(fs::symlink_metadata(dir.join(&name))).unwrap_or_else(|_| {
            let mut bare = FileAttributes::empty();
            bare.set_regular(true);
            bare
        });
        File::new(name, found)
    }
}

impl russh_sftp::server::Handler for Served {
    type Error = StatusCode;

    fn unimplemented(&self) -> Self::Error {
        StatusCode::OpUnsupported
    }

    async fn init(
        &mut self,
        _version: u32,
        _extensions: HashMap<String, String>,
    ) -> Result<Version, Self::Error> {
        let mut version = Version::new();
        if self.options.posix_rename {
            version
                .extensions
                .insert(POSIX_RENAME.to_owned(), "1".to_owned());
        }
        if self.options.copy_data {
            version
                .extensions
                .insert(COPY_DATA.to_owned(), "1".to_owned());
        }
        if self.options.mounted.is_some() {
            version
                .extensions
                .insert(STATVFS.to_owned(), "2".to_owned());
        }
        Ok(version)
    }

    async fn extended(
        &mut self,
        id: u32,
        request: String,
        data: Vec<u8>,
    ) -> Result<Packet, Self::Error> {
        self.options.requests.note("extended", &request);
        let mut rest = data.as_slice();
        match request.as_str() {
            COPY_DATA if self.options.copy_data => {
                let copy = CopyData::parse(&data).ok_or(StatusCode::BadMessage)?;
                let (from, to) = (self.shared(&copy.from)?, self.shared(&copy.to)?);
                copy.run(from, to, &self.options.faults).await?;
                return Ok(Packet::Status(ok(id)));
            }
            STATVFS if self.options.mounted.is_some() => {
                let path = wire_string(&mut rest).ok_or(StatusCode::BadMessage)?;
                let data = sftp_copy::statvfs(u64::from(self.on_mounted(&path)));
                return Ok(Packet::ExtendedReply(ExtendedReply { id, data }));
            }
            POSIX_RENAME if self.options.posix_rename => {}
            _ => return Err(StatusCode::OpUnsupported),
        }
        let (Some(oldpath), Some(newpath)) = (wire_string(&mut rest), wire_string(&mut rest))
        else {
            return Err(StatusCode::BadMessage);
        };
        if self.on_mounted(&oldpath) != self.on_mounted(&newpath) {
            return Err(StatusCode::Failure);
        }
        let (from, to) = (self.local(&oldpath), self.local(&newpath));
        done(id, fs::rename(from, to)).map(Packet::Status)
    }

    async fn realpath(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        self.options.requests.note("realpath", &path);
        Ok(Name {
            id,
            files: vec![File::dummy(self.absolute(&path))],
        })
    }

    async fn stat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.options.requests.note("stat", &path);
        let attrs = attrs(fs::metadata(self.local(&path)))?;
        Ok(Attrs { id, attrs })
    }

    async fn lstat(&mut self, id: u32, path: String) -> Result<Attrs, Self::Error> {
        self.options.requests.note("lstat", &path);
        let mut attrs = attrs(fs::symlink_metadata(self.local(&path)))?;
        self.options.faults.own(&self.absolute(&path), &mut attrs);
        Ok(Attrs { id, attrs })
    }

    async fn fstat(&mut self, id: u32, handle: SftpHandle) -> Result<Attrs, Self::Error> {
        self.options.requests.note("fstat", "");
        let attrs = attrs(self.file(&handle)?.metadata())?;
        Ok(Attrs { id, attrs })
    }

    async fn open(
        &mut self,
        id: u32,
        filename: String,
        pflags: OpenFlags,
        attrs: FileAttributes,
    ) -> Result<Handle, Self::Error> {
        self.options.requests.note("open", &filename);
        #[cfg_attr(
            not(unix),
            expect(unused_mut, reason = "the rights are set on Unix only")
        )]
        let mut options = OpenOptions::from(pflags);
        // As OpenSSH's `sftp-server`: the rights asked for apply to a file the open creates.
        #[cfg(unix)]
        if let Some(mode) = attrs.permissions {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(mode & 0o7777);
        }
        #[cfg(not(unix))]
        let _ = attrs;
        let file = options
            .open(self.local(&filename))
            .map_err(|error| status(&error))?;
        let handle = self.handle(Opened::File(file));
        Ok(Handle { id, handle })
    }

    async fn read(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        len: u32,
    ) -> Result<Data, Self::Error> {
        let file = self.file(&handle)?;
        let mut data = vec![0; len.min(READ_MAX) as usize];
        let read = file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| file.read(&mut data))
            .map_err(|error| status(&error))?;
        if read == 0 {
            return Err(StatusCode::Eof);
        }
        data.truncate(read);
        self.options.faults.sent(read);
        Ok(Data { id, data })
    }

    async fn write(
        &mut self,
        id: u32,
        handle: SftpHandle,
        offset: u64,
        data: Vec<u8>,
    ) -> Result<Status, Self::Error> {
        let cut = self.options.faults.cut(data.len());
        let file = self.file(&handle)?;
        if let Some((kept, answer)) = cut {
            file.write_all(&data[..kept])
                .map_err(|error| status(&error))?;
            return Err(answer);
        }
        let written = file
            .seek(SeekFrom::Start(offset))
            .and_then(|_| file.write_all(&data));
        done(id, written)
    }

    async fn close(&mut self, id: u32, handle: SftpHandle) -> Result<Status, Self::Error> {
        self.options.requests.note("close", "");
        self.handles.remove(&handle);
        Ok(ok(id))
    }

    async fn opendir(&mut self, id: u32, path: String) -> Result<Handle, Self::Error> {
        self.options.requests.note("opendir", &path);
        let dir = self.local(&path);
        let mut names: Vec<String> = fs::read_dir(&dir)
            .map_err(|error| status(&error))?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        let mut listing: VecDeque<File> = [".", ".."]
            .into_iter()
            .map(|name| self.entry(&dir, name.to_owned()))
            .collect();
        listing.extend(
            self.options
                .hostile_names
                .iter()
                .map(|name| File::new(name.clone(), FileAttributes::dummy())),
        );
        listing.extend(names.into_iter().map(|name| self.entry(&dir, name)));
        let handle = self.handle(Opened::Dir(listing));
        Ok(Handle { id, handle })
    }

    async fn readdir(&mut self, id: u32, handle: SftpHandle) -> Result<Name, Self::Error> {
        let block = self.options.block.max(1);
        let Some(Opened::Dir(listing)) = self.handles.get_mut(&handle) else {
            return Err(StatusCode::Failure);
        };
        if listing.is_empty() {
            return Err(StatusCode::Eof);
        }
        let take = block.min(listing.len());
        Ok(Name {
            id,
            files: listing.drain(..take).collect(),
        })
    }

    async fn remove(&mut self, id: u32, filename: String) -> Result<Status, Self::Error> {
        self.options.requests.note("remove", &filename);
        done(id, fs::remove_file(self.local(&filename)))
    }

    async fn mkdir(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.options.requests.note("mkdir", &path);
        done(id, files::make_dir(&self.local(&path), &attrs))
    }

    async fn rmdir(&mut self, id: u32, path: String) -> Result<Status, Self::Error> {
        self.options.requests.note("rmdir", &path);
        done(id, fs::remove_dir(self.local(&path)))
    }

    async fn rename(
        &mut self,
        id: u32,
        oldpath: String,
        newpath: String,
    ) -> Result<Status, Self::Error> {
        self.options.requests.note("rename", &oldpath);
        let (from, to) = (self.local(&oldpath), self.local(&newpath));
        let apart = self.on_mounted(&oldpath) != self.on_mounted(&newpath);
        if apart || fs::symlink_metadata(&to).is_ok() {
            return Err(StatusCode::Failure);
        }
        done(id, fs::rename(from, to))
    }

    async fn setstat(
        &mut self,
        id: u32,
        path: String,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        self.options.requests.note("setstat", &path);
        let changed = files::change(&self.local(&path), &attrs);
        done(id, changed)
    }

    async fn fsetstat(
        &mut self,
        id: u32,
        handle: SftpHandle,
        attrs: FileAttributes,
    ) -> Result<Status, Self::Error> {
        let owner = files::owner(&attrs);
        self.options.requests.note("fsetstat", &owner);
        done(id, files::change_open(self.file(&handle)?, &attrs))
    }

    async fn readlink(&mut self, id: u32, path: String) -> Result<Name, Self::Error> {
        self.options.requests.note("readlink", &path);
        let target = fs::read_link(self.local(&path)).map_err(|error| status(&error))?;
        Ok(Name {
            id,
            files: vec![File::dummy(target.to_string_lossy())],
        })
    }

    async fn symlink(
        &mut self,
        id: u32,
        linkpath: String,
        targetpath: String,
    ) -> Result<Status, Self::Error> {
        done(id, files::make_link(&targetpath, &self.local(&linkpath)))
    }
}
