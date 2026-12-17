use std::cell::RefCell;

use super::*;

fn on(platform: Platform, home: Option<&Path>) -> Places {
    Places {
        platform,
        home: home.map(Path::to_path_buf),
        program_files: vec![PathBuf::from("pf"), PathBuf::from("pf86")],
        winmerge: Vec::new(),
    }
}

/// The place of a tool on macOS.
fn on_mac(
    preset: Preset,
    home: Option<&Path>,
    exists: impl Fn(&Path) -> bool,
) -> Result<PathBuf, NotFound> {
    locate(preset, &on(Platform::MacOs, home), exists)
}

const ALL: [Preset; 5] = [
    Preset::FileMerge,
    Preset::Kaleidoscope,
    Preset::BeyondCompare,
    Preset::AraxisMerge,
    Preset::WinMerge,
];

#[test]
fn each_system_has_its_own_tools_and_no_place_of_another() {
    for (platform, tools) in [
        (Platform::MacOs, &ALL[..4]),
        (Platform::Windows, &ALL[2..]),
        (Platform::Linux, &ALL[2..3]),
    ] {
        for preset in ALL {
            let tried = preset.candidates(&on(platform, Some(Path::new("/Users/me"))));
            let offered = tools.contains(&preset);
            assert_eq!(preset.runs_on(platform), offered, "{preset:?} {platform:?}");
            assert_eq!(!tried.is_empty(), offered, "{preset:?} {platform:?}");
            let windows = platform == Platform::Windows;
            assert!(
                tried.iter().all(|path| path.starts_with("/") != windows),
                "{tried:?}"
            );
        }
    }
}

#[test]
fn windows_tries_both_program_files_and_where_winmerge_says_it_is() {
    let mut places = on(Platform::Windows, None);
    let place = |parts: &[&str]| parts.iter().collect::<PathBuf>();
    assert_eq!(
        Preset::BeyondCompare.candidates(&places),
        [
            place(&["pf", "Beyond Compare 5", "BComp.exe"]),
            place(&["pf86", "Beyond Compare 5", "BComp.exe"]),
            place(&["pf", "Beyond Compare 4", "BComp.exe"]),
            place(&["pf86", "Beyond Compare 4", "BComp.exe"]),
        ]
    );
    assert_eq!(
        Preset::AraxisMerge.candidates(&places)[0],
        place(&["pf", "Araxis", "Araxis Merge", "Compare.exe"])
    );
    places.winmerge = vec![place(&["tools", "WinMergeU.exe"])];
    assert_eq!(
        Preset::WinMerge.candidates(&places),
        [
            place(&["tools", "WinMergeU.exe"]),
            place(&["pf", "WinMerge", "WinMergeU.exe"]),
            place(&["pf86", "WinMerge", "WinMergeU.exe"]),
        ]
    );
}

fn everywhere(_: &Path) -> bool {
    true
}

fn only(wanted: &'static str) -> impl Fn(&Path) -> bool {
    move |path| path == Path::new(wanted)
}

#[test]
fn each_preset_resolves_to_its_program() {
    let program = |preset| on_mac(preset, None, everywhere).expect("found");
    assert_eq!(program(Preset::FileMerge), Path::new("/usr/bin/opendiff"));
    assert_eq!(
        program(Preset::Kaleidoscope),
        Path::new("/usr/local/bin/ksdiff")
    );
    assert_eq!(
        program(Preset::BeyondCompare),
        Path::new("/usr/local/bin/bcomp")
    );
    assert_eq!(
        program(Preset::AraxisMerge),
        Path::new("/Applications/Araxis Merge.app/Contents/Utilities/compare")
    );
}

#[test]
fn the_names_and_values_of_the_setting_read() {
    for (value, preset) in [
        ("file_merge", Preset::FileMerge),
        ("kaleidoscope", Preset::Kaleidoscope),
        ("beyond_compare", Preset::BeyondCompare),
        ("araxis_merge", Preset::AraxisMerge),
        ("winmerge", Preset::WinMerge),
    ] {
        assert_eq!(Preset::from_setting(value), Some(preset));
    }
    assert_eq!(Preset::from_setting(CUSTOM), None);
    assert_eq!(Preset::from_setting("meld"), None);
    assert_eq!(Preset::AraxisMerge.name(), "Araxis Merge");
}

#[test]
fn a_later_location_is_taken_when_the_first_is_missing() {
    assert_eq!(
        on_mac(Preset::Kaleidoscope, None, only("/opt/homebrew/bin/ksdiff")),
        Ok(PathBuf::from("/opt/homebrew/bin/ksdiff"))
    );
    let bundle = "/Applications/Beyond Compare.app/Contents/MacOS/bcomp";
    assert_eq!(
        on_mac(Preset::BeyondCompare, None, only(bundle)),
        Ok(PathBuf::from(bundle))
    );
}

#[test]
fn only_fixed_places_are_searched_never_the_path() {
    // A tool named like the program in a folder of PATH, in the working folder or beside us.
    let elsewhere = |path: &Path| {
        path.file_name().is_some_and(|name| {
            ["ksdiff", "bcomp", "opendiff", "compare"]
                .iter()
                .any(|tool| name == *tool)
        }) && !path.starts_with("/usr")
            && !path.starts_with("/opt/homebrew")
            && !path.starts_with("/Applications")
    };
    for preset in [
        Preset::FileMerge,
        Preset::Kaleidoscope,
        Preset::BeyondCompare,
        Preset::AraxisMerge,
    ] {
        assert_eq!(on_mac(preset, None, elsewhere), Err(NotFound(preset)));
    }
}

#[test]
fn araxis_is_taken_from_its_bundle_only_where_imagemagick_has_compare() {
    for imagemagick in [
        "/usr/local/bin/compare",
        "/usr/bin/compare",
        "/opt/homebrew/bin/compare",
    ] {
        assert_eq!(
            on_mac(Preset::AraxisMerge, None, only(imagemagick)),
            Err(NotFound(Preset::AraxisMerge)),
            "{imagemagick}"
        );
    }
    let home = Path::new("/Users/me");
    let own = "/Users/me/Applications/Araxis Merge.app/Contents/Utilities/compare";
    assert_eq!(
        on_mac(Preset::AraxisMerge, Some(home), only(own)),
        Ok(PathBuf::from(own))
    );
}

#[test]
fn a_missing_tool_is_not_found_and_names_the_preset() {
    for preset in [
        Preset::FileMerge,
        Preset::Kaleidoscope,
        Preset::BeyondCompare,
        Preset::AraxisMerge,
    ] {
        assert_eq!(on_mac(preset, None, |_| false), Err(NotFound(preset)));
    }
}

#[test]
fn the_kaleidoscope_bundle_is_tried_in_both_places_and_in_both_application_folders() {
    let home = Path::new("/Users/me");
    let order = RefCell::new(Vec::new());
    let probe = |path: &Path| {
        order.borrow_mut().push(path.to_path_buf());
        false
    };
    let _ = on_mac(Preset::Kaleidoscope, Some(home), probe);
    let tail: Vec<PathBuf> = order.borrow().iter().skip(2).cloned().collect();
    assert_eq!(
        tail,
        [
            "/Applications/Kaleidoscope.app/Contents/MacOS/ksdiff",
            "/Applications/Kaleidoscope.app/Contents/Resources/bin/ksdiff",
            "/Users/me/Applications/Kaleidoscope.app/Contents/MacOS/ksdiff",
            "/Users/me/Applications/Kaleidoscope.app/Contents/Resources/bin/ksdiff",
        ]
        .map(PathBuf::from)
    );
    let both = |path: &Path| path.starts_with("/Applications") || path.starts_with("/Users");
    assert_eq!(
        on_mac(Preset::Kaleidoscope, Some(home), both),
        Ok(PathBuf::from(
            "/Applications/Kaleidoscope.app/Contents/MacOS/ksdiff"
        )),
        "the first existing wins"
    );
    let second = "/Applications/Kaleidoscope.app/Contents/Resources/bin/ksdiff";
    assert_eq!(
        on_mac(Preset::Kaleidoscope, Some(home), only(second)),
        Ok(PathBuf::from(second))
    );
}

/// Only macOS looks in the home; a `/` path is not absolute on Windows.
#[cfg(unix)]
#[test]
fn a_relative_or_empty_home_is_ignored() {
    assert_eq!(absolute_home(None), None);
    for home in ["", ".", "me", "../x"] {
        assert_eq!(absolute_home(Some(home.into())), None, "{home:?}");
    }
    assert_eq!(
        absolute_home(Some("/Users/me".into())),
        Some(PathBuf::from("/Users/me"))
    );
    // A relative home adds no candidate, so a file named like one in the working folder is not run.
    let relative = absolute_home(Some("rel".into()));
    let probed = RefCell::new(Vec::new());
    let _ = on_mac(Preset::Kaleidoscope, relative.as_deref(), |path| {
        probed.borrow_mut().push(path.to_path_buf());
        false
    });
    assert!(probed.borrow().iter().all(|path| path.is_absolute()));
    assert_eq!(probed.borrow().len(), 4);
}

#[cfg(unix)]
#[test]
fn a_program_must_be_a_regular_file_with_an_execute_bit() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().expect("dir");
    let program = |name: &str, mode: u32| {
        let path = dir.path().join(name);
        std::fs::write(&path, "#!/bin/sh\n").expect("write");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("mode");
        path
    };
    assert!(is_runnable(&program("run", 0o755)));
    assert!(!is_runnable(&program("plain", 0o644)));
    assert!(!is_runnable(dir.path()), "a folder is no program");
    assert!(!is_runnable(&dir.path().join("missing")));
    // A non-executable early candidate does not hide a later one.
    let (early, late) = (program("early", 0o644), program("late", 0o755));
    let first_runnable = [early, late.clone()]
        .into_iter()
        .find(|path| is_runnable(path));
    assert_eq!(first_runnable, Some(late));
}

#[test]
fn the_arguments_are_the_two_files_one_element_each() {
    let args = arguments(
        Preset::BeyondCompare,
        Path::new("/home/me/a file.txt"),
        Path::new("/tmp/b.txt"),
    );
    assert_eq!(
        args,
        ["/home/me/a file.txt", "/tmp/b.txt"].map(OsString::from)
    );
}

#[test]
fn a_name_with_a_leading_dash_or_at_sign_is_never_an_option_or_a_script() {
    let args = arguments(
        Preset::BeyondCompare,
        Path::new("-rf"),
        Path::new("--version"),
    );
    assert_eq!(args, ["./-rf", "./--version"].map(OsString::from));
    let args = arguments(
        Preset::BeyondCompare,
        Path::new("@script"),
        Path::new("@@x"),
    );
    assert_eq!(args, ["./@script", "./@@x"].map(OsString::from));
    let args = arguments(
        Preset::BeyondCompare,
        Path::new("/x/-rf"),
        Path::new("sub/@b"),
    );
    assert_eq!(args, ["/x/-rf", "sub/@b"].map(OsString::from));
}

#[test]
fn bcomp_is_found_where_linux_installs_it() {
    assert_eq!(
        locate(
            Preset::BeyondCompare,
            &on(Platform::Linux, None),
            only("/usr/bin/bcomp")
        ),
        Ok(PathBuf::from("/usr/bin/bcomp"))
    );
}
