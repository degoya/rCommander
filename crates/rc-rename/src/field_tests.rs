use super::{FieldValue, FieldValues, MAX_FIELD_CHARS, fields_of};
use crate::error::{MaskField, PatternError, PatternErrorKind, RenameError};
use crate::names::{FsRules, InvalidName, check_plain};
use crate::pattern::{Range, Token, parse};
use crate::plan::{Change, Conflict, PlanInput, RenamePlan, plan};
use crate::rule::{RenameContext, RenameRule, RenameSource};

const FIELD: &str = "doc.title";

fn rule(name_mask: &str, extension_mask: &str) -> RenameRule {
    RenameRule {
        name_mask: name_mask.to_owned(),
        extension_mask: extension_mask.to_owned(),
        ..RenameRule::default()
    }
}

/// The plan of `rule` for `0.txt`, `1.txt` and so on, each with its value of [`FIELD`].
fn planned(rule: &RenameRule, values: &[FieldValue]) -> Result<RenamePlan, RenameError> {
    let sources: Vec<RenameSource> = (0..values.len())
        .map(|at| RenameSource::named(format!("{at}.txt")))
        .collect();
    let mut table = FieldValues::pending(&[FIELD.to_owned()], values.len());
    for (entry, value) in values.iter().enumerate() {
        table.set(entry, 0, value.clone());
    }
    let input = PlanInput {
        dir: "/docs",
        sources: &sources,
        existing: &[],
        fs: FsRules::UNIX,
        context: &RenameContext::default(),
        values: &table,
    };
    plan(&input, rule)
}

/// The new name and the conflict of one file whose title is `text`, under the name mask `mask`
/// and no extension.
fn titled(mask: &str, text: &str) -> (String, Option<Conflict>) {
    let mut plan = planned(&rule(mask, ""), &[FieldValue::of(text)]).expect("plans");
    let item = plan.items.remove(0);
    (item.new, item.conflict)
}

fn text(value: &str) -> FieldValue {
    FieldValue::Text(value.to_owned())
}

#[test]
fn a_field_is_written_with_its_unit_and_a_range() {
    let token = |name: &str, range, position| Token::Field {
        name: name.to_owned(),
        range,
        position,
    };
    let pattern = parse("a[=image.width]x[=image.width.px]_[=doc.taken:1-10]").expect("parses");
    assert_eq!(
        pattern.tokens(),
        [
            Token::Literal("a".to_owned()),
            token("image.width", Range::All, 1),
            Token::Literal("x".to_owned()),
            token("image.width.px", Range::All, 16),
            Token::Literal("_".to_owned()),
            token("doc.taken", Range::Span(1, Some(10)), 34),
        ]
    );
    for wrong in [
        "[=]",
        "[=image]",
        "[=image.]",
        "[=.width]",
        "[=image.width.px.x]",
        "[=Image.width]",
        "[=image.wi dth]",
        "[=image.width:]",
        "[=image.width:0]",
        "[=../x.y]",
    ] {
        let error = parse(wrong).expect_err(wrong);
        assert!(
            matches!(error.kind, PatternErrorKind::Arguments { .. }),
            "{wrong}: {error}"
        );
    }
}

#[test]
fn the_fields_of_both_masks_are_named_once() {
    let both = rule("[=a.b]_[=c.d.e]_[=a.b:1-2]", "[=a.b][=f.g]");
    assert_eq!(fields_of(&both), ["a.b", "c.d.e", "f.g"]);
    assert!(fields_of(&RenameRule::default()).is_empty());
    assert!(fields_of(&rule("[=a.b][", "[E]")).is_empty(), "no mask");
    let listed = RenameRule {
        names: Some(vec!["x".to_owned()]),
        ..both
    };
    assert!(fields_of(&listed).is_empty(), "the masks are not used");
}

#[test]
fn a_hostile_value_is_no_path_and_holds_nothing_unseen() {
    for (given, kept) in [
        ("../../etc/passwd", ".._.._etc_passwd"),
        (r"C:\Windows\x", "C__Windows_x"),
        (r"\\server\share", "__server_share"),
        ("a*b?c\"d<e>f|g", "a_b_c_d_e_f_g"),
        ("a\0b\r\nc\td", "abcd"),
        ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
        ("a\u{200b}b\u{feff}c\u{ad}", "abc"),
        // As the plugin host spells such a character out.
        (r"invoice\u{202e}fdp.exe", "invoicefdp.exe"),
        (r"a\u{41}b\u{zz}\u{", "a_u{41}b_u{zz}_u{"),
        ("a\u{2028}b", "a b"),
        ("  padded  ", "padded"),
        ("Gr\u{fc}n", "Gr\u{fc}n"),
    ] {
        assert_eq!(FieldValue::of(given), text(kept), "{given:?}");
    }
    for nothing in ["", "   ", "\u{202e}\u{200b}", "\n\t", r"\u{202e}"] {
        assert_eq!(FieldValue::of(nothing), FieldValue::Missing, "{nothing:?}");
    }
    let FieldValue::Text(long) = FieldValue::of(&"x".repeat(100_000)) else {
        panic!("a text");
    };
    assert_eq!(long.len(), MAX_FIELD_CHARS);
}

#[test]
fn the_whole_name_is_checked_after_the_value() {
    let invalid = |reason| Some(Conflict::InvalidName { reason });
    for (mask, value, reason) in [
        ("[=doc.title]", ".", InvalidName::DotName),
        ("[=doc.title]", "..", InvalidName::DotName),
        (r"[=doc.title]\x", "..", InvalidName::ParentDir),
        (r".[=doc.title]\x", ".", InvalidName::ParentDir),
        ("[=doc.title]", "CON", InvalidName::ReservedName),
        ("[=doc.title]", "end.", InvalidName::TrailingDotOrSpace),
        ("[=doc.title:9-]", "short", InvalidName::Empty),
    ] {
        assert_eq!(titled(mask, value).1, invalid(reason), "{mask} {value}");
    }
    let long = titled("[N]_[=doc.title]", &"x".repeat(400));
    assert_eq!(long.1, invalid(InvalidName::NameTooLong));
    assert_eq!(
        titled("[=doc.title:1-4]", "2025-11-19"),
        ("2025".to_owned(), None)
    );
}

/// Whatever a file says, the value adds no level to the path and the name is a plain one or
/// refused.
#[test]
fn no_value_adds_a_folder() {
    for value in [
        "a/b", r"a\b", "/", r"\", "//x/y", "C:/x", "a:b", "..", "../..", "\u{2215}",
    ] {
        let (new, conflict) = titled(r"sub\x[=doc.title]y", value);
        assert_eq!(new.matches('/').count(), 1, "{value:?}: {new}");
        assert!(!new.contains('\\'), "{value:?}: {new}");
        assert_eq!(conflict, None, "{value:?}: {new}");
        assert_eq!(check_plain(&new[4..]), None, "{value:?}: {new}");
    }
}

#[test]
fn an_entry_without_its_value_keeps_its_name_and_stops_the_run() {
    let plan = planned(
        &rule("[=doc.title]", "[E]"),
        &[text("Report"), FieldValue::Missing, FieldValue::Pending],
    )
    .expect("plans");
    let lines: Vec<_> = plan
        .items
        .iter()
        .map(|item| (item.new.as_str(), item.change, item.conflict))
        .collect();
    assert_eq!(
        lines,
        [
            ("Report.txt", Change::Rename, None),
            ("1.txt", Change::Unchanged, Some(Conflict::FieldMissing)),
            ("2.txt", Change::Unchanged, Some(Conflict::FieldPending)),
        ]
    );
    assert_eq!((plan.conflict_count(), plan.pending_count()), (2, 1));
    assert_eq!(
        crate::schedule(&plan, "t"),
        Err(RenameError::Conflicts { count: 2 })
    );
}

#[test]
fn a_field_nobody_has_is_an_error_at_its_place() {
    let refused = planned(&rule("[N]", "x[=doc.author]"), &[text("Report")]);
    let error = RenameError::Mask {
        field: MaskField::Extension,
        error: PatternError {
            position: 1,
            kind: PatternErrorKind::UnknownField {
                text: "doc.author".to_owned(),
            },
        },
    };
    assert_eq!(refused, Err(error.clone()));
    assert_eq!(error.code(), "rename_mask_field_unknown");
}
