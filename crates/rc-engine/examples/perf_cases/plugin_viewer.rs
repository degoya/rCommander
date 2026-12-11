//! The plugin case of RC-100-12 (`scripts/perf.sh --plugins`): a bundled viewer plugin on a large
//! file, as the Lister opens it; since wave 120-w10 beside the JSON and CSV viewers also the
//! Python viewer and the three of RC-100-81 (SQL, Makefile, server configuration), so their time
//! per file is measured against the others' - the component compiled without and with the compile cache, the
//! document opened through the engine's viewer plugins (`probe`, `open`, the first output
//! written into the session's file), the colours of the first screen of lines and the tree's
//! top level.
//!
//! `perf plugin-viewer <kind> <work folder> <cache folder> <component> <manifest> <defaults>
//! <MiB>` (a kind of [`KINDS`]) builds the plugin from `<component>` (`scripts/build-plugins.sh
//! --build-only` leaves it in `target/plugin-components/`) and the bundled `<manifest>`
//! completed with `<defaults>` (`plugins/metadata.toml`) - unsigned, as nothing is installed -
//! makes the kind's file of `<MiB>` MiB in `<work folder>` unless it is there, and prints in ms
//! `plugin_compile_cold` (when `<cache folder>` was empty: Cranelift's compile, written to the
//! cache) or `plugin_compile_cached` (when an earlier run filled it), `plugin_compile_memory`
//! (the same component a second time in the process), `plugin_open` (until the Lister would show
//! the document), `plugin_tokens` (the first [`SCREEN_LINES`] lines coloured), `plugin_tree`
//! (the tree's top level, for a plugin with a tree), `plugin_file_mib` and the resident memory
//! peak (Linux). A plugin
//! that fails or declines prints `plugin_failed 1` and its code on stderr; the rest of its steps
//! are left out.

use std::{
    collections::BTreeMap,
    error::Error,
    io::{BufWriter, Write as _},
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Instant,
};

use rc_engine::{
    Engine,
    plugins::{InstalledViewer, OpenRequest, Opening, Purpose, Theme, ViewerPlugins},
};
use rc_plugin_host::{
    ExecutionLog, ManifestDefaults, ViewerOptions, ViewerPlugin, complete_manifest,
    configure_compile_cache, parse_manifest,
};
use rc_vfs::VfsPath;

use super::memory_kib;

/// The lines of one Lister screen asked to be coloured.
const SCREEN_LINES: usize = 50;

/// The kinds of file the case makes: the kind, the file's name - the plugin claims it by its
/// extension -, and whether the plugin has a tree.
const KINDS: [(&str, &str, bool); 6] = [
    ("json", "big.json", true),
    ("csv", "big.csv", true),
    ("python", "big.py", false),
    ("sql", "big.sql", false),
    ("make", "big.mk", false),
    ("server-config", "big.nginx", false),
];

/// What the case is handed: the plugin, where it works, how large a file.
pub(super) struct Setup<'a> {
    /// A kind of [`KINDS`]: the file made for the plugin.
    pub(super) kind: &'a str,
    pub(super) dir: &'a Path,
    pub(super) cache: &'a Path,
    pub(super) component: &'a Path,
    pub(super) manifest: &'a Path,
    pub(super) defaults: &'a Path,
    pub(super) mib: u64,
}

pub(super) async fn run(setup: &Setup<'_>) -> Result<(), Box<dyn Error>> {
    let Some((_, name, tree)) = KINDS.into_iter().find(|(kind, _, _)| *kind == setup.kind) else {
        let known: Vec<&str> = KINDS.iter().map(|(kind, _, _)| *kind).collect();
        return Err(format!(
            "{} is no kind of the case ({})",
            setup.kind,
            known.join(", ")
        )
        .into());
    };
    std::fs::create_dir_all(setup.dir)?;
    let file = setup.dir.join(name);
    if !file.exists() {
        make(&file, setup.kind, setup.mib << 20)?;
    }
    println!("plugin_file_mib\t{}", setup.mib);
    std::fs::create_dir_all(setup.cache)?;
    let cold = std::fs::read_dir(setup.cache)?.next().is_none();
    configure_compile_cache(setup.cache)?;
    let defaults = ManifestDefaults::read(setup.defaults)?;
    let source = std::fs::read_to_string(setup.manifest)?;
    let manifest = parse_manifest(complete_manifest(&source, Some(&defaults), None)?.as_bytes())?;
    let component = std::fs::read(setup.component)?;
    let log = Arc::new(ExecutionLog::new());
    let options = || ViewerOptions {
        log: Arc::clone(&log),
        ..ViewerOptions::default()
    };

    let started = Instant::now();
    let plugin = ViewerPlugin::new(&manifest, &component, options())?;
    let step = if cold {
        "plugin_compile_cold"
    } else {
        "plugin_compile_cached"
    };
    println!("{step}\t{}", ms(started));
    let started = Instant::now();
    drop(ViewerPlugin::new(&manifest, &component, options())?);
    println!("plugin_compile_memory\t{}", ms(started));

    let engine = Engine::open(VfsPath::local(setup.dir), VfsPath::local(setup.dir)).await?;
    let viewers = ViewerPlugins::from_plugins(
        vec![InstalledViewer::new(manifest, plugin)],
        BTreeMap::new(),
        Arc::clone(&log),
    );
    let request = OpenRequest {
        purpose: Purpose::Lister,
        theme: Theme {
            dark: false,
            background: "#ffffff".to_owned(),
            foreground: "#1b1b1b".to_owned(),
            accent: "#0067c0".to_owned(),
        },
        cancel: Arc::new(AtomicBool::new(false)),
    };
    let started = Instant::now();
    let opening = viewers
        .open(&engine, &VfsPath::local(&file), nothing_sensitive, request)
        .await;
    let document = match opening {
        Opening::Document(document) => document,
        Opening::Failed { code, .. } => return failed("open", code),
        Opening::BuiltIn | Opening::Cancelled => return failed("open", "not opened"),
    };
    println!("plugin_open\t{}", ms(started));
    let starts = match document.text_path() {
        Some(path) => line_starts(path)?,
        None => Vec::new(),
    };
    let started = Instant::now();
    match document.tokens(&starts).await {
        Ok(_) => println!("plugin_tokens\t{}", ms(started)),
        Err(code) => return failed("tokens", code),
    }
    if tree {
        let started = Instant::now();
        match document.children(None).await {
            Ok(_) => println!("plugin_tree\t{}", ms(started)),
            Err(code) => return failed("children", code),
        }
    }
    peak();
    Ok(())
}

/// The case's judge: nothing it opens is sensitive.
fn nothing_sensitive(_: &Path) -> Option<&'static str> {
    None
}

/// Reports a call that failed and ends the case without an error, so the next plugin runs.
fn failed(step: &str, code: &str) -> Result<(), Box<dyn Error>> {
    eprintln!("plugin-viewer: {step} failed: {code}");
    println!("plugin_failed\t1");
    peak();
    Ok(())
}

/// The resident memory peak, on Linux.
fn peak() {
    if let Some(peak) = memory_kib("VmHWM") {
        println!("rss_peak_kib\t{peak}");
    }
}

/// The offsets of the first [`SCREEN_LINES`] lines of the text the plugin wrote.
fn line_starts(path: &Path) -> std::io::Result<Vec<u64>> {
    let mut head = vec![0_u8; 64 * 1024];
    let mut file = std::fs::File::open(path)?;
    let read = std::io::Read::read(&mut file, &mut head)?;
    let mut starts = vec![0_u64];
    for (at, byte) in head[..read].iter().enumerate() {
        if starts.len() == SCREEN_LINES {
            break;
        }
        if *byte == b'\n' && at + 1 < read {
            starts.push(at as u64 + 1);
        }
    }
    Ok(starts)
}

/// A file of `kind` in `path`, at least `bytes` long: a JSON array of records, CSV rows, Python
/// functions, SQL inserts, Makefile rules or nginx locations - lines each plugin colours.
fn make(path: &Path, kind: &str, bytes: u64) -> std::io::Result<()> {
    let mut out = BufWriter::new(std::fs::File::create(path)?);
    let (head, tail) = match kind {
        "json" => ("[\n", "  {\"id\": -1}\n]\n"),
        "csv" => ("id,name,size,modified,kind,ok\n", ""),
        "python" => ("import os\n\n\n", ""),
        "sql" => (
            "CREATE TABLE entries (id INTEGER PRIMARY KEY, name TEXT, size INTEGER);\n",
            "",
        ),
        "make" => ("CC ?= cc\nCFLAGS := -O2 -Wall\n\nall: target_0\n\n", ""),
        _ => ("http {\n", "}\n"),
    };
    out.write_all(head.as_bytes())?;
    let mut written = head.len() as u64;
    let mut index = 0_u64;
    while written < bytes {
        let line = record(kind, index);
        out.write_all(line.as_bytes())?;
        written += line.len() as u64;
        index += 1;
    }
    out.write_all(tail.as_bytes())?;
    out.flush()
}

/// The `index`th record of a file of `kind`.
fn record(kind: &str, index: u64) -> String {
    let size = index * 7;
    match kind {
        "json" => format!(
            "  {{\"id\": {index}, \"name\": \"entry {index}\", \"size\": {size}, \"tags\": \
             [\"a\", \"b\"], \"nested\": {{\"ok\": true, \"ratio\": {}.5}}}},\n",
            index % 100
        ),
        "csv" => format!(
            "{index},\"entry {index}\",{size},2026-12-{:02},file,{}\n",
            1 + index % 28,
            index.is_multiple_of(2)
        ),
        "python" => format!(
            "def entry_{index}(size: int = {size}) -> str:\n    \"\"\"Entry {index}.\"\"\"\n    \
             return f\"{{size}} bytes\" if size else os.sep  # {index}\n\n\n"
        ),
        "sql" => format!(
            "INSERT INTO entries (id, name, size) VALUES ({index}, 'entry {index}', {size}); \
             -- row {index}\n"
        ),
        "make" => format!(
            "target_{index}: src/file_{index}.c include/head.h\n\t$(CC) $(CFLAGS) -c $< -o $@  \
             # rule {index}\n\n"
        ),
        _ => format!(
            "    location /entry/{index} {{\n        proxy_pass http://127.0.0.1:{};\n        \
             # entry {index}\n    }}\n",
            8000 + index % 1000
        ),
    }
}

fn ms(since: Instant) -> String {
    format!("{:.1}", since.elapsed().as_secs_f64() * 1000.0)
}
