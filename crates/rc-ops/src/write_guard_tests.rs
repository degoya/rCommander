use rc_rename::{RenameStep, TEMP_PREFIX};

use super::first_name;

#[test]
fn an_entry_under_a_temporary_name_is_judged_by_its_first_one() {
    let temp = format!("{TEMP_PREFIX}1");
    let step = |from: &str, to: &str| RenameStep {
        from: from.to_owned(),
        to: to.to_owned(),
    };
    let steps = [step("a", &temp), step("b", "a"), step(&temp, "b")];
    let names: Vec<_> = (0..steps.len()).map(|at| first_name(&steps, at)).collect();
    assert_eq!(names, ["a", "b", "a"]);
}
