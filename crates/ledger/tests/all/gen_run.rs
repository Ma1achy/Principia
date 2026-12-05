//! The generator driver's write step (dd_generation_root §1): `gen::run` writes each emitted file under the root and
//! returns the paths written; a file whose content matches the file on disk is left untouched and reported unchanged
//! The comparison is on bytes: every on-disk file that is not identical (same length, a prefix, an extra byte,
//! empty, not UTF-8, or absent under a directory that does not yet exist) is rewritten, and a file alongside it,
//! identical on disk, is left untouched either way.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ledger::gen::{self, Emitter, Generated};
use ledger::schema::{Entry, Ledger, Word};
use validation::negative_control;

fn stub(_: &[Word], _: &[Entry]) -> Vec<Generated> {
    vec![Generated {
        path: PathBuf::from("gen/stub.txt"),
        contents: "stub\n".to_owned(),
    }]
}

/// `run` with `emitters` under a fresh root named `case` writes `gen/stub.txt`, with the stub's contents.
fn check_run_writes_the_stub(case: &str, emitters: &[Emitter]) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = std::fs::remove_dir_all(&root);
    let outcome = gen::run(&Ledger::default(), emitters, &root).expect("run failed");
    assert_eq!(
        outcome.written,
        [PathBuf::from("gen/stub.txt")],
        "paths written"
    );
    let contents =
        std::fs::read_to_string(root.join("gen/stub.txt")).expect("stub file not written");
    assert_eq!(contents, "stub\n", "stub file contents");
}

#[test]
fn gen_run_writes_each_emitted_file_under_the_root() {
    check_run_writes_the_stub("gen_run", &[stub]);
}

negative_control!(
    gen_run_writes_each_emitted_file_under_the_root,
    "with no emitter nothing is written, so the paths check must fail",
    expected = "paths written",
    check_run_writes_the_stub("gen_run_control", &[])
);

/// The modification time the stub file is set back to before the second run, so a rewrite shows however coarse the
/// filesystem's clock.
const PAST: Duration = Duration::from_secs(1_000_000_000);

/// Runs `run` with the stub emitter under a fresh root named `case`, replaces the stub file with `on_disk` and ages it,
/// runs again, and asserts the file is `rewritten` or not: its report, its modification time, and that it then holds
/// the stub's contents.
fn check_second_run(case: &str, on_disk: &str, rewritten: bool) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = std::fs::remove_dir_all(&root);
    gen::run(&Ledger::default(), &[stub], &root).expect("first run failed");
    let file = root.join("gen/stub.txt");
    std::fs::write(&file, on_disk).expect("replace the stub file");
    std::fs::File::options()
        .write(true)
        .open(&file)
        .and_then(|f| f.set_modified(SystemTime::UNIX_EPOCH + PAST))
        .expect("age the stub file");
    let outcome = gen::run(&Ledger::default(), &[stub], &root).expect("second run failed");
    let (written, unchanged) = if rewritten {
        (vec![PathBuf::from("gen/stub.txt")], vec![])
    } else {
        (vec![], vec![PathBuf::from("gen/stub.txt")])
    };
    assert_eq!(
        (outcome.written, outcome.unchanged),
        (written, unchanged),
        "second run's report (written, unchanged)"
    );
    let moved = std::fs::metadata(&file)
        .and_then(|m| m.modified())
        .expect("stub file's modification time")
        != SystemTime::UNIX_EPOCH + PAST;
    assert_eq!(moved, rewritten, "stub file's modification time moved");
    let contents = std::fs::read_to_string(&file).expect("stub file");
    assert_eq!(
        contents, "stub\n",
        "stub file contents after the second run"
    );
}

#[test]
fn gen_run_unchanged_file_is_left_untouched() {
    check_second_run("gen_run_unchanged", "stub\n", false);
}

negative_control!(
    gen_run_unchanged_file_is_left_untouched,
    "the file on disk differs from the stub's contents, so the driver must rewrite it",
    expected = "second run's report (written, unchanged)",
    check_second_run("gen_run_unchanged_control", "stub edited\n", false)
);

#[test]
fn gen_run_changed_file_is_rewritten() {
    check_second_run("gen_run_changed", "stub edited\n", true);
}

negative_control!(
    gen_run_changed_file_is_rewritten,
    "the file on disk already holds the stub's contents, so the driver must leave it",
    expected = "second run's report (written, unchanged)",
    check_second_run("gen_run_changed_control", "stub\n", true)
);

const TARGET: &str = "qa/deep/nested/target.txt";
const TARGET_CONTENTS: &str = "generated target\n";
const OTHER: &str = "qa/other.txt";
const OTHER_CONTENTS: &str = "generated other\n";

fn two_files(_: &[Word], _: &[Entry]) -> Vec<Generated> {
    vec![
        Generated {
            path: PathBuf::from(TARGET),
            contents: TARGET_CONTENTS.to_owned(),
        },
        Generated {
            path: PathBuf::from(OTHER),
            contents: OTHER_CONTENTS.to_owned(),
        },
    ]
}

fn age(path: &Path) {
    std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|f| f.set_modified(SystemTime::UNIX_EPOCH + PAST))
        .expect("age the file");
}

fn moved(path: &Path) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .expect("modification time")
        != SystemTime::UNIX_EPOCH + PAST
}

/// Under a fresh root named `case`: `other` already holds its generated content (aged); the target is `on_disk`
/// (aged), or absent with its directory absent when `None`. After one driver run, the target must be reported
/// `written` exactly when `rewritten`, its mtime must move exactly then, and it must hold the generated content; the
/// other file must be reported unchanged, keep its mtime and its content.
fn check_driver(case: &str, on_disk: Option<&[u8]>, rewritten: bool) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(case);
    let _ = std::fs::remove_dir_all(&root);
    let target = root.join(TARGET);
    let other = root.join(OTHER);
    std::fs::create_dir_all(other.parent().unwrap()).expect("create the root");
    std::fs::write(&other, OTHER_CONTENTS).expect("write the other file");
    age(&other);
    if let Some(bytes) = on_disk {
        std::fs::create_dir_all(target.parent().unwrap()).expect("create the target's directory");
        std::fs::write(&target, bytes).expect("write the target");
        age(&target);
    }

    let outcome = gen::run(&Ledger::default(), &[two_files], &root).expect("the driver refused");

    let (written, unchanged) = if rewritten {
        (vec![PathBuf::from(TARGET)], vec![PathBuf::from(OTHER)])
    } else {
        (vec![], vec![PathBuf::from(TARGET), PathBuf::from(OTHER)])
    };
    let mut reported_unchanged = outcome.unchanged.clone();
    reported_unchanged.sort();
    let mut expected_unchanged = unchanged;
    expected_unchanged.sort();
    assert_eq!(
        (outcome.written, reported_unchanged),
        (written, expected_unchanged),
        "report (written, unchanged)"
    );
    assert_eq!(
        moved(&target),
        rewritten,
        "target's modification time moved"
    );
    assert_eq!(
        std::fs::read(&target).expect("target after the run"),
        TARGET_CONTENTS.as_bytes(),
        "target's content after the run"
    );
    assert!(
        !moved(&other),
        "the unchanged file's modification time moved"
    );
    assert_eq!(
        std::fs::read_to_string(&other).expect("other after the run"),
        OTHER_CONTENTS,
        "the unchanged file's content"
    );
}

#[test]
fn driver_identical_file_is_left_untouched() {
    check_driver("driver_identical", Some(TARGET_CONTENTS.as_bytes()), false);
}

negative_control!(
    driver_identical_file_is_left_untouched,
    "a one-byte edit on disk must be rewritten, so expecting it untouched fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_identical_control",
        Some(b"generated targeT\n"),
        false
    )
);

#[test]
fn driver_same_length_edit_is_rewritten() {
    check_driver("driver_same_length", Some(b"generated targeT\n"), true);
}

negative_control!(
    driver_same_length_edit_is_rewritten,
    "an identical file must be left, so expecting it rewritten fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_same_length_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

#[test]
fn driver_prefix_is_rewritten() {
    check_driver("driver_prefix", Some(b"generated tar"), true);
}

negative_control!(
    driver_prefix_is_rewritten,
    "an identical file must be left, so expecting it rewritten fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_prefix_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

#[test]
fn driver_extra_byte_is_rewritten() {
    check_driver("driver_extra", Some(b"generated target\n\n"), true);
}

negative_control!(
    driver_extra_byte_is_rewritten,
    "an identical file must be left, so expecting it rewritten fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_extra_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

#[test]
fn driver_empty_is_rewritten() {
    check_driver("driver_empty", Some(b""), true);
}

negative_control!(
    driver_empty_is_rewritten,
    "an identical file must be left, so expecting it rewritten fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_empty_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

#[test]
fn driver_not_utf8_is_rewritten() {
    check_driver(
        "driver_not_utf8",
        Some(b"generated \xff\xfe target\n"),
        true,
    );
}

negative_control!(
    driver_not_utf8_is_rewritten,
    "an identical file must be left, so expecting it rewritten fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_not_utf8_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

#[test]
fn driver_absent_file_in_absent_directory_is_written() {
    check_driver("driver_absent", None, true);
}

negative_control!(
    driver_absent_file_in_absent_directory_is_written,
    "an identical file must be left, so expecting it written fails",
    expected = "report (written, unchanged)",
    check_driver(
        "driver_absent_control",
        Some(TARGET_CONTENTS.as_bytes()),
        true
    )
);

/// `files` are the checked-in ones: each file the registered emitters write is byte-for-byte what `read` returns for
/// its path under the repository root. Names every stale file at once.
fn check_checked_in_files(files: &[Generated], read: &dyn Fn(&Path) -> String) {
    assert!(!files.is_empty(), "the registered emitters write no file");
    let stale: Vec<String> = files
        .iter()
        .filter(|g| read(&g.path) != g.contents)
        .map(|g| g.path.display().to_string())
        .collect();
    assert!(
        stale.is_empty(),
        "checked-in generated files are not the emitters' output: {stale:?}; run `cargo xtask codegen`"
    );
}

/// What is checked in at `path`; a missing file panics naming it.
fn on_disk(path: &Path) -> String {
    let full = crate::repo_root().join(path);
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{}: {e}", full.display()))
}

/// Every file every registered emitter writes (Rust, WGSL, catalogue, links, reductions, steppers, nsub, fragments,
/// arctan, circle) equals the checked-in file: one loop over the driver's own emitter list, so a new emitter is covered
/// the day it is registered.
#[test]
fn gen_run_every_checked_in_generated_file_is_the_emitters_output() {
    let files =
        gen::generate(&ledger::layout(), gen::EMITTERS).expect("the payload ledger generates");
    check_checked_in_files(&files, &on_disk);
}

negative_control!(
    gen_run_every_checked_in_generated_file_is_the_emitters_output,
    "a stale copy of any one emitted file, in turn, must be caught: the loop covers every file, not just the first",
    expected = "checked-in generated files are not the emitters' output",
    {
        let files = gen::generate(&ledger::layout(), gen::EMITTERS).expect("the payload ledger generates");
        for g in &files {
            let caught = std::panic::catch_unwind(|| {
                check_checked_in_files(&files, &|p| {
                    let text = on_disk(p);
                    if p == g.path {
                        format!("{text}\n// edited by hand\n")
                    } else {
                        text
                    }
                })
            });
            assert!(caught.is_err(), "a stale {} went unnoticed", g.path.display());
        }
        check_checked_in_files(&files, &|_| String::new())
    }
);
