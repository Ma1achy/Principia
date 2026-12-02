//! The shadow-off variants hold no shadow state, and no ensemble variant exists (`engine::variants`,
//! `kernel::stage::survey_variants`).
//!
//! **The criteria, fixed before the first run.**
//! - every shadow-off variant has zero shadow words and four bindings (the uniform, the thresholds, the records, the
//!   slots); every shadow-on one has the shadow's words and six; in the kernel's source the shadow-off entry's
//!   parameters name no `shadows` buffer and no Benettin uniform;
//! - no kernel survey entry is named for the ensemble or the copies: every entry is the default or an occupant's, with
//!   the shadow off or on;
//! - E = 0 dispatches no copy beside copy 0: the plan holds one survey step, `copy_index` 0.
//!
//! **Controls.** A shadow-off variant with shadow words; a shadow-off entry that binds `shadows`; an entry named for
//! the ensemble; a plan at E = 0 that dispatches a copy.

use std::path::Path;

use engine::flat_grid::{plan, Step};
use engine::variants::SurveyVariant;
use validation::negative_control;

fn source() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/survey_variants.rs");
    std::fs::read_to_string(p).expect("the kernel's survey variants")
}

/// The parameter list of the macro's shadow-off entry in `source`.
fn off_entry_params(source: &str) -> &str {
    let from = source.find("pub fn $off(").expect("the off entry");
    let rest = &source[from..];
    &rest[..rest.find(") {").expect("its parameters")]
}

fn check_state(shadow_words: impl Fn(SurveyVariant) -> usize, off_params: &str) {
    for v in SurveyVariant::all() {
        if v.ftle {
            assert_eq!(v.bindings(), 6);
            assert!(shadow_words(v) > 0, "a shadow-on variant holds no shadow");
        } else {
            assert_eq!(
                v.bindings(),
                4,
                "a shadow-off variant binds more than four buffers"
            );
            assert_eq!(
                shadow_words(v),
                0,
                "a shadow-off variant holds shadow state"
            );
        }
    }
    assert!(
        !off_params.contains("shadows") && !off_params.contains("FtleUniforms"),
        "the shadow-off entry binds shadow state"
    );
}

#[test]
fn ftle_off_no_shadow() {
    let s = source();
    check_state(SurveyVariant::shadow_words, off_entry_params(&s));
}

negative_control!(
    ftle_off_no_shadow,
    "a shadow-off variant with shadow words",
    expected = "a shadow-off variant holds shadow state",
    check_state(|_| 16, off_entry_params(&source()))
);

negative_control!(
    ftle_off_no_shadow_binding,
    "a shadow-off entry that binds the shadow buffer",
    expected = "the shadow-off entry binds shadow state",
    check_state(
        SurveyVariant::shadow_words,
        "pub fn $off(shadows: &mut [u32]"
    )
);

fn check_no_ensemble(entries: &[&str]) {
    for e in entries {
        assert!(
            !e.contains("ensemble") && !e.contains("copies") && !e.contains("copy"),
            "an entry is named for the ensemble: {e}"
        );
    }
}

#[test]
fn ftle_off_no_ensemble_variant() {
    let mut entries: Vec<&str> = SurveyVariant::all().iter().map(|v| v.entry()).collect();
    check_no_ensemble(&entries);
    // The kernel's own entry functions, read from its source: the survey's and the variants'.
    let kernel = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage");
    let text = [
        source(),
        std::fs::read_to_string(kernel.join("survey.rs")).expect("survey"),
    ]
    .join("\n");
    let spirv: Vec<&str> = text
        .split("#[spirv(compute(threads(")
        .skip(1)
        .filter_map(|b| b.split("pub fn ").nth(1)?.split(['(', '<']).next())
        .collect();
    assert!(spirv.len() >= 4, "the source read finds the entries");
    entries.extend(spirv);
    check_no_ensemble(&entries);
}

negative_control!(
    ftle_off_no_ensemble_variant,
    "an entry named for the ensemble",
    expected = "an entry is named for the ensemble",
    check_no_ensemble(&["stage_survey_survey", "stage_survey_ensemble"])
);

fn check_e0(steps: &[Step]) {
    let copies: Vec<u32> = steps
        .iter()
        .filter_map(|s| match s {
            Step::Survey { copy_index, .. } => Some(*copy_index),
            Step::Resolve { .. } => None,
        })
        .collect();
    assert_eq!(copies, [0], "E = 0 dispatches a copy beside copy 0");
}

#[test]
fn ftle_off_e0_dispatches_no_copy() {
    check_e0(&plan(64, 0));
}

negative_control!(
    ftle_off_e0_dispatches_no_copy,
    "a plan at E = 0 that dispatches a copy",
    expected = "E = 0 dispatches a copy beside copy 0",
    check_e0(&plan(64, 1))
);
