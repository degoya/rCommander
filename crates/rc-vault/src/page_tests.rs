use super::*;
use crate::{
    MasterPassword,
    kdf::{KdfParams, SALT_LEN, VaultKey, derive_key, wipe_hook},
};

fn refused<T>() -> io::Result<T> {
    Err(io::Error::from(io::ErrorKind::PermissionDenied))
}

fn is_locked(memory: &KeyMemory) -> bool {
    matches!(&memory.0, Place::Page(page) if page.locked)
}

fn derived() -> VaultKey {
    let params = KdfParams {
        m_cost_kib: 64,
        t_cost: 1,
        p_cost: 1,
    };
    let password = MasterPassword::new("correct horse".to_owned());
    derive_key(&password, &[7; SALT_LEN], params).expect("derives")
}

/// Whether the system states the page at `bytes` as locked: the flag `lo` in `smaps`.
#[cfg(target_os = "linux")]
fn system_says_locked(bytes: &[u8]) -> bool {
    let address = bytes.as_ptr().addr();
    let smaps = std::fs::read_to_string("/proc/self/smaps").expect("smaps");
    let mut within = false;
    for line in smaps.lines() {
        let first = line.split(' ').next().unwrap_or_default();
        if let Some((from, to)) = first.split_once('-') {
            let at = |hex| usize::from_str_radix(hex, 16).expect("an address");
            within = (at(from)..at(to)).contains(&address);
        } else if within && let Some(flags) = line.strip_prefix("VmFlags:") {
            return flags.split_whitespace().any(|flag| flag == "lo");
        }
    }
    panic!("the key's page is not in smaps");
}

#[test]
fn new_memory_is_zeroed_locked_and_holds_what_is_written() {
    let mut memory = KeyMemory::new();
    assert!(is_locked(&memory));
    assert_eq!(memory.bytes(), [0; KEY_LEN]);
    memory.bytes_mut().fill(0x5A);
    assert_eq!(memory.bytes(), [0x5A; KEY_LEN]);
}

/// A lock is not counted: each key has a page of its own, so freeing one key leaves the others
/// locked, as the new one when a changed password drops the old.
#[test]
fn freeing_one_key_leaves_the_others_locked() {
    let mut keys: Vec<KeyMemory> = (1..=4_u8)
        .map(|byte| {
            let mut memory = KeyMemory::new();
            memory.bytes_mut().fill(byte);
            memory
        })
        .collect();
    // No page is smaller than 4 KiB.
    let mut pages: Vec<_> = keys
        .iter()
        .map(|key| key.bytes().as_ptr().addr() / 4096)
        .collect();
    pages.sort_unstable();
    pages.dedup();
    assert_eq!(pages.len(), 4);

    drop(keys.remove(1));
    for (key, byte) in keys.iter().zip([1, 3, 4]) {
        assert_eq!(key.bytes(), [byte; KEY_LEN]);
        assert!(is_locked(key));
        #[cfg(target_os = "linux")]
        assert!(system_says_locked(key.bytes()));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn the_system_states_a_derived_keys_page_as_locked() {
    assert!(system_says_locked(derived().bytes()));
    // What the test reads tells the two apart.
    let (plain, _) = KeyMemory::from_steps(Page::map, |_| refused());
    assert!(!system_says_locked(plain.bytes()));
}

/// The key is wiped when it is dropped, whichever memory it lies in.
#[test]
fn a_refused_lock_or_page_still_gives_memory_that_is_wiped() {
    let no_lock = KeyMemory::from_steps(Page::map, |_| refused());
    let no_page = KeyMemory::from_steps(refused, |_| unreachable!("there is no page to lock"));
    for (mut memory, why) in [no_lock, no_page] {
        assert_eq!(
            why.expect("the reason").kind(),
            io::ErrorKind::PermissionDenied
        );
        assert!(!is_locked(&memory));
        assert_eq!(memory.bytes(), [0; KEY_LEN]);
        memory.bytes_mut().fill(0x5A);
        let before = wipe_hook::wiped();
        drop(VaultKey::from_memory(memory));
        assert_eq!(wipe_hook::wiped(), before + 1);
    }
}

/// A key moves to another thread and is read there, as from the blocking pool into the vault.
#[test]
fn a_key_moves_between_threads() {
    let key = std::thread::spawn(derived).join().expect("the thread");
    assert_eq!(key.bytes(), derived().bytes());
}

/// The system itself refuses the lock: [`without_the_right_to_lock`] in a process of its own that
/// may lock nothing.
#[cfg(target_os = "linux")]
#[test]
fn a_system_that_refuses_the_lock_is_noted_once() {
    let program = std::env::current_exe().expect("this program");
    let output = std::process::Command::new("sh")
        .args(["-c", "ulimit -l 0 && exec \"$0\" \"$@\""])
        .arg(program)
        .args(["--exact", "page::tests::without_the_right_to_lock"])
        .args(["--ignored", "--nocapture"])
        .output()
        .expect("starts");
    let said = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{said}");
    assert!(said.contains("1 passed"), "{said}");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "needs a process that may lock no memory; a_system_that_refuses_the_lock_is_noted_once runs it"]
fn without_the_right_to_lock() {
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Log(Arc<Mutex<Vec<u8>>>);
    impl io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("the log").write(bytes)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    // Root may lock whatever the limit says: nothing to see then.
    let may_lock_anyway = is_locked(&KeyMemory::from_steps(Page::map, Page::lock).0);
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_writer(move || writer.clone())
        .finish();
    let (key, other) = tracing::subscriber::with_default(subscriber, || (derived(), derived()));

    assert_eq!(key.bytes(), other.bytes());
    assert_ne!(key.bytes(), [0; KEY_LEN]);
    assert_eq!(system_says_locked(key.bytes()), may_lock_anyway);
    let log = String::from_utf8(log.0.lock().expect("the log").clone()).expect("text");
    let lines = usize::from(!may_lock_anyway);
    assert_eq!(log.matches("swap space").count(), lines, "{log}");
    assert_eq!(log.lines().count(), lines, "{log}");
    let address = format!("{:x}", key.bytes().as_ptr().addr());
    assert!(!log.contains(&address), "{log}");
}
