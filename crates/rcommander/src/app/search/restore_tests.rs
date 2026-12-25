//! Form, store and form again (RC-130-75): every field of both tabs comes back, and a search the
//! dialog cannot show whole is not handed out.

use rc_engine::search::{ContentQuery, FieldCompare, Filters, KindFilter};

use super::*;
use crate::app::search::{Attribute, Flag};

const FOLDER: &str = "/panel";

fn start() -> Form {
    Form::starting_in(FOLDER.to_owned())
}

/// `search` as the database hands it back.
fn stored(search: &SavedSearch) -> SavedSearch {
    let text = serde_json::to_string(search).expect("serializes");
    serde_json::from_str(&text).expect("reads")
}

/// `form` saved, stored and taken into the fields of a dialog on [`FOLDER`].
fn again(form: &Form, with_folders: bool) -> Form {
    let saved = form.to_saved("x", with_folders).expect("the fields read");
    Form::restored(&stored(&saved), FOLDER.to_owned(), None).expect("the dialog shows it")
}

/// Every field and switch set to something other than what the dialog opens with.
fn full() -> Form {
    Form {
        name: "*.rs;*.toml | target\\".into(),
        name_regex: true,
        name_case: true,
        start: "/a;/b c".into(),
        depth: "3".into(),
        text: " needle ".into(),
        text_case: true,
        text_words: true,
        text_regex: true,
        not_containing: true,
        skip_binary: true,
        utf8: true,
        utf16_le: true,
        utf16_be: true,
        windows1252: true,
        min_size: "10k".into(),
        max_size: "2G".into(),
        days: "7".into(),
        after: "2026-01-31".into(),
        before: "2026-02-28".into(),
        kind: KindFilter::Files,
        hidden: Tri::Set,
        readonly: Tri::Unset,
        system: Tri::Set,
        archive: Tri::Unset,
        plugin: None,
        plugin_compare: FieldCompare::default(),
        plugin_value: String::new(),
        follow_links: true,
        skip_hidden: true,
        archives: true,
        everything: true,
        duplicates: true,
        same_name: false,
        same_size: false,
        same_contents: true,
    }
}

#[test]
fn every_field_comes_back() {
    assert_eq!(again(&full(), true), full());
    assert_eq!(again(&start(), false), start());
}

/// Each switch, attribute and field alone, so that none leans on another.
#[test]
fn each_field_comes_back_alone() {
    let with_text = |change: &dyn Fn(&mut Form)| {
        let mut form = start();
        form.text = "x".into();
        change(&mut form);
        form
    };
    let mut forms = Vec::new();
    for flag in [
        Flag::NameRegex,
        Flag::NameCase,
        Flag::TextCase,
        Flag::TextWords,
        Flag::TextRegex,
        Flag::NotContaining,
        Flag::SkipBinary,
        Flag::Utf8,
        Flag::Utf16Le,
        Flag::Utf16Be,
        Flag::Windows1252,
        Flag::FollowLinks,
        Flag::SkipHidden,
        Flag::Archives,
        Flag::Everything,
        Flag::Duplicates,
    ] {
        forms.push(with_text(&|form| *form.flag_mut(flag) = true));
    }
    for (field, text) in [
        (Field::Name, ""),
        (Field::Depth, "0"),
        (Field::Text, "a \"b\"; c\\d"),
        (Field::MinSize, "0"),
        (Field::MinSize, "1025"),
        (Field::MaxSize, "3M"),
        (Field::Days, "0"),
        (Field::Days, "365"),
        (Field::After, "2026-03-10"),
        (Field::Before, "2026-03-10"),
    ] {
        forms.push(with_text(&|form| {
            text.clone_into(form.text_mut(field));
        }));
    }
    for kind in [KindFilter::Files, KindFilter::Dirs] {
        forms.push(with_text(&|form| form.kind = kind));
    }
    for tri in [Tri::Set, Tri::Unset] {
        for attribute in [
            Attribute::Hidden,
            Attribute::Readonly,
            Attribute::System,
            Attribute::Archive,
        ] {
            forms.push(with_text(&|form| *form.tri_mut(attribute) = tri));
        }
    }
    for (same_name, same_size, same_contents) in [
        (true, true, true),
        (true, false, true),
        (false, true, false),
        (false, false, true),
    ] {
        forms.push(with_text(&|form| {
            form.duplicates = true;
            form.same_name = same_name;
            form.same_size = same_size;
            form.same_contents = same_contents;
        }));
    }
    for form in forms {
        assert_eq!(again(&form, false), form);
    }
}

/// "Not older than 7 days" is seven days from the day it runs, a date is that day.
#[test]
fn days_stay_relative_and_dates_stay_days() {
    let saved = full().to_saved("x", false).expect("reads");
    assert_eq!(saved.query.filters.max_age_secs, Some(7 * DAY_SECS));
    assert_eq!(saved.query.filters.modified_after, None);
    assert_eq!(saved.query.filters.modified_before, None);
    assert_eq!(saved.modified_from.as_deref(), Some("2026-01-31"));
    assert_eq!(saved.modified_to.as_deref(), Some("2026-02-28"));
    assert_eq!(
        saved.resolved().expect("days"),
        full().query().expect("reads"),
        "the search is the one Start would run"
    );
}

#[test]
fn without_start_folders_it_starts_in_the_panels() {
    let mut form = start();
    form.start = "/elsewhere".into();
    let saved = form.to_saved("x", false).expect("reads");
    assert!(saved.paths.is_empty());
    assert_eq!(again(&form, false).start, FOLDER);
    assert_eq!(again(&form, true).start, "/elsewhere");
}

/// Written another way, the fields show what was meant in their own.
#[test]
fn sizes_and_the_everything_prefix_come_back_as_the_dialog_writes_them() {
    let mut form = start();
    form.min_size = "1.5k".into();
    form.max_size = "2048 kB".into();
    form.name = "EV: *.rs".into();
    let back = again(&form, false);
    assert_eq!(back.min_size, "1536");
    assert_eq!(back.max_size, "2M");
    assert_eq!((back.name.as_str(), back.everything), ("*.rs", true));
    assert_eq!(back.query(), form.query());
}

#[test]
fn a_field_that_does_not_read_is_named() {
    let mut form = start();
    form.days = "a week".into();
    assert_eq!(form.to_saved("x", false), Err(Field::Days));
}

fn with_query(query: SearchQuery) -> SavedSearch {
    SavedSearch {
        name: "x".into(),
        query,
        ..SavedSearch::default()
    }
}

fn shown(search: &SavedSearch) -> Option<Form> {
    Form::restored(search, FOLDER.to_owned(), None)
}

/// What only an agent can save: the dialog has no field for it, so it does not take the search
/// without it.
#[test]
fn a_condition_without_a_field_is_never_left_out() {
    let filters = |filters: Filters| {
        with_query(SearchQuery {
            filters,
            ..SearchQuery::default()
        })
    };
    let noon = rc_engine::search::day_first_second("2026-03-10").expect("a day") + 12 * 3600;
    for hidden in [
        filters(Filters {
            mode_bits: Some(0o111),
            ..Filters::default()
        }),
        filters(Filters {
            max_age_secs: Some(3600),
            ..Filters::default()
        }),
        filters(Filters {
            modified_after: Some(noon),
            ..Filters::default()
        }),
        filters(Filters {
            modified_before: Some(noon),
            ..Filters::default()
        }),
        with_query(SearchQuery {
            content: Some(ContentQuery {
                text: "x".into(),
                encodings: vec![TextEncoding::Auto, TextEncoding::Utf16Le],
                ..ContentQuery::default()
            }),
            ..SearchQuery::default()
        }),
        SavedSearch {
            paths: vec!["/a;b".into()],
            ..with_query(SearchQuery::default())
        },
    ] {
        assert_eq!(shown(&hidden), None, "{hidden:?}");
    }
}

/// The same said another way is shown: a whole day in seconds, "automatic" by its name, the
/// encodings in any order, masks that begin as the prefix does.
#[test]
fn what_an_agent_wrote_differently_is_shown() {
    let day = with_query(SearchQuery {
        filters: Filters {
            modified_after: rc_engine::search::day_first_second("2026-03-10"),
            modified_before: rc_engine::search::day_last_second("2026-03-11"),
            ..Filters::default()
        },
        ..SearchQuery::default()
    });
    let form = shown(&day).expect("whole days");
    assert_eq!(form.after, "2026-03-10");
    assert_eq!(form.before, "2026-03-11");
    for encodings in [
        vec![TextEncoding::Auto],
        vec![TextEncoding::Windows1252, TextEncoding::Utf8],
    ] {
        let ticked = !encodings.contains(&TextEncoding::Auto);
        let search = with_query(SearchQuery {
            content: Some(ContentQuery {
                text: "x".into(),
                encodings,
                ..ContentQuery::default()
            }),
            ..SearchQuery::default()
        });
        let form = shown(&search).expect("the boxes");
        assert_eq!((form.utf8, form.windows1252), (ticked, ticked));
    }
    let masks = SavedSearch {
        everything: true,
        ..with_query(SearchQuery {
            name: "ev:x".into(),
            ..SearchQuery::default()
        })
    };
    let form = shown(&masks).expect("the prefix twice");
    assert_eq!(form.query().expect("reads").name, "ev:x");
}

#[test]
fn a_size_is_written_in_the_largest_whole_unit() {
    for (bytes, text) in [
        (0, "0"),
        (1023, "1023"),
        (1024, "1k"),
        (1025, "1025"),
        (10 << 20, "10M"),
        (3 << 30, "3G"),
        (1 << 40, "1024G"),
        (u64::MAX, "18446744073709551615"),
    ] {
        assert_eq!(size_text(bytes), text);
        assert_eq!(crate::format::parse_size(text), Some(bytes));
    }
}
