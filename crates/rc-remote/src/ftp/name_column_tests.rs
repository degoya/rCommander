use std::time::{Duration, SystemTime};

use super::*;
use crate::ftp::listing::{Dialect, parse_line};

fn line(text: &str) -> Line {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_792_238_400);
    parse_line(text, Dialect::List, now)
}

/// The names of a listing of `lines`, in the order they are settled in.
fn names(lines: &[&str]) -> Vec<String> {
    let mut names = Names::default();
    let mut entries = Vec::new();
    for text in lines {
        names.take(line(text), &mut entries);
    }
    entries.extend(names.rest());
    entries.into_iter().map(|entry| entry.name).collect()
}

#[test]
fn a_blank_in_front_of_a_name_is_kept() {
    // Times and years, before and after the line that shows the column.
    assert_eq!(
        names(&[
            "-rw-r--r--    1 ftp      ftp            1 Jan 10 12:00  x",
            "-rw-r--r--    1 ftp      ftp            1 Jan 10 12:00 x",
            "-rw-r--r--    1 ftp      ftp            1 Mar 03  2019   y",
            "lrwxrwxrwx    1 ftp      ftp            1 Jan 10 12:00  to -> x",
        ]),
        [" x", "x", "  y", " to"]
    );
}

/// `LIST -a` shows the column with the folder itself, though the folder holds one file only.
#[test]
fn the_dot_lines_show_the_column() {
    assert_eq!(
        names(&[
            "total 4",
            "drwxr-xr-x    2 ftp      ftp         4096 Jan 10 12:00 .",
            "drwxr-xr-x    2 ftp      ftp         4096 Jan 10 12:00 ..",
            "-rw-r--r--    1 ftp      ftp            1 Jan 10 12:00  .x",
        ]),
        [" .x"]
    );
}

#[test]
fn a_hidden_name_is_one_that_begins_with_the_dot() {
    let mut names = Names::default();
    let mut entries = Vec::new();
    names.take(line("-rw-r--r-- 1 u g 1 Jan 10 12:00 .x"), &mut entries);
    names.take(line("-rw-r--r-- 1 u g 1 Jan 10 12:00  .x"), &mut entries);
    let hidden: Vec<bool> = entries.iter().map(|entry| entry.hidden).collect();
    assert_eq!(hidden, [true, false]);
}

/// A server that puts two blanks before every name keeps its names as they were read.
#[test]
fn blanks_every_line_has_are_the_servers() {
    assert_eq!(
        names(&[
            "-rw-r--r-- 1 u g 1 Jan 10 12:00  a",
            "drwxr-xr-x 1 u g 1 Mar 03  2019  b",
        ]),
        ["a", "b"]
    );
}

/// A server that fills the year up on the right: its blanks are not the names'.
#[test]
fn a_year_on_the_left_of_its_column_adds_no_blank() {
    assert_eq!(
        names(&[
            "-rw-r--r-- 1 u g 1 Jan 10 12:00 a",
            "-rw-r--r-- 1 u g 1 Mar 03 2019  b",
        ]),
        ["a", "b"]
    );
}

#[test]
fn a_dos_listing_has_its_names_in_one_column() {
    assert_eq!(
        names(&[
            "01-10-26  12:00PM       <DIR>           x",
            "01-10-26  12:00PM                  403 x",
            "01-10-26  12:00PM                  403  y",
            "01-10-26  12:00PM       <DIR>          z",
        ]),
        [" x", "x", " y", "z"]
    );
    // Another gap after `<DIR>`, and nothing that says where the names begin.
    assert_eq!(
        names(&[
            "01-10-26  12:00PM  <DIR>  a",
            "01-10-26  12:00PM  <DIR>             b",
        ]),
        ["a", "b"]
    );
}
