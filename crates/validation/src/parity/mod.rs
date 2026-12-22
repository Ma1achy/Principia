//! The parity suite (parity contract § 2, § 6): what the GPU and the CPU are held to on every kernel change, and what is
//! reported beside it.
//!
//! - **The picture**: `three_arm`, on grids.
//! - **Tier N**: `harness::tier_n`, one decode and one step.
//! - **Tier S**: the [`scenes`]' whole marches, their ends by [`tier_s`] and their traces by [`onset`]. A scene marked
//!   regular blocks; a chaotic one is reported.
//! - **The label flips** ([`flips`]): one backend against the CPU, or two against each other. Reported, never judged.
//!
//! **Not held here**, so a green suite says nothing of them: every other regularisation and stepper over a whole march;
//! the values of the FTLE; when an escape is detected, since the regular scenes that escape all end at the horizon; and a
//! force wrong by one part in ten thousand under the default pair, which passes every limit here.
//!
//! The plan is unclear here: it asks for one test file holding all of these; chose to keep `three_arm`'s and Tier N's
//! tests where they are and add the rest beside them, since a file of its own would be one more binary to link.
//!
//! **The words.** PASS; EXPLAINED DIVERGENCE, a difference with the measurement that explains it; UNEXPLAINED, anything
//! else.

pub mod device;
pub mod flips;
pub mod onset;
pub mod scenes;
pub mod tier_s;

use std::fmt;

/// How a comparison reads (the module's note).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Within its criterion.
    Pass,
    /// Outside it, with the measurement that explains it.
    Explained,
    /// Outside it, with none.
    Unexplained,
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Verdict::Pass => "PASS",
            Verdict::Explained => "EXPLAINED DIVERGENCE",
            Verdict::Unexplained => "UNEXPLAINED",
        })
    }
}
