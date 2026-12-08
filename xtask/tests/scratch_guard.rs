//! The scratch guard (REQ-VAL-178, R-342) in xtask's tests: its tests, shared with the other crates'.

use crate::scratch;

#[path = "../../crates/validation/tests/support/scratch_guard.rs"]
mod checks;
