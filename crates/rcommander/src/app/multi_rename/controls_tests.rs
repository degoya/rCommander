use super::{LABEL_WIDTH, LABELS, widest};
use crate::{i18n::fill_in, locale::Lang, theme};

/// RC-120-21: the German labels are longer than the 150 the column had; it grows to the longest
/// of them in every language, and never shrinks below 150.
#[test]
fn the_label_column_fits_its_longest_label_in_every_language() {
    for lang in [Lang::En, Lang::De, Lang::Fr, Lang::Es] {
        let labels = LABELS.map(|key| fill_in(lang, key, &[]));
        let column = widest(labels.iter().map(String::as_str));
        assert!(column >= LABEL_WIDTH);
        for label in &labels {
            let width = theme::ellipsis::estimate_width(label, theme::TEXT_SIZE);
            assert!(width <= column, "{label:?} fits in {column} ({lang:?})");
        }
    }
    let german = fill_in(Lang::De, "multi_rename.name_mask", &[]);
    assert!(
        theme::ellipsis::estimate_width(&german, theme::TEXT_SIZE) > LABEL_WIDTH,
        "the German name mask label is the case that overflowed"
    );
    assert!((widest(["x"]) - LABEL_WIDTH).abs() < f32::EPSILON);
}
