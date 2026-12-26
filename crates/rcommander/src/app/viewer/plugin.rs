//! A file opened with its viewer plugin (RC-100-13): the plugin that claims it opens it off the
//! UI thread (`rc_engine::plugins`), its text becomes the Lister's file, its picture the image
//! view's, its views and questions the lister's [`Document`]. A document whose first output is
//! its picture has its text written on the first switch to it (RC-100-29, `output.rs`). No
//! claim, a sensitive file (`rc_mcp::sensitive_path`) or the plugins switched off leave the
//! built-in viewer; a failing plugin leaves it too, with a notice in the status line. Closing
//! the Lister or Quick View moving on drops the lister, whose flag ends the plugin's running
//! call and every later one. A photo the built-in viewer opens brings its EXIF as a document of
//! the core's own (RC-100-99, `exif.rs`), a credential file its colours (RC-110-07,
//! `credentials.rs`), a certificate or key file its report (RC-110-08, `cert.rs`). The plugins
//! are loaded in the background once the window is open (RC-110-48, `plugins.preload_viewers`).

use std::{path::PathBuf, sync::Arc};

use iced::{Color, Task};
use rc_db::Db;
use rc_engine::{
    Engine, VfsPath,
    plugins::{
        self, OpenRequest, Opening, Output, PictureFormat, PluginDocument, Purpose, Theme,
        ViewerPlugins,
    },
    settings::{PRELOAD_VIEWERS_KEY, stored_bool},
    viewer::exif::PhotoExif,
    viewer::{DETECT_BYTES, Detected, ViewMode, sniff},
};
use tokio::sync::OnceCell;

use super::{
    ViewerMessage, cert,
    credentials::{self, ColoredLines},
    document::{Answer, DocView, Document, DocumentSource, Token, TokenClass, TreeNode},
    exif,
    lister::{Lister, Request, Shown},
    load::{self, Opened, Picture},
    markdown::Markdown,
    wrap,
};
use crate::{
    app::{App, Effect, Message},
    i18n::{self, t},
    theme,
};

/// The viewer plugins, loaded for the first file a viewer opens and again after a `plugins.*`
/// setting changed; documents open keep their sessions.
#[derive(Debug, Clone, Default)]
pub struct Plugins(Arc<OnceCell<ViewerPlugins>>);

/// Whether a changed setting is one the loaded plugins follow: not the colours (the views'),
/// nor how many calls the Plugins page lists (RC-100-75), nor when they are loaded (RC-110-48).
pub fn concerns(key: &str) -> bool {
    use rc_engine::settings::{RECENT_CALLS_SHOWN_KEY, VIEWER_TOKEN_COLORS_KEY};
    key.starts_with("plugins.")
        && ![
            VIEWER_TOKEN_COLORS_KEY,
            RECENT_CALLS_SHOWN_KEY,
            PRELOAD_VIEWERS_KEY,
        ]
        .contains(&key)
}

/// Loads the viewer plugins into `plugins` unless `plugins.preload_viewers` is off or there is
/// no database; whether it did. A load the first file started is waited for, not repeated.
async fn preload(engine: Engine, db: Option<Db>, plugins: Plugins) -> bool {
    let Some(db) = db else {
        return false;
    };
    if !stored_bool(&db, PRELOAD_VIEWERS_KEY).await {
        return false;
    }
    plugins
        .0
        .get_or_init(|| ViewerPlugins::load(&engine, Some(&db)))
        .await;
    true
}

/// What a plugin made of a file.
#[derive(Debug, Clone)]
pub enum PluginOpened {
    /// Its document; `opened` is its output, or the file itself for a document with no text.
    Document {
        opened: Result<Opened, &'static str>,
        document: Arc<PluginDocument>,
    },
    /// It failed: the file in the built-in viewer, and why.
    Fallback {
        opened: Result<Opened, &'static str>,
        notice: String,
    },
    /// No plugin: a photo in the built-in viewer, its EXIF beside the picture (RC-100-99).
    Exif {
        opened: Opened,
        exif: Arc<PhotoExif>,
    },
    /// No plugin may see it: a credential file in the built-in viewer, coloured in process
    /// (RC-110-07).
    Credential {
        opened: Opened,
        lines: Arc<ColoredLines>,
    },
    /// No plugin: a certificate or key file as its report, text and tree (RC-110-08).
    Certificates {
        opened: Opened,
        source: Arc<cert::CertSource>,
    },
}

/// The window's side of a document: the session answers off the UI thread, and the outputs
/// are read as the Lister reads any file.
struct PluginSource {
    document: Arc<PluginDocument>,
    engine: Engine,
    db: Option<Db>,
}

impl std::fmt::Debug for PluginSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("PluginSource").field(&self.document).finish()
    }
}

impl DocumentSource for PluginSource {
    fn tokens(&self, starts: Vec<u64>) -> Answer<Vec<Vec<Token>>> {
        let document = Arc::clone(&self.document);
        Box::pin(async move {
            let lines = document.tokens(&starts).await?;
            Ok(lines
                .into_iter()
                .map(|spans| spans.into_iter().map(token).collect())
                .collect())
        })
    }

    fn children(&self, node: Option<u64>) -> Answer<Vec<TreeNode>> {
        let document = Arc::clone(&self.document);
        Box::pin(async move {
            let nodes = document.children(node).await?;
            Ok(nodes
                .into_iter()
                .map(|node| TreeNode {
                    id: node.id,
                    label: node.label,
                    value: node.value,
                    has_children: node.has_children,
                })
                .collect())
        })
    }

    fn text(&self) -> Answer<Opened> {
        let (document, engine, db) = (
            Arc::clone(&self.document),
            self.engine.clone(),
            self.db.clone(),
        );
        Box::pin(async move {
            let (path, detected) = document.write_text(&engine).await?;
            let path = path.to_path_buf();
            open_text(engine, path, detected, db).await
        })
    }

    fn picture(&self) -> Answer<Picture> {
        let (document, engine, db) = (
            Arc::clone(&self.document),
            self.engine.clone(),
            self.db.clone(),
        );
        Box::pin(async move {
            let (path, format) = document.write_picture().await?;
            let path = path.to_path_buf();
            read_picture(engine, path, format, db).await
        })
    }
}

/// A document's text output opened for the Lister: read as the plugin named it.
async fn open_text(
    engine: Engine,
    path: PathBuf,
    detected: Detected,
    db: Option<Db>,
) -> Result<Opened, &'static str> {
    let mut opened = load::open(engine, VfsPath::local(path), db).await?;
    opened.detected = detected;
    opened.mode = ViewMode::Text;
    Ok(opened)
}

/// A document's picture output decoded for the image view: an encoded one by the format its
/// head shows, a raw raster by the size the plugin named.
async fn read_picture(
    engine: Engine,
    path: PathBuf,
    format: PictureFormat,
    db: Option<Db>,
) -> Result<Picture, &'static str> {
    let file = engine
        .open_for_view(&VfsPath::local(path))
        .await
        .map_err(|error| error.code())?;
    let file = Arc::new(file);
    match format {
        PictureFormat::Rgba { width, height } => load::raster(file, width, height, db).await,
        PictureFormat::Encoded => {
            let head = file
                .read_uncached(0, DETECT_BYTES)
                .await
                .map_err(|error| error.code())?;
            let format = sniff::sniff_image(&head).ok_or("image_broken")?;
            load::picture(file, format, db).await
        }
    }
}

impl App {
    /// The viewer plugins loaded in the background (RC-110-48), so the first file a viewer opens
    /// waits for nothing; the set is the window's, and a `PluginsChanged` meanwhile drops it as
    /// it drops any other.
    pub(in crate::app) fn preload_viewers_task(&self) -> Task<Message> {
        let plugins = self.viewers.plugins.clone();
        Task::future(preload(self.engine.clone(), self.db.clone(), plugins)).discard()
    }

    /// Opens `path` for the lister `id`: with the plugin that claims it, else built in.
    pub(super) fn open_file(&self, id: u64, path: VfsPath) -> Effect {
        Effect::Task(self.open_task(id, path))
    }

    /// [`App::open_file`] as a task, for F2 on a plugin's document too.
    pub(super) fn open_task(&self, id: u64, path: VfsPath) -> Task<Message> {
        let quick = self
            .viewers
            .quick
            .as_ref()
            .is_some_and(|quick| quick.shows(id));
        let Some(cancel) = self.viewers.lister(id).map(Lister::plugin_stop) else {
            return Task::none();
        };
        let request = OpenRequest {
            purpose: if quick {
                Purpose::QuickView
            } else {
                Purpose::Lister
            },
            theme: plugin_theme(self.dark),
            cancel,
        };
        let opening = open(
            self.engine.clone(),
            path,
            self.db.clone(),
            self.viewers.plugins.clone(),
            request,
        );
        Task::perform(opening, move |answer| wrap(answer.into_message(id)))
    }

    /// A plugin's answer for the lister `id`: its document attached, or the built-in viewer
    /// with the notice. The document is attached before the first reads run, so a picture
    /// asked for is the document's, not the file's.
    pub(super) fn on_plugin(&mut self, id: u64, opened: PluginOpened) -> Vec<Effect> {
        let (colors, follow) = (self.viewers.token_colors.0, self.viewers.follow.0);
        let (engine, db) = (self.engine.clone(), self.db.clone());
        let Some(lister) = self.viewers.lister_mut(id) else {
            return Vec::new();
        };
        lister.follow.allowed = follow;
        match opened {
            PluginOpened::Fallback { opened, notice } => {
                let requests = take(lister, opened);
                lister.note = Some(notice);
                self.run(id, requests)
            }
            PluginOpened::Exif {
                opened,
                exif: photo,
            } => {
                // A photo opened again (F2) is decoded again.
                lister.picture = Shown::None;
                let mut requests = lister.opened(opened);
                if let Some(mut shown) = exif::document(&photo) {
                    shown.colors = colors;
                    requests.extend(lister.set_document(shown));
                }
                self.run(id, requests)
            }
            PluginOpened::Credential { opened, lines } => {
                let mut requests = lister.opened(opened);
                if let Some(mut shown) = credentials::document(lines) {
                    shown.colors = colors;
                    requests.extend(lister.set_document(shown));
                }
                self.run(id, requests)
            }
            PluginOpened::Certificates { opened, source } => {
                lister.picture = Shown::None;
                let mut requests = lister.opened(opened);
                if let Some(mut shown) = cert::document(source) {
                    shown.colors = colors;
                    requests.extend(lister.set_document(shown));
                }
                self.run(id, requests)
            }
            PluginOpened::Document { opened, document } => {
                let views = views(document.outputs());
                if views.contains(&DocView::Markdown) {
                    lister.markdown.get_or_insert_with(Markdown::default);
                }
                // A document opened again (F2) has a picture of its own.
                lister.picture = Shown::None;
                let later = document.text_path().is_none() && views.iter().any(|v| v.is_text());
                let mut requests = take(lister, opened);
                let source: Arc<dyn DocumentSource> = Arc::new(PluginSource {
                    document,
                    engine,
                    db,
                });
                if let Some(mut shown) = Document::new(views, source) {
                    shown.colors = colors;
                    if later {
                        shown = shown.text_later();
                    }
                    requests.extend(lister.set_document(shown));
                }
                self.run(id, requests)
            }
        }
    }
}

/// The lister takes the file opened, or the error.
fn take(lister: &mut Lister, opened: Result<Opened, &'static str>) -> Vec<Request> {
    match opened {
        Ok(opened) => lister.opened(opened),
        Err(code) => {
            lister.failed(code);
            Vec::new()
        }
    }
}

/// What came of opening a file.
enum Loaded {
    BuiltIn(Result<Opened, &'static str>),
    Plugin(PluginOpened),
}

impl Loaded {
    fn into_message(self, id: u64) -> ViewerMessage {
        match self {
            Self::BuiltIn(opened) => ViewerMessage::Opened(id, opened),
            Self::Plugin(opened) => ViewerMessage::Plugin(id, opened),
        }
    }
}

/// `path` opened by the plugin that claims it, else by the built-in viewer.
async fn open(
    engine: Engine,
    path: VfsPath,
    db: Option<Db>,
    plugins: Plugins,
    request: OpenRequest,
) -> Loaded {
    let set = plugins
        .0
        .get_or_init(|| ViewerPlugins::load(&engine, db.as_ref()))
        .await;
    match set
        .open(&engine, &path, rc_mcp::sensitive_path, request)
        .await
    {
        Opening::BuiltIn => {
            let opened = load::open(engine, path.clone(), db.clone()).await;
            built_in(&path, opened, db).await
        }
        // Only a lister gone stops its plugin: nobody waits for the file.
        Opening::Cancelled => Loaded::BuiltIn(Err(plugins::PLUGIN_CANCELLED)),
        Opening::Failed { plugin, code } => Loaded::Plugin(PluginOpened::Fallback {
            opened: load::open(engine, path, db).await,
            notice: t!(
                "viewer.plugin_failed",
                plugin = plugin,
                reason = i18n::error_text(code)
            ),
        }),
        Opening::Document(document) => {
            // The text when it is written; else the file itself, beside the document's picture
            // or tree.
            let opened = match (document.text_path(), document.detected()) {
                (Some(text), Some(detected)) => {
                    open_text(engine, text.to_path_buf(), detected, db).await
                }
                _ => load::open(engine, path, db).await,
            };
            Loaded::Plugin(PluginOpened::Document {
                opened,
                document: Arc::from(document),
            })
        }
    }
}

/// The built-in viewer's file; a credential file with its colours, a certificate or key file,
/// `viewer.certificates` on, as its report, a photo with EXIF, `viewer.exif` on, as its EXIF
/// document.
async fn built_in(path: &VfsPath, opened: Result<Opened, &'static str>, db: Option<Db>) -> Loaded {
    let file = match opened {
        Ok(file) => file,
        Err(code) => return Loaded::BuiltIn(Err(code)),
    };
    if let Some(lines) = credentials::read(&path.path, &file).await {
        return Loaded::Plugin(PluginOpened::Credential {
            opened: file,
            lines,
        });
    }
    if let Some((opened, source)) = cert::open(&path.path, &file, db.as_ref()).await {
        return Loaded::Plugin(PluginOpened::Certificates { opened, source });
    }
    match exif::read(&file, db.as_ref()).await {
        Some(photo) => Loaded::Plugin(PluginOpened::Exif {
            opened: file,
            exif: photo,
        }),
        None => Loaded::BuiltIn(Ok(file)),
    }
}

/// The views of a document's outputs, the first shown first.
fn views(outputs: &[Output]) -> Vec<DocView> {
    outputs
        .iter()
        .filter_map(|output| match output {
            Output::Text => Some(DocView::Text),
            Output::Highlighted => Some(DocView::Highlighted),
            Output::Markdown => Some(DocView::Markdown),
            Output::Image => Some(DocView::Image),
            Output::Tree => Some(DocView::Tree),
            Output::Pages => None,
        })
        .collect()
}

fn token(token: plugins::Token) -> Token {
    Token {
        start: token.start,
        len: token.len,
        class: match token.class {
            plugins::TokenClass::Keyword => TokenClass::Keyword,
            plugins::TokenClass::Key => TokenClass::Key,
            plugins::TokenClass::String => TokenClass::String,
            plugins::TokenClass::Number => TokenClass::Number,
            plugins::TokenClass::Literal => TokenClass::Literal,
            plugins::TokenClass::Comment => TokenClass::Comment,
            plugins::TokenClass::Punctuation => TokenClass::Punctuation,
            plugins::TokenClass::Operator => TokenClass::Operator,
            plugins::TokenClass::TypeName => TokenClass::TypeName,
            plugins::TokenClass::Function => TokenClass::Function,
            plugins::TokenClass::Invalid => TokenClass::Invalid,
        },
    }
}

/// The theme a plugin is told at `open`: light or dark, and the window's colours.
fn plugin_theme(dark: bool) -> Theme {
    let tokens = theme::tokens(dark);
    Theme {
        dark,
        background: hex(tokens.window),
        foreground: hex(tokens.text),
        accent: hex(tokens.accent),
    }
}

/// `#rrggbb`.
fn hex(color: Color) -> String {
    let [red, green, blue, _] = color.into_rgba8();
    format!("#{red:02x}{green:02x}{blue:02x}")
}

#[cfg(test)]
#[path = "plugin_tests.rs"]
mod tests;
