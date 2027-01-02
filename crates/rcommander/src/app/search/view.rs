//! Drawing the find-files dialog over the dimmed window, and the badge a flat panel shows in
//! its path bar.

use std::fmt;

use iced::{
    Alignment, Element, Length,
    widget::{column, container, mouse_area, row},
};
use rc_engine::{FlatSource, FlatView, MAX_FLAT_ENTRIES, search::KindFilter};
use rcubes::{float::Select, focus::Marked, input};

use super::{Attribute, Field, Flag, Run, SearchDialog, SearchMsg, Tab, Tri};
use crate::{
    app::Message,
    format,
    i18n::{counted::Counted, t},
    theme::{
        self, Tokens,
        fit::{self, line},
        focus,
        icon::Icon,
        layout,
    },
};

mod duplicates;
mod hits;
mod plugin;
mod saved;
mod sources;

use duplicates::duplicates;
use hits::hit_list;
use sources::sources;

const LABEL_WIDTH: f32 = 130.0;

impl fmt::Display for Tri {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Any => t!("search.attr_any"),
            Self::Set => t!("search.attr_set"),
            Self::Unset => t!("search.attr_unset"),
        })
    }
}

fn wrap(message: SearchMsg) -> Message {
    Message::Search(message)
}

/// The dialog over the window.
pub fn overlay<'a>(dialog: &'a SearchDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    // A large dialog: the hit list takes the height the form leaves.
    let head = Message::titled_head(t!("search.title"));
    theme::large_dialog(head, body(dialog, tokens), tokens)
}

/// The tabs, the form, the hits and the buttons: the card's content over the window, the whole
/// of its own window (RC-080-15).
pub fn body<'a>(dialog: &'a SearchDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let tabs = row![
        tab(t!("search.tab_general"), Tab::General, dialog.tab, tokens),
        tab(t!("search.tab_advanced"), Tab::Advanced, dialog.tab, tokens),
        tab(t!("search.tab_saved"), Tab::Saved, dialog.tab, tokens),
    ]
    .spacing(6);
    // The tabs are one stop of the ring; the arrows choose (RC-080-16).
    let tabs = focus::pick(
        tabs,
        "search.tabs",
        &[Tab::General, Tab::Advanced, Tab::Saved],
        Some(&dialog.tab),
        |tab| wrap(SearchMsg::Tab(tab)),
    );
    let page = match dialog.tab {
        Tab::General => general(dialog, tokens),
        Tab::Advanced => advanced(dialog),
        Tab::Saved => saved::page(dialog, tokens),
    };
    // The question before a saved search is replaced takes the buttons' place.
    let buttons = match &dialog.saved.ask {
        Some(search) => saved::question(search, tokens),
        None => buttons(dialog),
    };
    column![
        tabs,
        container(page).width(Length::Fill),
        status(dialog, tokens),
        hit_list(dialog, tokens),
        buttons,
    ]
    .spacing(10)
    .into()
}

/// What a flat panel says beside its path: a branch view or search hits, still reading, cut -
/// each a text of its own, joined by dashes (RC-110-86).
pub fn flat_badge<'a>(flat: &FlatView, tokens: &'static Tokens) -> Element<'a, Message> {
    let mut parts = vec![
        match flat.source {
            FlatSource::Branch => t!("flat.branch"),
            FlatSource::Selection => t!("flat.selection"),
            FlatSource::Paths => t!("flat.paths"),
            FlatSource::Duplicates => t!("flat.duplicates"),
        }
        .to_owned(),
    ];
    if flat.loading {
        parts.push(t!("flat.loading").to_owned());
    }
    if flat.truncated {
        parts.push(t!(
            "flat.truncated",
            limit = format::count(MAX_FLAT_ENTRIES as u64)
        ));
    }
    if flat.skipped > 0 {
        parts.push(t!("flat.skipped", count = format::count(flat.skipped)));
    }
    line(parts.join(" - ")).color(tokens.accent_text).into()
}

fn general<'a>(dialog: &'a SearchDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let form = &dialog.form;
    let recall = |mask: String| wrap(SearchMsg::Recall(mask));
    let label = Marked::parse(t!("search.recent"));
    let recent = Select::new(label, dialog.history.as_slice(), None::<String>, recall)
        .placeholder(t!("search.recent"))
        .look(theme::cubes::choice())
        .width(150);
    let recent = focus::pick(recent, t!("search.recent"), &dialog.history, None, recall);
    column![
        labelled(
            t!("search.name"),
            row![
                field(&form.name, Field::Name, "*.*", t!("search.name")),
                recent
            ]
            .spacing(6)
        ),
        indented(
            row![
                flag(t!("search.name_regex"), form.name_regex, Flag::NameRegex),
                flag(t!("search.case"), form.name_case, Flag::NameCase),
            ]
            .spacing(16)
            .wrap()
            .vertical_spacing(6)
        ),
        labelled(
            t!("search.start"),
            field(&form.start, Field::Start, "", t!("search.start"))
        ),
        labelled(
            t!("search.depth"),
            field(
                &form.depth,
                Field::Depth,
                t!("search.depth_all"),
                t!("search.depth")
            )
        ),
        labelled(
            t!("search.text"),
            field(
                &form.text,
                Field::Text,
                t!("search.text_none"),
                t!("search.text")
            )
        ),
        indented(
            row![
                flag(t!("search.text_case"), form.text_case, Flag::TextCase),
                flag(t!("search.whole_words"), form.text_words, Flag::TextWords),
                flag(t!("search.text_regex"), form.text_regex, Flag::TextRegex),
                flag(
                    t!("search.not_containing"),
                    form.not_containing,
                    Flag::NotContaining
                ),
                flag(t!("search.skip_binary"), form.skip_binary, Flag::SkipBinary),
            ]
            .spacing(16)
            .wrap()
            .vertical_spacing(6)
        ),
        indented(
            row![
                flag(t!("search.utf8"), form.utf8, Flag::Utf8),
                flag(t!("search.utf16_le"), form.utf16_le, Flag::Utf16Le),
                flag(t!("search.utf16_be"), form.utf16_be, Flag::Utf16Be),
                flag(
                    t!("search.windows1252"),
                    form.windows1252,
                    Flag::Windows1252
                ),
                line(t!("search.encoding_auto")),
            ]
            .spacing(16)
            .wrap()
            .vertical_spacing(6)
        ),
        indented(sources(dialog, tokens)),
    ]
    .spacing(8)
    .into()
}

fn advanced(dialog: &SearchDialog) -> Element<'_, Message> {
    let form = &dialog.form;
    let kinds = [KindFilter::Any, KindFilter::Files, KindFilter::Dirs];
    let words = [
        t!("search.kind_any"),
        t!("search.kind_files"),
        t!("search.kind_dirs"),
    ];
    let kind = |kind| wrap(SearchMsg::Kind(kind));
    let options = kinds.into_iter().zip(words);
    let options = input::radio(Marked::parse(t!("search.kind")), options, Some(form.kind))
        .on_choose(kind)
        .look(theme::cubes::options())
        .beside(16.0)
        .bare();
    let attribute = |label: &'static str, value: Tri, attribute: Attribute| {
        let choose = move |tri| wrap(SearchMsg::Attribute(attribute, tri));
        let list = Select::new(Marked::parse(label), Tri::ALL, Some(value), choose)
            .look(theme::cubes::choice())
            .width(110);
        row![
            layout::caption(label, None),
            layout::keyed(
                focus::Stop::pick(list, label, focus::moves(&Tri::ALL, Some(&value), &choose)),
                label
            ),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
    };
    column![
        labelled(
            t!("search.min_size"),
            row![
                field(&form.min_size, Field::MinSize, "", t!("search.min_size")),
                layout::caption(t!("search.max_size"), None),
                field(&form.max_size, Field::MaxSize, "", t!("search.max_size")),
                line(t!("search.size_units")),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
        labelled(
            t!("search.days"),
            field(
                &form.days,
                Field::Days,
                t!("search.days_any"),
                t!("search.days")
            )
        ),
        labelled(
            t!("search.after"),
            row![
                field(
                    &form.after,
                    Field::After,
                    t!("search.date_format"),
                    t!("search.after")
                ),
                layout::caption(t!("search.before"), None),
                field(
                    &form.before,
                    Field::Before,
                    t!("search.date_format"),
                    t!("search.before")
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        ),
        labelled(
            t!("search.kind"),
            layout::keyed(
                focus::Stop::pick(
                    options,
                    t!("search.kind"),
                    focus::moves(&kinds, Some(&form.kind), &|kind| wrap(SearchMsg::Kind(
                        kind
                    )))
                ),
                t!("search.kind")
            )
        ),
        labelled(
            t!("search.attributes"),
            row![
                attribute(t!("search.hidden"), form.hidden, Attribute::Hidden),
                attribute(t!("search.readonly"), form.readonly, Attribute::Readonly),
            ]
            .spacing(16)
        ),
        indented(
            row![
                attribute(t!("search.system"), form.system, Attribute::System),
                attribute(t!("search.archive"), form.archive, Attribute::Archive),
            ]
            .spacing(16)
        ),
        indented(
            row![
                flag(
                    t!("search.follow_links"),
                    form.follow_links,
                    Flag::FollowLinks
                ),
                flag(t!("search.skip_hidden"), form.skip_hidden, Flag::SkipHidden),
            ]
            .spacing(16)
            .wrap()
            .vertical_spacing(6)
        ),
        labelled(t!("search.plugin_field"), plugin::condition(dialog)),
        indented(duplicates(form)),
    ]
    .spacing(8)
    .into()
}

/// One row under the hits: Go to and Feed to a panel at the left, Start (or Stop) and Close at
/// the right.
fn buttons(dialog: &SearchDialog) -> Element<'_, Message> {
    let found = !dialog.results.is_empty();
    let start = if dialog.running() {
        layout::primary_icon_button(Icon::Stop, t!("search.stop"), Some(wrap(SearchMsg::Stop)))
    } else {
        layout::primary_icon_button(
            Icon::Search,
            t!("search.start_button"),
            Some(wrap(SearchMsg::Start)),
        )
    };
    let on_hits = |message: SearchMsg| found.then(|| wrap(message));
    layout::button_row(
        Some(start),
        [layout::secondary_icon_button(
            Icon::Close,
            t!("search.close"),
            Some(wrap(SearchMsg::Close)),
        )],
        [
            layout::secondary_icon_button(Icon::GoTo, t!("search.go_to"), on_hits(SearchMsg::GoTo)),
            layout::secondary_icon_button(Icon::Queue, t!("search.feed"), on_hits(SearchMsg::Feed)),
        ],
    )
}

/// Where the search stands, or the field that does not read.
fn status<'a>(dialog: &'a SearchDialog, tokens: &'static Tokens) -> Element<'a, Message> {
    let danger = tokens.status.danger;
    // A field that does not read comes first, then what the saved searches say.
    if let (None, Some(note)) = (dialog.invalid, &dialog.saved.note) {
        let color = if note.is_error() {
            danger
        } else {
            tokens.accent_text
        };
        return fit::prose(note.text()).color(color).into();
    }
    let hits = format::count(dialog.results.len() as u64);
    let (message, color) = match (&dialog.invalid, &dialog.run) {
        (Some(field), _) => (invalid(*field).to_owned(), danger),
        (None, Run::Idle) => (t!("search.idle").to_owned(), tokens.text_secondary),
        (None, Run::Running { dir, stats }) => (
            Counted::now().search_running(
                dialog.results.len() as u64,
                stats.entries,
                dir.as_ref().map(hits::shown).unwrap_or_default(),
            ),
            tokens.text_secondary,
        ),
        // One whole sentence per fact (RC-110-86).
        (None, Run::Finished { stats, cancelled }) => {
            let mut done = vec![if *cancelled {
                t!("search.cancelled", count = hits)
            } else {
                t!("search.finished", count = hits)
            }];
            if stats.skipped > 0 {
                done.push(t!("search.skipped", count = format::count(stats.skipped)));
            }
            if dialog.results.is_duplicates() {
                done.push(t!(
                    "search.groups",
                    count = format::count(dialog.results.group_count() as u64)
                ));
            }
            if dialog.results.truncated || stats.truncated {
                done.push(t!(
                    "search.truncated",
                    limit = format::count(MAX_FLAT_ENTRIES as u64)
                ));
            }
            (done.join(" "), tokens.accent_text)
        }
        (None, Run::Failed(error)) => (error.clone(), danger),
    };
    // An error wraps; the progress (with the folder being read) stays one line, shortened in
    // the middle.
    let failed = matches!(
        (&dialog.invalid, &dialog.run),
        (Some(_), _) | (None, Run::Failed(_))
    );
    if failed {
        fit::prose(message).color(color).into()
    } else {
        fit::path_line(message, color, tokens)
    }
}

fn invalid(field: Field) -> &'static str {
    match field {
        Field::Depth => t!("search.invalid_depth"),
        Field::MinSize | Field::MaxSize => t!("search.invalid_size"),
        Field::Days => t!("search.invalid_days"),
        Field::After | Field::Before => t!("search.invalid_date"),
        Field::PluginValue => t!("error.search_field_value"),
        Field::Name | Field::Start | Field::Text => t!("search.invalid"),
    }
}

fn tab<'a>(
    label: &'static str,
    tab: Tab,
    current: Tab,
    tokens: &'static Tokens,
) -> Element<'a, Message> {
    let chosen = tab == current;
    let shown = container(line(label))
        .padding([4, 12])
        .style(move |_| theme::row(tokens, chosen, true, false));
    mouse_area(shown).on_press(wrap(SearchMsg::Tab(tab))).into()
}

/// `content` after its caption `label`; the control that answers to the caption's access key
/// takes it itself ([`field`], `layout::keyed`).
fn labelled<'a>(
    label: &'static str,
    content: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    layout::label_row(LABEL_WIDTH, layout::caption(label, None), content)
}

fn indented<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    layout::indented(LABEL_WIDTH, content)
}

/// A field answering to the access key of its caption `label`.
fn field<'a>(
    value: &'a str,
    field: Field,
    placeholder: &'a str,
    label: &'static str,
) -> Element<'a, Message> {
    let input = input::field(Marked::parse(label), value)
        .placeholder(placeholder)
        .look(theme::cubes::field())
        .on_input(move |text| wrap(SearchMsg::Text(field, text)));
    layout::keyed(focus::Stop::field(input, label), label)
}

fn flag<'a>(label: &'static str, on: bool, flag: Flag) -> Element<'a, Message> {
    layout::check(label, on, true, move |on| wrap(SearchMsg::Flag(flag, on)))
}
