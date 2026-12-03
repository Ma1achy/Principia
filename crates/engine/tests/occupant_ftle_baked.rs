//! The occupant and the shadow are baked into the survey's entries (`kernel::stage::survey_variants`,
//! `engine::variants`), never branched on at run time.
//!
//! **The criteria, fixed before the first run.**
//! - `occupant_ftle_baked`: every compiled (occupant, shadow) pair names its own entry, nine of them, and each entry is
//!   a function in the kernel's source; the default occupant with the shadow is refused.
//! - `occupant_ftle_baked_no_branch`: no `if` in the kernel's variant lanes reads the shadow, the occupant or a
//!   variant, and the per-dispatch uniform (`SurveyUniforms`) is the two rows it was, with no field for either.
//! - `occupant_ftle_baked_e`: E = 0 and E = 3 dispatch the one entry: the plans' survey steps differ only in
//!   `copy_index`, and the selected variant is the same.
//! - `occupant_ftle_baked_same_sample`: for each stepper, a march with the shadow on writes the `SimState` the
//!   march with it off writes, word for word but the `S` word, which holds the shadow's sum, on the same records.
//!
//! **Controls.** Two pairs sharing an entry; an `if` on the shadow in a lane; a plan whose copy 3 names another
//! entry; a shadow-on march compared with another occupant's shadow-off march.

use std::collections::BTreeSet;
use std::path::Path;

use engine::contract::sim_config::{SimConfig, Window};
use engine::field::latent;
use engine::first_slice::{uniforms, Quad};
use engine::flat_grid::{plan, survey_uniforms, FlatGrid, Slots, Step};
use engine::variants::{Selection, SurveyOccupant, SurveyVariant};
use kernel::chart::Latent;
use kernel::driver::advance::Advance;
use kernel::driver::benettin::BenettinParams;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::stage::survey::{load_state, read_record, record_words, state_words};
use kernel::stage::survey_variants::{ftle_lane, shadow_words, variant_lane, FtleUniforms};
use validation::negative_control;

fn kernel_source() -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/survey_variants.rs");
    std::fs::read_to_string(p).expect("the kernel's survey variants")
}

fn check_entries(entries: &[&str], source: &str) {
    let distinct: BTreeSet<&&str> = entries.iter().collect();
    assert_eq!(
        distinct.len(),
        9,
        "two variants share an entry: {entries:?}"
    );
    for e in entries.iter().filter(|e| e.contains("_variants_")) {
        let f = e.trim_start_matches("stage_survey_variants_");
        assert!(
            source.contains(&format!("{f},")) || source.contains(&format!(", {f};")),
            "the kernel names no entry {f}"
        );
    }
}

/// Naga writes a name ending in a digit with a `_` after it, so no pipeline would find the entry under the name the
/// kernel's source gives it.
fn check_names(entries: &[&str]) {
    for e in entries {
        assert!(
            !e.ends_with(|c: char| c.is_ascii_digit()),
            "the entry {e} ends in a digit, which naga renames"
        );
    }
}

#[test]
fn occupant_ftle_baked_names() {
    let all = SurveyVariant::all();
    let entries: Vec<&str> = all.iter().map(|v| v.entry()).collect();
    check_names(&entries);
}

negative_control!(
    occupant_ftle_baked_names,
    "an entry named for the rk4 occupant with no letter after it",
    expected = "ends in a digit",
    check_names(&["stage_survey_variants_survey_rk4"])
);

#[test]
fn occupant_ftle_baked() {
    let all = SurveyVariant::all();
    let entries: Vec<&str> = all.iter().map(|v| v.entry()).collect();
    check_entries(&entries, &kernel_source());
    assert!(SurveyVariant::new(SurveyOccupant::Heggie, true).is_err());
}

negative_control!(
    occupant_ftle_baked,
    "two variants sharing an entry",
    expected = "two variants share an entry",
    {
        let mut entries: Vec<&str> = SurveyVariant::all().iter().map(|v| v.entry()).collect();
        entries[3] = entries[2];
        check_entries(&entries, &kernel_source());
    }
);

/// The conditions of every `if` in `source`.
fn conditions(source: &str) -> Vec<String> {
    source
        .split("if ")
        .skip(1)
        .map(|rest| rest.split('{').next().unwrap_or("").to_owned())
        .collect()
}

fn check_no_branch(source: &str) {
    for c in conditions(source) {
        let c = c.to_lowercase();
        assert!(
            !c.contains("ftle") && !c.contains("occupant") && !c.contains("variant"),
            "a lane branches on the variant: if {c}"
        );
    }
    assert_eq!(
        std::mem::size_of::<kernel::stage::survey::SurveyUniforms>(),
        32,
        "the per-dispatch uniform grew a field"
    );
}

#[test]
fn occupant_ftle_baked_no_branch() {
    check_no_branch(&kernel_source());
}

negative_control!(
    occupant_ftle_baked_no_branch,
    "a lane that branches on the shadow",
    expected = "a lane branches on the variant",
    {
        let mut s = kernel_source();
        s.push_str("\nfn f() { if u.ftle_on() { x(); } }\n");
        check_no_branch(&s);
    }
);

fn survey_steps(steps: &[Step]) -> Vec<u32> {
    steps
        .iter()
        .filter_map(|s| match s {
            Step::Survey { copy_index, .. } => Some(*copy_index),
            Step::Resolve { .. } => None,
        })
        .collect()
}

/// Every survey step's entry, given the entry of copy `k` by `entry_of`.
fn entries_of(steps: &[Step], entry_of: impl Fn(u32) -> &'static str) -> BTreeSet<&'static str> {
    survey_steps(steps).into_iter().map(entry_of).collect()
}

fn check_e(entry_of: impl Fn(u32) -> &'static str) {
    for e in [0, 3] {
        assert_eq!(
            survey_steps(&plan(16, e)),
            (0..=e).collect::<Vec<_>>(),
            "the plan's copies differ by more than copy_index"
        );
        assert_eq!(
            entries_of(&plan(16, e), &entry_of).len(),
            1,
            "the copies dispatch more than one entry"
        );
    }
}

#[test]
fn occupant_ftle_baked_e() {
    let sel = Selection {
        occupant: SurveyOccupant::Yoshida4,
        ftle: true,
        copies: 3,
    };
    let v = sel.variant().expect("compiled");
    assert_eq!(
        v,
        Selection { copies: 0, ..sel }.variant().expect("compiled")
    );
    check_e(|_| v.entry());
}

negative_control!(
    occupant_ftle_baked_e,
    "a copy that dispatches another entry",
    expected = "the copies dispatch more than one entry",
    check_e(|k| if k == 3 {
        "stage_survey_variants_survey_kdk"
    } else {
        "stage_survey_variants_survey_rk4"
    })
);

/// Quad 0 of the depth-1 grid over the latent plane the survey's tests sample, at a horizon of 1.
fn records() -> (Slots, engine::first_slice::MarchKey) {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 1.0;
        q
    };
    let quad = Quad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let sim = SimConfig {
        horizon: engine::contract::sim_config::Horizon { t: 1.0 },
        ..quad.sim_key()
    };
    let key = uniforms(1.0).expect("the march key");
    let g = FlatGrid::new(0);
    let s = g
        .latent_records(
            &latent(&sim),
            Window::SQUARE,
            &sim,
            key.radius,
            key.loop_values.horizon_steps,
        )
        .expect("records");
    (s, key)
}

fn marches<A: Advance>(
    slots: &Slots,
    key: &engine::first_slice::MarchKey,
) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
    let n = slots.len();
    let u = survey_uniforms(key, n as u32, 0);
    let f = FtleUniforms::new(BenettinParams {
        delta_0: 1e-5,
        n_renorm: 10,
    });
    let (mut off, mut on) = (slots.states.clone(), slots.states.clone());
    let mut shadows = vec![0u32; n * shadow_words()];
    for i in 0..n as u32 {
        variant_lane::<A>(i, &u, &key.loop_values.thresholds, &slots.records, &mut off);
        ftle_lane::<A>(
            i,
            &u,
            &key.loop_values.thresholds,
            &f,
            &slots.records,
            &mut on,
            &mut shadows,
        );
    }
    (off, on, shadows)
}

/// The `S` word, the shadow's sum on the shadow-on slot.
const S_WORD: usize = 12;

fn check_same_sample(off: &[u32], on: &[u32], n: usize) {
    for i in 0..n {
        let at = i * state_words();
        for w in 0..state_words() {
            if w != S_WORD {
                assert_eq!(
                    off[at + w],
                    on[at + w],
                    "sample {i} word {w}: the shadow changed the sample"
                );
            }
        }
    }
}

#[test]
fn occupant_ftle_baked_same_sample() {
    let (slots, key) = records();
    let n = slots.len();
    assert!(n > 0 && record_words() > 0);
    macro_rules! each {
        ($($a:ty),*) => {$({
            let (off, on, shadows) = marches::<$a>(&slots, &key);
            check_same_sample(&off, &on, n);
            let marched = (0..n).filter(|&i| load_state(&on, i * state_words()) != load_state(&slots.states, i * state_words())).count();
            assert!(marched > 0, "no sample was marched");
            assert!(shadows.iter().any(|&w| w != 0), "no shadow was written");
        })*};
    }
    each!(Kdk, Yoshida4, Yoshida6, Rk4);
}

/// The records stopped at macro-step 3, short of the horizon: the shadow-on march labels them as the plain survey does.
fn stopped_short(slots: &Slots) -> Slots {
    let mut s = slots.clone();
    for i in 0..s.len() {
        s.records[(i + 1) * record_words() - 1] = 3;
    }
    s
}

#[test]
fn occupant_ftle_baked_stopped_short() {
    let (slots, key) = records();
    let slots = stopped_short(&slots);
    let (off, on, _) = marches::<Yoshida4>(&slots, &key);
    check_same_sample(&off, &on, slots.len());
    check_running(&on, slots.len());
}

fn check_running(on: &[u32], n: usize) {
    let running = (0..n)
        .filter(|&i| {
            kernel::payload::sd_state(load_state(on, i * state_words()).packed_a)
                == kernel::payload::STATE_RUNNING
        })
        .count();
    assert!(running > 0, "no sample stopped short is labelled running");
}

negative_control!(
    occupant_ftle_baked_stopped_short,
    "a march run to the horizon, labelled bounded",
    expected = "no sample stopped short is labelled running",
    {
        let (slots, key) = records();
        let (_, on, _) = marches::<Yoshida4>(&slots, &key);
        check_running(&on, slots.len());
    }
);

negative_control!(
    occupant_ftle_baked_same_sample,
    "the shadow-on march compared with another occupant's",
    expected = "the shadow changed the sample",
    {
        let (slots, key) = records();
        let (off, _, _) = marches::<Kdk>(&slots, &key);
        let (_, on, _) = marches::<Rk4>(&slots, &key);
        check_same_sample(&off, &on, slots.len());
    }
);

#[allow(dead_code)]
fn unused() {
    let _ = read_record;
}
