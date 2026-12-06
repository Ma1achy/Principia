//! `validation::paths` on Windows' forms, fed as text so that any platform shows them (REQ-TOOL-237): a verbatim
//! drive or UNC path loses its prefix and no other path changes; an escaped path, spliced into a JSON string, reads back as the
//! plain path; Windows output's `\` reads as `/`. (Its TOML reading is checked in xtask's `tests/paths.rs`, beside a
//! TOML parser.) Each test registers a negative control (R-176).

use std::path::{Path, PathBuf};

use validation::negative_control;
use validation::paths::{escaped, plain, slashed};

/// Each path of `cases` and what `plain` must make of it: a verbatim drive path and a verbatim UNC path lose their
/// prefixes; a drive path, a UNC path, a Unix path, a relative path and a bare prefix are unchanged.
const PLAIN: [(&str, &str); 7] = [
    (
        r"\\?\E:\actions-runner\_work\crates\validation",
        r"E:\actions-runner\_work\crates\validation",
    ),
    (r"\\?\UNC\server\share\crates", r"\\server\share\crates"),
    (r"E:\runner-tools\target", r"E:\runner-tools\target"),
    (r"\\server\share\crates", r"\\server\share\crates"),
    (
        "/Users/runner/crates/validation",
        "/Users/runner/crates/validation",
    ),
    ("crates/validation", "crates/validation"),
    (r"\\?", r"\\?"),
];

/// `strip` gives each path of `cases` as the case says.
fn check_plain(strip: fn(&Path) -> PathBuf, cases: &[(&str, &str)]) {
    for (path, want) in cases {
        assert_eq!(
            strip(Path::new(path)),
            Path::new(want),
            "the plain form of {path:?} is not {want:?}"
        );
    }
}

#[test]
fn paths_plain_drops_only_the_verbatim_prefix() {
    check_plain(plain, &PLAIN);
}

negative_control!(
    paths_plain_drops_only_the_verbatim_prefix,
    "the verbatim prefix kept",
    expected = r#"the plain form of "\\\\?\\E:\\actions-runner"#,
    check_plain(Path::to_path_buf, &PLAIN)
);

/// Verbatim paths at the edge of a drive and what `plain` must make of each: a volume path, a bare drive (`\\?\E:`,
/// absolute, where `E:` alone is relative), a device path, a drive with no `\` after it, a digit for a letter and a
/// two-letter name keep their prefixes, since without it each would read as relative.
const VERBATIM_EDGE: [(&str, &str); 7] = [
    (r"\\?\Volume{0}\a", r"\\?\Volume{0}\a"),
    (r"\\?\E:", r"\\?\E:"),
    (
        r"\\?\GLOBALROOT\Device\HarddiskVolume1\a",
        r"\\?\GLOBALROOT\Device\HarddiskVolume1\a",
    ),
    (r"\\?\E:a", r"\\?\E:a"),
    (r"\\?\1:\a", r"\\?\1:\a"),
    (r"\\?\EF:\a", r"\\?\EF:\a"),
    (r"\\?\E", r"\\?\E"),
];

#[test]
fn paths_plain_keeps_other_verbatim_forms() {
    check_plain(plain, &VERBATIM_EDGE);
}

negative_control!(
    paths_plain_keeps_other_verbatim_forms,
    "the verbatim prefix dropped from every path",
    expected = r#"the plain form of "\\\\?\\Volume{0}\\a""#,
    check_plain(
        |p| PathBuf::from(p.to_str().unwrap().trim_start_matches(r"\\?\")),
        &VERBATIM_EDGE
    )
);

/// Paths with each character a JSON or TOML string escapes: Windows' `\`, verbatim and plain, and a `"`.
const SPLICED: [&str; 4] = [
    r"\\?\E:\actions-runner\_work\Principia\Principia\crates\validation",
    r"E:\runner-tools\target\tmp\deps_targets\case",
    "/Users/runner/crates/validation",
    r#"C:\a "quoted" dir\crates"#,
];

/// Each path of [`SPLICED`], spliced by `splice` into a JSON string, reads back as its [`plain`] form.
fn check_json(splice: fn(&Path) -> String) {
    for path in SPLICED {
        let doc = format!(
            r#"{{"src_path": "{}/crates/kernel/src/lib.rs"}}"#,
            splice(Path::new(path))
        );
        let read: Result<serde_json::Value, _> = serde_json::from_str(&doc);
        let want = format!(
            "{}/crates/kernel/src/lib.rs",
            plain(Path::new(path)).display()
        );
        assert!(
            read.as_ref()
                .is_ok_and(|v| v["src_path"].as_str() == Some(want.as_str())),
            "{path:?} spliced into JSON does not read back as {want:?}: {doc} reads {read:?}"
        );
    }
}

#[test]
fn paths_escaped_reads_back_from_json() {
    check_json(escaped);
}

negative_control!(
    paths_escaped_reads_back_from_json,
    "the path spliced as its text, unescaped",
    expected = "spliced into JSON does not read back",
    check_json(|p| p.to_str().unwrap().to_owned())
);

/// `read` makes Windows output name its file as the test writes it, and leaves output with `/` as it is.
fn check_slashed(read: fn(&str) -> String) {
    let windows = r"error[E0433]: crates\kernel\src\lib.rs:3:5: failed to resolve";
    assert!(
        read(windows).contains("crates/kernel/src/lib.rs:3:5"),
        "Windows output read as {:?} does not name crates/kernel/src/lib.rs",
        read(windows)
    );
    let unix = "error[E0433]: crates/kernel/src/lib.rs:3:5: failed to resolve";
    assert_eq!(read(unix), unix, "output with `/` changed");
}

#[test]
fn paths_slashed_reads_windows_output() {
    check_slashed(slashed);
}

negative_control!(
    paths_slashed_reads_windows_output,
    "the separator left as `\\`",
    expected = "does not name crates/kernel/src/lib.rs",
    check_slashed(str::to_owned)
);

/// `plain` strips verbatim prefixes only; `escaped` and `slashed` read back.
mod verbatim_forms {
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use validation::paths::{escaped, plain, slashed};

    /// The requirement's two verbatim forms and what they become.
    const VERBATIM: [(&str, &str); 2] = [(r"\\?\E:\a", r"E:\a"), (r"\\?\UNC\s\h", r"\\s\h")];

    /// Paths that are not verbatim, which no step may change: a drive path, a UNC path, a device path, a relative path
    /// with `\`, a Unix path, an empty path.
    const UNCHANGED: [&str; 6] = [r"E:\a", r"\\s\h", r"\\.\pipe\a", r"a\b", "/a/b", ""];

    /// `strip` gives the requirement's verbatim forms without their prefix and leaves every other path as it is.
    fn check_plain(strip: fn(&Path) -> PathBuf) {
        for (path, want) in VERBATIM {
            assert_eq!(
                strip(Path::new(path)),
                Path::new(want),
                "qa: the verbatim path {path:?} did not lose its prefix"
            );
        }
        for path in UNCHANGED {
            assert_eq!(
                strip(Path::new(path)),
                Path::new(path),
                "qa: the path {path:?}, not verbatim, changed"
            );
        }
    }

    #[test]
    fn qa_m0_65_plain_strips_the_requirements_verbatim_forms_only() {
        check_plain(plain);
    }

    negative_control!(
        qa_m0_65_plain_strips_the_requirements_verbatim_forms_only,
        "the prefix kept",
        expected = "did not lose its prefix",
        check_plain(Path::to_path_buf)
    );

    /// Verbatim paths, each paired with what a JSON reader must read back: the path without its prefix.
    const VERBATIM_SPLICED: [(&str, &str); 2] =
        [(r"\\?\E:\a", r"E:\a"), (r"\\?\UNC\s\h", r"\\s\h")];

    /// Paths with a `\` or a `"`, none verbatim, each paired with what a JSON reader must read back: itself.
    const ESCAPED_SPLICED: [(&str, &str); 4] = [
        (r"E:\a\crates", r"E:\a\crates"),
        (r"\\s\h", r"\\s\h"),
        (r#"E:\a "b"\c"#, r#"E:\a "b"\c"#),
        ("/a/b", "/a/b"),
    ];

    /// Each path of `cases`, written by `write` between a JSON string's quotes, parses and reads back as the case says,
    /// with no verbatim prefix.
    fn check_json(write: fn(&Path) -> String, cases: &[(&str, &str)]) {
        for (path, want) in cases {
            let doc = format!(r#"["{}"]"#, write(Path::new(path)));
            let read: Option<String> = serde_json::from_str::<Vec<String>>(&doc)
                .ok()
                .and_then(|v| v.into_iter().next());
            assert_eq!(
                read.as_deref(),
                Some(*want),
                "qa: {path:?} written into JSON as {doc} does not read back as {want:?}"
            );
            assert!(
                !read.unwrap_or_default().starts_with(r"\\?\"),
                "qa: {path:?} read back from JSON keeps the verbatim prefix"
            );
        }
    }

    #[test]
    fn qa_m0_65_escaped_verbatim_path_reads_back_plain_from_json() {
        check_json(escaped, &VERBATIM_SPLICED);
    }

    negative_control!(
        qa_m0_65_escaped_verbatim_path_reads_back_plain_from_json,
        "escaped, but with the verbatim prefix kept",
        expected = "does not read back",
        check_json(
            |p| p
                .to_str()
                .unwrap()
                .replace('\\', r"\\")
                .replace('"', "\\\""),
            &VERBATIM_SPLICED
        )
    );

    #[test]
    fn qa_m0_65_escaped_path_reads_back_from_json() {
        check_json(escaped, &ESCAPED_SPLICED);
    }

    negative_control!(
        qa_m0_65_escaped_path_reads_back_from_json,
        "the path unescaped",
        expected = "does not read back",
        check_json(|p| p.to_str().unwrap().to_owned(), &ESCAPED_SPLICED)
    );

    /// `read` makes tool output that names a file with `\` compare equal, by its end, to the `/` path a test writes, and
    /// leaves `/` output as it is.
    fn check_slashed(read: fn(&str) -> String) {
        let windows = r"E:\w\Principia\crates\kernel\src\lib.rs";
        assert!(
        read(windows).ends_with("crates/kernel/src/lib.rs"),
        "qa: Windows output {windows:?} read as {:?} does not end with crates/kernel/src/lib.rs",
        read(windows)
    );
        assert!(
            !read(windows).contains('\\'),
            "qa: Windows output read as {:?} keeps a `\\`",
            read(windows)
        );
        for unix in ["/w/crates/kernel/src/lib.rs", "panicked at src/lib.rs:3:5"] {
            assert_eq!(read(unix), unix, "qa: `/` output changed");
        }
    }

    #[test]
    fn qa_m0_65_slashed_reads_windows_separators_as_slash() {
        check_slashed(slashed);
    }

    negative_control!(
        qa_m0_65_slashed_reads_windows_separators_as_slash,
        "the separator left as `\\`",
        expected = "does not end with crates/kernel/src/lib.rs",
        check_slashed(str::to_owned)
    );
}

/// `plain` never makes a verbatim drive path drive-relative.
mod drive_edge {
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use validation::paths::plain;

    /// Whether `text`, read as a Windows path, is relative to a drive's current directory: a letter, a colon, and no `\`
    /// after it.
    fn drive_relative(text: &str) -> bool {
        matches!(text.as_bytes(), [letter, b':', rest @ ..] if letter.is_ascii_alphabetic() && rest.first() != Some(&b'\\'))
    }

    /// `strip` gives a drive's verbatim root without its prefix, and never turns a verbatim path into a drive-relative one.
    fn check_drive_edge(strip: fn(&Path) -> PathBuf) {
        assert_eq!(
            strip(Path::new(r"\\?\E:\")),
            Path::new(r"E:\"),
            "qa: the verbatim drive root did not lose its prefix"
        );
        for path in [r"\\?\E:", r"\\?\E:a", r"\\?\e:"] {
            let out = strip(Path::new(path));
            let text = out.to_str().expect("a UTF-8 path");
            assert!(
                !drive_relative(text),
                "qa: the absolute verbatim path {path:?} became {text:?}, which reads as relative"
            );
        }
    }

    #[test]
    fn qa_m0_65_plain_never_makes_a_verbatim_drive_relative() {
        check_drive_edge(plain);
    }

    negative_control!(
        qa_m0_65_plain_never_makes_a_verbatim_drive_relative,
        "the prefix stripped before any drive letter and colon",
        expected = "which reads as relative",
        check_drive_edge(|p| {
            let text = p.to_str().unwrap();
            match text.strip_prefix(r"\\?\") {
                Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
                _ => p.to_path_buf(),
            }
        })
    );
}
