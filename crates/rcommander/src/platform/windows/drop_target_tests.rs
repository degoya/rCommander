//! The drop target and the reading of virtual files against a data object rebuilt here, through
//! the COM interfaces a source has: the list, a stream, a block of memory, and the start and the
//! end of an operation in the background. The object lives in this thread's apartment and is read
//! on another thread, as after a real drop. Its mail is a compound storage made here, of invented
//! words.

#![allow(
    non_snake_case,
    reason = "the methods have the names of the COM interfaces"
)]

use std::{fs, os::windows::ffi::OsStrExt, sync::Mutex, thread};

use windows::{
    Win32::{
        Foundation::{DV_E_FORMATETC, DV_E_TYMED, E_NOTIMPL, HGLOBAL as ComMemory},
        System::Com::{
            IAdviseSink, IBindCtx, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGM,
            STGM_CREATE, STGM_READ, STGM_READWRITE, STGM_SHARE_EXCLUSIVE, STGMEDIUM, STGMEDIUM_0,
            StructuredStorage::{
                CreateILockBytesOnHGlobal, IStorage, StgCreateDocfileOnILockBytes, StgOpenStorage,
            },
            TYMED_ISTORAGE, TYMED_ISTREAM,
        },
        UI::Shell::{
            IDataObjectAsyncCapability, IDataObjectAsyncCapability_Impl, SHCreateMemStream,
        },
    },
    core::{BOOL, HRESULT, HSTRING, PCWSTR, w},
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

use super::{source::Ole, *};
use crate::platform::{
    dropfiles,
    virtual_files::{
        store::store,
        tests::{encode, file, folder},
    },
};

/// What the source was told about its operation in the background.
type Told = Arc<Mutex<Vec<&'static str>>>;

#[implement(IDataObject, IDataObjectAsyncCapability)]
struct Rebuilt {
    /// The `CF_HDROP` block, for a source of files with paths.
    files: Option<Vec<u8>>,
    list: Option<Vec<u8>>,
    /// The bytes of each entry; every second one comes as a block of memory.
    contents: Vec<&'static [u8]>,
    /// The first stream of each storage, for the entries behind `contents`; handed out when asked
    /// for alone.
    storages: Vec<&'static str>,
    zone: Option<u32>,
    background: bool,
    told: Told,
}

fn memory(bytes: &[u8]) -> STGMEDIUM {
    // SAFETY: a moveable block of ours with room for `bytes` and some bytes behind, as a
    // rounded-up one has; locked for the copy, then the medium's.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, bytes.len() + 5);
        let at = GlobalLock(block).cast::<u8>();
        assert!(!at.is_null());
        ptr::write_bytes(at, 0, bytes.len() + 5);
        ptr::copy_nonoverlapping(bytes.as_ptr(), at, bytes.len());
        let _ = GlobalUnlock(block);
        STGMEDIUM {
            tymed: TYMED_HGLOBAL.0.cast_unsigned(),
            u: STGMEDIUM_0 {
                hGlobal: ComMemory(block),
            },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        }
    }
}

impl IDataObject_Impl for Rebuilt_Impl {
    fn GetData(&self, wanted: *const FORMATETC) -> ComResult<STGMEDIUM> {
        // SAFETY: the caller's request, valid for the call.
        let wanted = unsafe { *wanted };
        let block = |bytes: &Option<Vec<u8>>| {
            let bytes = bytes.as_ref().ok_or(DV_E_FORMATETC)?;
            Ok(memory(bytes))
        };
        if wanted.cfFormat == CF_HDROP {
            return block(&self.files);
        }
        if Some(wanted.cfFormat) == format(LIST) {
            return block(&self.list);
        }
        if Some(wanted.cfFormat) == format(ZONE) {
            return block(&self.zone.map(|zone| zone.to_le_bytes().to_vec()));
        }
        if Some(wanted.cfFormat) != format(CONTENTS) {
            return Err(DV_E_FORMATETC.into());
        }
        let index = usize::try_from(wanted.lindex).map_err(|_| DV_E_FORMATETC)?;
        let Some(bytes) = self.contents.get(index) else {
            // An entry that is a storage only, and only when nothing else is asked for.
            let storage = self.storages.get(index - self.contents.len());
            let alone = wanted.tymed == TYMED_ISTORAGE.0.cast_unsigned();
            return match storage.filter(|_| alone) {
                Some(first) => Ok(STGMEDIUM {
                    tymed: TYMED_ISTORAGE.0.cast_unsigned(),
                    u: STGMEDIUM_0 {
                        pstg: std::mem::ManuallyDrop::new(Some(compound(first))),
                    },
                    pUnkForRelease: std::mem::ManuallyDrop::new(None),
                }),
                None => Err(DV_E_TYMED.into()),
            };
        };
        if index % 2 == 1 {
            return Ok(memory(bytes));
        }
        // SAFETY: a stream over a copy of `bytes`.
        let stream = unsafe { SHCreateMemStream(Some(bytes)) };
        Ok(STGMEDIUM {
            tymed: TYMED_ISTREAM.0.cast_unsigned(),
            u: STGMEDIUM_0 {
                pstm: std::mem::ManuallyDrop::new(stream),
            },
            pUnkForRelease: std::mem::ManuallyDrop::new(None),
        })
    }

    fn QueryGetData(&self, wanted: *const FORMATETC) -> HRESULT {
        // SAFETY: the caller's request, valid for the call.
        let wanted = unsafe { *wanted }.cfFormat;
        let has = (wanted == CF_HDROP && self.files.is_some())
            || (Some(wanted) == format(LIST) && self.list.is_some());
        if has { S_OK } else { DV_E_FORMATETC }
    }

    fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> HRESULT {
        E_NOTIMPL
    }
    fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumFormatEtc(&self, _: u32) -> ComResult<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }
    fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> ComResult<u32> {
        Err(E_NOTIMPL.into())
    }
    fn DUnadvise(&self, _: u32) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn EnumDAdvise(&self) -> ComResult<IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

impl IDataObjectAsyncCapability_Impl for Rebuilt_Impl {
    fn SetAsyncMode(&self, _: BOOL) -> ComResult<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetAsyncMode(&self) -> ComResult<BOOL> {
        Ok(self.background.into())
    }
    fn StartOperation(&self, _: Ref<IBindCtx>) -> ComResult<()> {
        self.told.lock().expect("told").push("start");
        Ok(())
    }
    fn InOperation(&self) -> ComResult<BOOL> {
        Err(E_NOTIMPL.into())
    }
    fn EndOperation(&self, result: HRESULT, _: Ref<IBindCtx>, effect: u32) -> ComResult<()> {
        let taken = result.is_ok() && effect == DROPEFFECT_COPY.0;
        let word = if taken { "taken" } else { "given up" };
        self.told.lock().expect("told").push(word);
        Ok(())
    }
}

/// A ZIP's files as the Explorer hands them over.
fn zipped(background: bool) -> (IDataObject, Told) {
    let told = Told::default();
    let list = encode(&[
        file("a.txt", 5),
        file("dir\\b.txt", 4),
        folder("dir"),
        file("mail.msg", None),
    ]);
    let data = Rebuilt {
        files: None,
        list: Some(list),
        contents: vec![b"first", b"next", b""],
        storages: Vec::new(),
        zone: None,
        background,
        told: Arc::clone(&told),
    };
    (data.into(), told)
}

/// Enters, moves and drops `data` as OLE does with a source that allows `allowed`; the effects
/// after each step, and what the window hears.
fn drag(data: &IDataObject, allowed: DROPEFFECT) -> ([DROPEFFECT; 3], Option<Dropped>) {
    drag_with(data, allowed, MODIFIERKEYS_FLAGS::default())
}

/// [`drag`] with `keys` held.
fn drag_with(
    data: &IDataObject,
    allowed: DROPEFFECT,
    keys: MODIFIERKEYS_FLAGS,
) -> ([DROPEFFECT; 3], Option<Dropped>) {
    let (out, mut heard) = mpsc::unbounded();
    let target: IDropTarget = DropTarget::new(out, None).into();
    let at = POINTL::default();
    let mut effects = [allowed; 3];
    let [enter, over, drop] = &mut effects;
    // SAFETY: live interfaces of this thread; the effects are ours and outlive the calls.
    unsafe {
        target.DragEnter(data, keys, at, enter).expect("enter");
        target.DragOver(keys, at, over).expect("over");
        target.Drop(data, keys, at, drop).expect("drop");
    }
    (effects, heard.try_recv().ok())
}

const ALL: DROPEFFECT = DROPEFFECT(7);

#[test]
fn files_with_paths_are_taken_as_winit_took_them() {
    let _ole = Ole::init().expect("ole");
    let units = |path: &str| {
        std::ffi::OsStr::new(path)
            .encode_wide()
            .collect::<Vec<u16>>()
    };
    let paths = [units(r"C:\a.txt"), units(r"\\server\share\b")];
    let data: IDataObject = Rebuilt {
        files: Some(dropfiles::encode(&paths)),
        // Beside a list: the paths go first.
        list: Some(encode(&[file("a.txt", 1)])),
        contents: Vec::new(),
        storages: Vec::new(),
        zone: None,
        background: true,
        told: Told::default(),
    }
    .into();
    let (effects, heard) = drag(&data, ALL);
    // The drop leaves the effect as it came.
    assert_eq!(effects, [DROPEFFECT_COPY, DROPEFFECT_COPY, ALL]);
    let Some(Dropped::Files(taken)) = heard else {
        panic!("files, not {heard:?}");
    };
    assert_eq!(
        taken,
        [
            PathBuf::from(r"C:\a.txt"),
            PathBuf::from(r"\\server\share\b")
        ]
    );
}

/// Shift shows a move over the window where the source allows one; virtual files are only copied.
/// The drop itself answers no move of its own.
#[test]
fn shift_shows_a_move_for_files_with_paths_only() {
    let _ole = Ole::init().expect("ole");
    let path: Vec<u16> = std::ffi::OsStr::new(r"C:\a.txt").encode_wide().collect();
    let files: IDataObject = Rebuilt {
        files: Some(dropfiles::encode(&[path])),
        list: None,
        contents: Vec::new(),
        storages: Vec::new(),
        zone: None,
        background: true,
        told: Told::default(),
    }
    .into();
    let (effects, _) = drag_with(&files, ALL, MK_SHIFT);
    assert_eq!(effects, [DROPEFFECT_MOVE, DROPEFFECT_MOVE, ALL]);
    let (effects, _) = drag_with(&files, DROPEFFECT_COPY, MK_SHIFT);
    assert_eq!(effects, [DROPEFFECT_COPY; 3], "the source allows no move");
    assert_eq!(shown(DROPEFFECT_COPY, MK_SHIFT), DROPEFFECT_COPY);
    assert_eq!(shown(DROPEFFECT_NONE, MK_SHIFT), DROPEFFECT_NONE);
}

#[test]
fn what_is_no_file_is_not_taken() {
    let _ole = Ole::init().expect("ole");
    let data: IDataObject = Rebuilt {
        files: None,
        list: None,
        contents: Vec::new(),
        storages: Vec::new(),
        zone: None,
        background: false,
        told: Told::default(),
    }
    .into();
    let (effects, heard) = drag(&data, ALL);
    assert_eq!(effects, [DROPEFFECT_NONE; 3]);
    assert!(heard.is_none());
    // A source that allows no copy: the pointer says so.
    let (move_only, _told) = zipped(false);
    let (effects, _) = drag(&move_only, DROPEFFECT(2));
    assert_eq!(effects[..2], [DROPEFFECT_NONE; 2]);
}

#[test]
fn virtual_files_are_read_on_another_thread() {
    let _ole = Ole::init().expect("ole");
    for background in [true, false] {
        let (data, told) = zipped(background);
        let (effects, heard) = drag(&data, ALL);
        assert_eq!(effects, [DROPEFFECT_COPY; 3]);
        let Some(Dropped::Virtual(offered)) = heard else {
            panic!("virtual files, not {heard:?}");
        };
        let root = tempfile::tempdir().expect("temp dir");
        let at = root.path().join("1");
        let to = at.clone();
        let stored = thread::spawn(move || {
            let source = offered.open().expect("open");
            let stored = store(source.as_ref(), &to, &Arc::default(), &|_| {});
            source.finish(stored.is_ok());
            stored
        })
        .join()
        .expect("read")
        .expect("stored");
        assert_eq!(stored.paths, [at.join("a.txt"), at.join("dir")]);
        assert_eq!(stored.refused, 1, "the entry without bytes");
        assert_eq!(fs::read(at.join("a.txt")).expect("a"), b"first");
        // A block of memory, without what it was rounded up by.
        assert_eq!(fs::read(at.join(r"dir\b.txt")).expect("b"), b"next");
        let expected: &[&str] = if background { &["start", "taken"] } else { &[] };
        assert_eq!(*told.lock().expect("told"), expected);
    }
}

#[test]
fn a_source_that_waits_is_told_when_nobody_reads() {
    let _ole = Ole::init().expect("ole");
    let (data, told) = zipped(true);
    let (_, heard) = drag(&data, ALL);
    assert_eq!(*told.lock().expect("told"), ["start"]);
    drop(heard);
    assert_eq!(*told.lock().expect("told"), ["start", "given up"]);
}

const NEW: STGM = STGM(STGM_CREATE.0 | STGM_READWRITE.0 | STGM_SHARE_EXCLUSIVE.0);
const LOOK: STGM = STGM(STGM_READ.0 | STGM_SHARE_EXCLUSIVE.0);
const PROPERTIES: &str = "__properties_version1.0";
const SUBJECT: PCWSTR = w!("__substg1.0_0037001F");
const ATTACHED: PCWSTR = w!("__attach_version1.0_#00000000");
/// Larger than what a compound file keeps in its small blocks.
const LARGE: usize = 300_000;

/// A compound storage in memory with one stream `first`, and a large one in a storage below.
fn compound(first: &str) -> IStorage {
    let first = HSTRING::from(first);
    // SAFETY: storages and streams of ours on this thread, names that end in NUL, and buffers that
    // outlive each call.
    unsafe {
        let bytes = CreateILockBytesOnHGlobal(None, true).expect("bytes");
        let root = StgCreateDocfileOnILockBytes(&bytes, NEW, 0).expect("storage");
        let write = |storage: &IStorage, name: PCWSTR, bytes: &[u8]| {
            let stream = storage.CreateStream(name, NEW, 0, 0).expect("stream");
            let count = u32::try_from(bytes.len()).expect("few bytes");
            let written = stream.Write(bytes.as_ptr().cast(), count, None);
            written.ok().expect("written");
        };
        write(&root, PCWSTR(first.as_ptr()), b"invented");
        let below = root.CreateStorage(ATTACHED, NEW, 0, 0).expect("below");
        write(&below, SUBJECT, &vec![b'x'; LARGE]);
        root
    }
}

/// The length of the stream `name` and its first bytes.
fn look(storage: &IStorage, name: PCWSTR) -> (u64, Vec<u8>) {
    let mut bytes = vec![0_u8; 8];
    let mut stat = windows::Win32::System::Com::STATSTG::default();
    // SAFETY: a storage of this thread; the buffer has room for the 8 bytes asked for.
    unsafe {
        let stream = storage.OpenStream(name, None, LOOK, 0).expect("stream");
        let flag = windows::Win32::System::Com::STATFLAG_NONAME;
        stream.Stat(&raw mut stat, flag).expect("stat");
        stream
            .Read(bytes.as_mut_ptr().cast(), 8, None)
            .ok()
            .expect("read");
    }
    (stat.cbSize, bytes)
}

#[test]
fn a_whole_mail_is_written_as_a_compound_file() {
    let _ole = Ole::init().expect("ole");
    let data: IDataObject = Rebuilt {
        files: None,
        list: Some(encode(&[
            file("a.txt", 1),
            file("RE: Offer.msg", None),
            file("chart.xls", None),
        ])),
        contents: vec![b"a"],
        storages: vec![PROPERTIES, "Workbook"],
        zone: Some(3),
        background: false,
        told: Told::default(),
    }
    .into();
    let (_, heard) = drag(&data, ALL);
    let Some(Dropped::Virtual(offered)) = heard else {
        panic!("virtual files, not {heard:?}");
    };
    let root = tempfile::tempdir().expect("temp dir");
    let at = root.path().join("1");
    let source = offered.open().expect("open");
    assert_eq!(source.zone(), Some(3));
    let stored = store(source.as_ref(), &at, &Arc::default(), &|_| {}).expect("stored");
    let mail = at.join("RE_ Offer.msg");
    assert_eq!(stored.paths, [at.join("a.txt"), mail.clone()]);
    assert_eq!(stored.refused, 1, "a storage that is no mail");
    assert_eq!(fs::read_dir(&at).expect("folder").count(), 2);
    // SAFETY: a file of ours nobody has open, and a name that ends in NUL.
    let written = unsafe {
        StgOpenStorage(
            &HSTRING::from(mail.as_path()),
            None::<&IStorage>,
            LOOK,
            None,
            0,
        )
    };
    let written = written.expect("a compound file");
    let first = HSTRING::from(PROPERTIES);
    let first = PCWSTR(first.as_ptr());
    assert_eq!(look(&written, first), (8, b"invented".to_vec()));
    // SAFETY: as above.
    let below = unsafe { written.OpenStorage(ATTACHED, None::<&IStorage>, LOOK, ptr::null(), 0) }
        .expect("below");
    assert_eq!(look(&below, SUBJECT), (LARGE as u64, vec![b'x'; 8]));
}

#[test]
fn a_source_that_names_no_zone_says_nothing() {
    let _ole = Ole::init().expect("ole");
    let (data, _told) = zipped(false);
    let (_, heard) = drag(&data, ALL);
    let Some(Dropped::Virtual(offered)) = heard else {
        panic!("virtual files, not {heard:?}");
    };
    assert_eq!(offered.open().expect("open").zone(), None);
}
