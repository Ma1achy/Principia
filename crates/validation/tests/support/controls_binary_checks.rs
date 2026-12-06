//! The check of the binary-only crate's control, shared by its test and its control so the control runs the check it controls.

use super::controls_fixture::Verdict;

/// `binary_only_crate_is_checked_and_passes`'s check.
pub fn check_bin_only_passes(v: &Verdict) {
    assert!(
        v.ok,
        "a binary-only crate whose one test has a discriminating control failed the command:\n{}",
        v.all()
    );
}
