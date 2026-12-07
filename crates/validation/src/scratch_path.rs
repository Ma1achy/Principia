//! The one place a test's scratch path is chosen. Std only, so a crate that cannot depend on `validation` (the GUI)
//! includes this file with `#[path]`.
//!
//! A path is `<root>/<tag>-<test>-<pid>-<n>`: `tag` is what the caller names it, `test` the running test's full name
//! (libtest names its thread so, and a negative control's ends in `::negative_control`, so a test and its control
//! differ), `pid` separates processes, `n` is a counter shared by every caller in the process. The counter alone makes
//! two calls differ whatever the names are, which is what a per-helper counter or a bare `name` could not: two helpers
//! in one binary, or a test and its control running at once, got the same folder and deleted each other's.
//!
//! A folder a test keeps warm across runs (a cargo target directory) takes [`kept`] instead: the same path for the same
//! test and tag, so it stays warm, and still its own: the test's full name is in it.
//!
//! Don't build a scratch path from `CARGO_TARGET_TMPDIR` or `temp_dir()` by hand: it is shared by every test
//! in the process tree. The `no_test_picks_its_own_scratch_path` check (validation's `scratch_guard` tests) refuses it.

// The GUI includes this file and uses only part of it.
#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

/// The process-wide count that makes every path differ.
static NEXT: AtomicUsize = AtomicUsize::new(0);

/// How many characters of the test's name go into the path, from its end: the test and control arm are what differ.
const NAME_CHARS: usize = 48;

/// A fresh scratch path under `root` (the system temp folder when `None`); nothing is made there, and none is
/// returned twice by this process. `root` is `option_env!("CARGO_TARGET_TMPDIR")` taken in the caller's crate, which is
/// why [`scratch_path!`](crate::scratch_path!) passes it.
pub fn unique(root: Option<&str>, tag: impl AsRef<str>) -> PathBuf {
    let thread = std::thread::current();
    let test = thread.name().unwrap_or("unnamed");
    unique_for(root, tag.as_ref(), test)
}

/// [`unique`] for a stated test name, so a test can ask what two named tests would get.
pub fn unique_for(root: Option<&str>, tag: &str, test: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = root.map_or_else(std::env::temp_dir, PathBuf::from);
    let test = clean(test);
    let test = &test[test.len().saturating_sub(NAME_CHARS)..];
    root.join(format!("{}-{test}-{}-{n}", clean(tag), std::process::id()))
}

/// A path named for `tag` and the running test (its control arm included), the same on every call and every run: for a
/// build folder a test keeps warm across runs. Two tests, or a test and its control, never get the same one; a test
/// calling it twice with one tag gets one folder, which is the point.
pub fn kept(root: Option<&str>, tag: impl AsRef<str>) -> PathBuf {
    let thread = std::thread::current();
    kept_for(root, tag.as_ref(), thread.name().unwrap_or("unnamed"))
}

/// [`kept`] for a stated test name.
pub fn kept_for(root: Option<&str>, tag: &str, test: &str) -> PathBuf {
    let root = root.map_or_else(std::env::temp_dir, PathBuf::from);
    let test = clean(test);
    root.join(format!("{}-{test}", clean(tag)))
}

/// A scratch path of the form `<root>/<tag>-<owner>-<n>`, for a test that needs a folder to look as if process
/// `owner` made it (a sweep of a dead test's folders). `n` is the same process-wide counter, so two calls differ.
pub fn unique_owned(root: Option<&str>, tag: impl AsRef<str>, owner: i32) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let root = root.map_or_else(std::env::temp_dir, PathBuf::from);
    root.join(format!("{}-{owner}-{n}", clean(tag.as_ref())))
}

/// `text` with every character a path component can't carry as is, `::` and `/` among them, made `_`.
fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// A fresh scratch path named for `tag` (see [`scratch_path`](crate::scratch_path)), under the calling crate's
/// `CARGO_TARGET_TMPDIR` where cargo sets it, else the system temp folder.
#[macro_export]
macro_rules! scratch_path {
    ($tag:expr) => {
        $crate::scratch_path::unique(option_env!("CARGO_TARGET_TMPDIR"), $tag)
    };
}

/// [`unique_owned`] for the calling crate's `CARGO_TARGET_TMPDIR`.
#[macro_export]
macro_rules! scratch_path_owned {
    ($tag:expr, $owner:expr) => {
        $crate::scratch_path::unique_owned(option_env!("CARGO_TARGET_TMPDIR"), $tag, $owner)
    };
}

/// [`kept`] for the calling crate's `CARGO_TARGET_TMPDIR`.
#[macro_export]
macro_rules! kept_path {
    ($tag:expr) => {
        $crate::scratch_path::kept(option_env!("CARGO_TARGET_TMPDIR"), $tag)
    };
}
