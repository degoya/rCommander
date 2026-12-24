use super::*;

/// The pattern as its authors publish it, written backwards: neither this file nor the test program
/// holds it, which pieces laid side by side by the linker might.
fn published() -> Vec<u8> {
    r"*H+H$!ELIF-TSET-SURIVITNA-DRADNATS-RACIE$}7)CC7)^P(45XZP\4[PA@%P!O5X"
        .bytes()
        .rev()
        .collect()
}

#[test]
fn the_pattern_is_the_published_one() {
    assert!(
        test_pattern() == published(),
        "not the published test pattern"
    );
}

#[test]
fn the_test_program_does_not_hold_the_pattern() {
    let program = std::env::current_exe().expect("this program");
    let program = std::fs::read(program).expect("reads");
    let pattern = published();
    assert!(
        !program
            .windows(pattern.len())
            .any(|window| window == pattern),
        "the program holds the test pattern"
    );
}
