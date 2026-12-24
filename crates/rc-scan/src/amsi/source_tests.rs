//! What `windows.rs` may call (the owner's list, 2026-12-24), held to its source on every system.

const SOURCE: &str = include_str!("windows.rs");

/// The source without its comments.
fn code() -> String {
    SOURCE
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// What stands between each `before` and the next `after`.
fn between<'a>(text: &'a str, before: &str, after: &str) -> Vec<&'a str> {
    text.split(before)
        .skip(1)
        .map(|rest| rest.split(after).next().unwrap_or_default())
        .collect()
}

#[test]
fn only_the_allowed_functions_are_looked_up_and_only_in_amsi() {
    let code = code();
    assert_eq!(
        between(&code, "GetProcAddress(library, ", ".as_ptr()"),
        [
            r#"c"AmsiInitialize""#,
            r#"c"AmsiOpenSession""#,
            r#"c"AmsiScanBuffer""#,
            r#"c"AmsiCloseSession""#,
            r#"c"AmsiUninitialize""#,
        ]
    );
    assert_eq!(code.matches("GetProcAddress(").count(), 5);
    assert_eq!(code.matches("LoadLibraryExW(").count(), 1);
    assert_eq!(between(&code, "w!(\"", "\")"), ["amsi.dll"]);
    assert_eq!(code.matches(".dll").count(), 1);
}

#[test]
fn windows_sys_gives_no_function_but_the_two_that_load() {
    let code = code();
    let uses = between(&code, "use windows_sys::", ";");
    assert_eq!(uses.len(), 1);
    assert_eq!(code.matches("windows_sys").count(), 1);
    // Types and constants are written in capitals.
    let mut functions: Vec<&str> = uses[0]
        .split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .filter(|word| word.chars().any(char::is_lowercase))
        .filter(|word| {
            ![
                "Win32",
                "System",
                "Antimalware",
                "LibraryLoader",
                "core",
                "w",
            ]
            .contains(word)
        })
        .collect();
    functions.sort_unstable();
    assert_eq!(functions, ["GetProcAddress", "LoadLibraryExW"]);
}

#[test]
fn every_unsafe_block_says_why_it_holds() {
    let lines: Vec<&str> = SOURCE.lines().map(str::trim).collect();
    let mut blocks = 0;
    for (number, line) in lines.iter().enumerate() {
        if line.starts_with("//") || !line.contains("unsafe {") {
            continue;
        }
        blocks += 1;
        let mut above = lines[..number].iter().rev();
        assert!(
            above
                .by_ref()
                .take_while(|line| line.starts_with("//"))
                .any(|line| line.starts_with("// SAFETY:")),
            "line {}: no SAFETY note right above",
            number + 1
        );
    }
    assert_eq!(blocks, 8);
}
