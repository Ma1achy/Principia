//! The flat grid's CPU-side guards (`engine::flat_grid`, `kernel::stage::survey`): the dispatch's shape read off the
//! kernel's WGSL, the `total_substeps` bound asserted at dispatch, the finished gate, the slot's word layout, the word
//! buffer's separability on the CPU arm, and the owned march the GPU runs against the borrowed one the host runs. The
//! GPU's arms are `tests/flat_grid_gpu.rs`.
//!
//! `dispatch_shape` reads `target/spirv/survey.wgsl`, which `cargo xtask build-kernel` writes; it opens no device.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use engine::dispatch::validate::DispatchError;
use engine::field::FieldError;
use engine::first_slice::{uniforms, MarchKey};
use engine::flat_grid::{
    check_workgroups, plan, survey_uniforms, FlatGrid, Step, QUAD_SIDE, QUAD_TEXELS, RESOLVE_ENTRY,
    SURVEY_ENTRY, SURVEY_WORD_ENTRY,
};
use kernel::decode::Ic;
use kernel::detect::label::Fired;
use kernel::driver::advance::{Cadence, Lent};
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::carried::Carried;
use kernel::driver::failure::sim_failed;
use kernel::driver::wrapper::{
    integrate_carrying_for, integrate_owned_for, integrate_word_to, monitored,
};
use kernel::occupant::{Geom, State};
use kernel::payload::{
    pack_times, sd_is_failed, sd_is_finished, sd_is_resolved_outcome, sd_is_running, set_state,
    FreeGroupWord, SimStateBase, STATE_BOUNDED, STATE_ESCAPE,
};
use kernel::stage::survey::{
    fresh, load_state, march, march_word, record_words, state_words, store_state, survey_lane,
    OneWord, SurveyOccupant, SurveyUniforms,
};
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A short march's key: `T = 1`, every other value the default's.
fn key() -> MarchKey {
    uniforms(1.0).unwrap_or_else(|e| panic!("{e}"))
}

/// A bound three-body start: the figure-eight, narrowed once.
fn figure_eight() -> Ic<f32> {
    engine::first_slice::narrow(&validation::drift::figure_eight().ic)
}

// ── dispatch_shape ─────────────────────────────────────────────────────────────────────────────────────────────

/// What the dispatch-shape checks read of one entry: its workgroup size, whether it uses workgroup memory, and the
/// writable storage bindings it uses.
struct Shape {
    workgroup_size: [u32; 3],
    workgroup_memory: bool,
    writes: Vec<u32>,
}

/// The shape of `entry` in `wgsl`, read with naga.
fn shape(wgsl: &str, entry: &str) -> Shape {
    let module = naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| panic!("{e}"));
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{e:?}"));
    let index = module
        .entry_points
        .iter()
        .position(|ep| ep.name == entry)
        .unwrap_or_else(|| panic!("no entry point `{entry}`"));
    let ep = &info.get_entry_point(index);
    let mut workgroup_memory = false;
    let mut writes = Vec::new();
    for (handle, var) in module.global_variables.iter() {
        if ep[handle].is_empty() {
            continue;
        }
        match var.space {
            naga::AddressSpace::WorkGroup => workgroup_memory = true,
            naga::AddressSpace::Storage { access }
                if access.contains(naga::StorageAccess::STORE) =>
            {
                writes.push(var.binding.as_ref().map_or(u32::MAX, |b| b.binding));
            }
            _ => {}
        }
    }
    writes.sort_unstable();
    Shape {
        workgroup_size: module.entry_points[index].workgroup_size,
        workgroup_memory,
        writes,
    }
}

/// The checks: the survey entries and the resolve pass at `N²` lanes with no workgroup
/// memory, so shared memory is independent of `E`; the survey entries write the slots (binding 3) and the words
/// (binding 4) and nothing else, the resolve pass the reductions alone (binding 1); a frame's plan for `E` copies is
/// `E + 1` survey dispatches, one per `copy_index`, of one workgroup per quad, so one texel per lane, then the resolve
/// pass, last, once.
fn check_shape(wgsl: &str, frame: impl Fn(u32, u32) -> Vec<Step>) {
    for (entry, writes) in [
        (SURVEY_ENTRY, vec![3]),
        (SURVEY_WORD_ENTRY, vec![3, 4]),
        (RESOLVE_ENTRY, vec![1]),
    ] {
        let s = shape(wgsl, entry);
        assert_eq!(
            s.workgroup_size,
            [QUAD_TEXELS, 1, 1],
            "dispatch shape: `{entry}`'s lanes"
        );
        assert!(
            !s.workgroup_memory,
            "dispatch shape: `{entry}` uses workgroup memory"
        );
        assert_eq!(
            s.writes, writes,
            "dispatch shape: `{entry}` writes other bindings"
        );
    }
    for (quads, copies) in [(1, 0), (4, 0), (4, 1), (16, 3), (65, 2)] {
        let steps = frame(quads, copies);
        let surveys: Vec<(u32, u32)> = steps
            .iter()
            .filter_map(|s| match *s {
                Step::Survey {
                    copy_index,
                    workgroups,
                } => Some((copy_index, workgroups)),
                Step::Resolve { .. } => None,
            })
            .collect();
        let want: Vec<(u32, u32)> = (0..=copies).map(|k| (k, quads)).collect();
        assert_eq!(
            surveys, want,
            "dispatch shape: the copies' dispatches at E = {copies}"
        );
        assert_eq!(
            steps.last(),
            Some(&Step::Resolve {
                workgroups: quads.div_ceil(QUAD_TEXELS)
            }),
            "dispatch shape: the resolve pass is not last"
        );
        assert_eq!(
            steps.len(),
            copies as usize + 2,
            "dispatch shape: more than one resolve pass"
        );
    }
}

fn survey_wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/survey.wgsl"))
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

#[test]
fn dispatch_shape() {
    assert_eq!(QUAD_SIDE * QUAD_SIDE, QUAD_TEXELS);
    check_shape(&survey_wgsl(), plan);
}

negative_control!(
    dispatch_shape,
    "a plan that resolves before the last copy is dispatched",
    expected = "dispatch shape",
    check_shape(&survey_wgsl(), |quads, copies| {
        let mut steps = plan(quads, copies);
        let resolve = steps.pop().expect("a resolve pass");
        steps.insert(0, resolve);
        steps
    })
);

negative_control!(
    dispatch_shape_workgroup_memory,
    "a survey entry that keeps an accumulator in workgroup memory",
    expected = "dispatch shape",
    {
        let wgsl = survey_wgsl();
        let at = wgsl
            .find("fn stage_survey_survey(")
            .unwrap_or_else(|| panic!("no survey entry"));
        let body = wgsl[at..].find('{').expect("a body") + at + 1;
        let mut seeded = String::from("var<workgroup> acc: array<u32, 64>;\n");
        seeded.push_str(&wgsl[..body]);
        seeded.push_str("\n    acc[0] = 1u;\n");
        seeded.push_str(&wgsl[body..]);
        check_shape(&seeded, plan);
    }
);

// ── the workgroup limit ───────────────────────────────────────────────────────────────────────────────────────

/// A frame of `quads` quads against wgpu's default per-dimension limit, 65535: accepted up to it, refused past it.
/// `limit` is the limit the check is handed, the default's for the check itself.
fn check_limit(limit: u32) {
    let default = wgpu::Limits::default().max_compute_workgroups_per_dimension;
    assert_eq!(default, 65535);
    assert!(
        check_workgroups(&plan(default, 2), limit).is_ok(),
        "workgroups: a frame at the limit refused"
    );
    let err = check_workgroups(&plan(default + 1, 2), limit)
        .expect_err("workgroups: a frame past the limit was not refused");
    assert!(err.0.contains("dispatch refused"), "{err}");
}

#[test]
fn survey_workgroups_within_the_device_limit() {
    check_limit(wgpu::Limits::default().max_compute_workgroups_per_dimension);
}

negative_control!(
    survey_workgroups_within_the_device_limit,
    "the check handed no limit",
    expected = "workgroups: a frame past the limit was not refused",
    check_limit(u32::MAX)
);

// ── horizon_substep_bound ─────────────────────────────────────────────────────────────────────────────────────

/// A key at `horizon_steps` and `N_max`, every other value the short march's.
fn key_at(horizon_steps: u32, n_max: u32) -> MarchKey {
    let mut k = key();
    k.loop_values.horizon_steps = horizon_steps;
    k.loop_values.n_max = n_max;
    k
}

/// Panics unless `build` returns an error, not a panic, for a key past the bound and a value for one on it:
/// `horizon_steps × N_max` of `2³² − 1` exactly (65535 × 65537) is held, one more macro-step's worth is refused as
/// the total-substeps refusal, with the numbers it was asked at.
fn check_bound(build: fn(&MarchKey, u32, u32) -> Result<SurveyUniforms, FieldError>) {
    assert!(
        build(&key_at(65_535, 65_537), 64, 0).is_ok(),
        "the bound: 65535 × 65537 is on it and was refused"
    );
    let past = std::panic::catch_unwind(|| build(&key_at(65_535, 65_538), 64, 0))
        .expect("the bound: a key past it panicked instead of returning an error");
    assert_eq!(
        past.err(),
        Some(FieldError::Dispatch(DispatchError::TotalSubsteps {
            horizon_steps: 65_535,
            n_max: 65_538,
        })),
        "the bound: 65535 × 65538 was not refused at dispatch"
    );
}

#[test]
fn horizon_substep_bound() {
    check_bound(survey_uniforms);
}

negative_control!(
    horizon_substep_bound,
    "a dispatch with no check on the bound",
    expected = "was not refused",
    check_bound(|k, samples, copy| Ok(SurveyUniforms::new(
        &k.loop_values,
        k.radius,
        k.stop_on_escape,
        samples,
        copy
    )))
);

// ── finished_gate ─────────────────────────────────────────────────────────────────────────────────────────────

/// The predicates' truth table over codes 0–7 (payload §2, §6): resolved for 0–2, running for 3, failed for 4–7 (the
/// reserved 6 and 7 among them), finished for all but 3.
fn check_predicates(finished: fn(u32) -> bool) {
    for code in 0..8 {
        let w = set_state(0, code);
        assert_eq!(
            sd_is_resolved_outcome(w),
            code <= 2,
            "the gate: resolved at {code}"
        );
        assert_eq!(sd_is_running(w), code == 3, "the gate: running at {code}");
        assert_eq!(sd_is_failed(w), code >= 4, "the gate: failed at {code}");
        assert_eq!(finished(w), code != 3, "the gate: finished at {code}");
    }
}

/// One sample's lane over a slot holding `slot`, from the figure-eight's record: the slot's words after it.
fn lane_over(slot: &SimStateBase) -> (Vec<u32>, Vec<u32>) {
    let u = survey_uniforms(&key(), 1, 0).expect("the survey uniform");
    let mut records = vec![0; record_words()];
    kernel::stage::decode::write_ic_at(&mut records, 0, &figure_eight());
    records[record_words() - 1] = u.key.y;
    let mut states = vec![0; state_words()];
    store_state(&mut states, 0, slot);
    let before = states.clone();
    survey_lane(0, &u, &key().loop_values.thresholds, &records, &mut states);
    (before, states)
}

/// A `sim_failed` slot is not marched: every word as it was. A fresh one is, so the lane writes slots at all.
fn check_gate(slot: SimStateBase) {
    let (before, after) = lane_over(&slot);
    assert_eq!(after, before, "the gate: a finished slot was re-dispatched");
}

#[test]
fn finished_gate() {
    check_predicates(sd_is_finished);
    check_gate(sim_failed(fresh(), 1));
    let (before, after) = lane_over(&fresh());
    assert_ne!(after, before, "a fresh slot was not marched");
}

negative_control!(
    finished_gate,
    "a running slot, which the gate lets through, checked as if finished",
    expected = "the gate: a finished slot was re-dispatched",
    check_gate(fresh())
);

negative_control!(
    finished_gate_predicates,
    "a gate that reads only the resolved outcomes as finished",
    expected = "the gate: finished at",
    check_predicates(sd_is_resolved_outcome)
);

/// A stored slot with `state` and `t_end_step`, every other word a fresh slot's.
fn stored_at(state: u32, t_end_step: u32) -> SimStateBase {
    let f = fresh();
    SimStateBase {
        packed_a: set_state(f.packed_a, state),
        times: pack_times(t_end_step, 0),
        ..f
    }
}

/// The lane's gate, `terminal::finished` as the lane reads it from its uniforms, on four stored slots: `bounded` at
/// the horizon is kept; `bounded` short of it is marched on; `escape` short of it is kept with the stop option on and
/// marched on with it off. `wire` changes the uniforms the lane reads after they are built, the identity for the
/// check itself.
fn check_gate_lane(wire: fn(&mut SurveyUniforms)) {
    let k = key();
    let horizon = k.loop_values.horizon_steps;
    let cases = [
        ("bounded at the horizon", STATE_BOUNDED, horizon, true, true),
        (
            "bounded short of the horizon",
            STATE_BOUNDED,
            horizon / 2,
            true,
            false,
        ),
        (
            "escape short, stop on",
            STATE_ESCAPE,
            horizon / 2,
            true,
            true,
        ),
        (
            "escape short, stop off",
            STATE_ESCAPE,
            horizon / 2,
            false,
            false,
        ),
    ];
    for (name, state, t_end, stop, kept) in cases {
        let mut u = SurveyUniforms::new(&k.loop_values, k.radius, stop, 1, 0);
        wire(&mut u);
        let mut records = vec![0; record_words()];
        kernel::stage::decode::write_ic_at(&mut records, 0, &figure_eight());
        records[record_words() - 1] = horizon;
        let mut states = vec![0; state_words()];
        store_state(&mut states, 0, &stored_at(state, t_end));
        let before = states.clone();
        survey_lane(0, &u, &k.loop_values.thresholds, &records, &mut states);
        assert_eq!(
            states == before,
            kept,
            "the gate: {name} was {}",
            if kept { "marched on" } else { "kept" }
        );
    }
}

#[test]
fn finished_gate_lane() {
    check_gate_lane(|_| {});
}

negative_control!(
    finished_gate_lane,
    "the lane reading a horizon one step on from the key's",
    expected = "the gate: bounded at the horizon was marched on",
    check_gate_lane(|u| u.key.y += 1)
);

negative_control!(
    finished_gate_lane_stop,
    "the lane reading the stop option inverted",
    expected = "the gate: escape short, stop on was marched on",
    check_gate_lane(|u| u.key.w = u32::from(u.key.w == 0))
);

// ── the slot's words ──────────────────────────────────────────────────────────────────────────────────────────

/// A `SimStateBase` whose every member differs from the others.
fn distinct() -> SimStateBase {
    let mut words = [0u32; 32];
    for (i, w) in words.iter_mut().enumerate() {
        *w = 0x3f80_0000 + i as u32 * 0x1_0001;
    }
    // SAFETY: `SimStateBase` is 128 B of f32, u32 and u16 members, any bit pattern a value of each.
    unsafe { std::mem::transmute::<[u32; 32], SimStateBase>(words) }
}

/// The words `store_state` writes are the host struct's bytes, member for member, and `load_state` reads them back.
fn check_words(at: usize) {
    let s = distinct();
    let mut out = vec![0; state_words() + 1];
    store_state(&mut out, 0, &s);
    // SAFETY: as in `distinct`.
    let bytes = unsafe { std::mem::transmute::<SimStateBase, [u32; 32]>(s) };
    assert_eq!(
        &out[at..at + 32],
        &bytes[..],
        "the slot's words: not the struct's layout"
    );
    assert_eq!(load_state(&out, at), s, "the slot's words: not read back");
}

#[test]
fn survey_slot_words_are_the_layout() {
    check_words(0);
}

negative_control!(
    survey_slot_words_are_the_layout,
    "a slot read one word along",
    expected = "the slot's words",
    check_words(1)
);

// ── word_buffer_separable, the CPU arm ────────────────────────────────────────────────────────────────────────

/// The march with its word and without: every `SimState` word the same but `packed_a`'s `last_symbol`, which mirrors
/// the word; and the word non-empty, the figure-eight crossing its cuts.
fn check_separable(compare_last_symbol: bool) {
    let k = key();
    let u = survey_uniforms(&k, 1, 0).expect("the survey uniform");
    let ic = figure_eight();
    let plain = march(&ic, u.key.y, &u, &k.loop_values.thresholds);
    let mut word = OneWord {
        word: kernel::payload::fgw_pack([0; 4], 0),
    };
    let with = march_word(&ic, u.key.y, &u, &k.loop_values.thresholds, &mut word);
    let mask = |s: &SimStateBase| {
        if compare_last_symbol {
            *s
        } else {
            SimStateBase {
                packed_a: kernel::payload::set_last_symbol(s.packed_a, 0),
                ..*s
            }
        }
    };
    assert_eq!(mask(&with), mask(&plain), "the word changed the SimState");
    assert_ne!(
        word.word,
        kernel::payload::fgw_pack([0; 4], 0),
        "the figure-eight wrote no word"
    );
}

#[test]
fn word_buffer_separable_cpu() {
    check_separable(false);
}

negative_control!(
    word_buffer_separable_cpu,
    "the comparison taking in `last_symbol`, which the word writes",
    expected = "the word changed the SimState",
    check_separable(true)
);

// ── the owned march ───────────────────────────────────────────────────────────────────────────────────────────

/// Records over several outcomes: the figure-eight, and its momenta scaled down (a close approach) and up (an escape).
fn records() -> Vec<Ic<f32>> {
    let f = figure_eight();
    [1.0f32, 0.5, 0.8, 1.6]
        .iter()
        .map(|&s| Ic {
            p: f.p.map(|b| b.map(|x| x * s)),
            ..f
        })
        .collect()
}

/// A `SimStateBase`'s words, so NaN-free equality is not assumed.
fn words_of(s: &SimStateBase) -> [u32; 32] {
    // SAFETY: as in `distinct`.
    unsafe { std::mem::transmute::<SimStateBase, [u32; 32]>(*s) }
}

/// The GPU's path (the cadence and the word owned, `survey::march` and `march_word`) and the host's (a caller's `&mut`
/// cadence and word buffer, wrapped in `Lent`) give the same `SimState`, word for word, and the same word, on every
/// record; the owned arm marched to `k_stop - short`.
fn check_owned(short: u32) {
    let k = key();
    let u = survey_uniforms(&k, 1, 0).expect("the survey uniform");
    let th = &k.loop_values.thresholds;
    let loop_values = u.loop_values(th);
    let k_stop = u.key.y;
    for (n, ic) in records().iter().enumerate() {
        let cadence = || {
            WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, u.radius())
                .stopping_on_escape(u.stop_on_escape())
        };
        let owned = march(ic, k_stop - short, &u, th);
        let mut lent = cadence();
        let mut carried = Carried::unregistered();
        let out = integrate_carrying_for::<SurveyOccupant, f32, _>(
            ic,
            &loop_values,
            &mut lent,
            &mut carried,
            k_stop,
        );
        let borrowed = monitored(out, &lent);
        assert_eq!(
            words_of(&owned),
            words_of(&borrowed),
            "the owned march differs from the borrowed one at record {n}"
        );

        let mut word = OneWord {
            word: kernel::payload::fgw_pack([0; 4], 0),
        };
        let owned = march_word(ic, k_stop - short, &u, th, &mut word);
        let mut buffer = [FreeGroupWord {
            free_group_word: kernel::payload::fgw_pack([0; 4], 0),
        }];
        let mut lent = cadence();
        let borrowed = integrate_word_to::<SurveyOccupant, f32, _, _>(
            ic,
            &loop_values,
            &mut lent,
            0,
            &mut buffer[..],
            k_stop,
        );
        assert_eq!(
            words_of(&owned),
            words_of(&borrowed),
            "the owned march differs from the borrowed one with its word at record {n}"
        );
        assert_eq!(
            word.word, buffer[0].free_group_word,
            "the owned march differs from the borrowed one in the word at record {n}"
        );
    }
}

#[test]
fn owned_march_is_the_borrowed_march() {
    check_owned(0);
}

negative_control!(
    owned_march_is_the_borrowed_march,
    "the owned arm stopped one macro-step short",
    expected = "the owned march differs",
    check_owned(1)
);

/// The cadence methods, in the order [`drive`] calls them.
const METHODS: [&str; 13] = [
    "after_step",
    "done",
    "sample",
    "signals",
    "regularised_drift",
    "bucket_d2",
    "clock",
    "resume",
    "escape_final",
    "latched",
    "non_finite",
    "failure",
    "finish",
];

/// A cadence that counts each call of each method, every one overridden.
#[derive(Default)]
struct Counting {
    calls: [Cell<u32>; 13],
}

impl Counting {
    fn hit(&self, method: usize) {
        self.calls[method].set(self.calls[method].get() + 1);
    }

    fn counts(&self) -> [u32; 13] {
        std::array::from_fn(|i| self.calls[i].get())
    }
}

impl Cadence<f32> for Counting {
    fn after_step(&mut self, _: &mut State<f32>, _: &mut Geom<f32>) {
        self.hit(0);
    }
    fn done(&self) -> bool {
        self.hit(1);
        false
    }
    fn sample(&mut self, _: &State<f32>, _: u32, _: f32) {
        self.hit(2);
    }
    fn signals(&mut self, _: bool, _: bool) {
        self.hit(3);
    }
    fn regularised_drift(&mut self, _: f32) {
        self.hit(4);
    }
    fn bucket_d2(&self, _: &[[f32; 2]; 3]) -> f32 {
        self.hit(5);
        1.0
    }
    fn clock(&mut self, _: u32) {
        self.hit(6);
    }
    fn resume(&mut self, _: &SimStateBase) {
        self.hit(7);
    }
    fn escape_final(&self) -> bool {
        self.hit(8);
        false
    }
    fn latched(&mut self) {
        self.hit(9);
    }
    fn non_finite(&mut self, _: u32) {
        self.hit(10);
    }
    fn failure(&self) -> Fired {
        self.hit(11);
        Fired::none()
    }
    fn finish(&self, out: SimStateBase) -> SimStateBase {
        self.hit(12);
        out
    }
}

/// Every cadence method called once on `c`.
fn drive<C: Cadence<f32>>(c: &mut C) {
    let ic = figure_eight();
    let mut state = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let mut geom = Geom::new(&ic.m, &ic.r);
    c.after_step(&mut state, &mut geom);
    c.done();
    c.sample(&state, 1, 0.5);
    c.signals(true, false);
    c.regularised_drift(0.0);
    c.bucket_d2(&ic.r);
    c.clock(1);
    c.resume(&fresh());
    c.escape_final();
    c.latched();
    c.non_finite(1);
    c.failure();
    c.finish(fresh());
}

/// A cadence wrapped in `Lent` sees every call made on the wrapper, each method its own; and a march over a borrowed
/// counting cadence makes the calls a march over the owned one makes. `wrap` drives the wrapper.
fn check_forwarding(wrap: fn(&mut Counting)) {
    let mut counting = Counting::default();
    wrap(&mut counting);
    for (name, n) in METHODS.iter().zip(counting.counts()) {
        assert_eq!(n, 1, "not forwarded: {name}");
    }

    let k = key();
    let u = survey_uniforms(&k, 1, 0).expect("the survey uniform");
    let loop_values = u.loop_values(&k.loop_values.thresholds);
    let ic = figure_eight();
    let mut borrowed = Counting::default();
    let mut carried = Carried::unregistered();
    let by_lent = integrate_carrying_for::<SurveyOccupant, f32, _>(
        &ic,
        &loop_values,
        &mut borrowed,
        &mut carried,
        u.key.y,
    );
    let (by_value, owned) = integrate_owned_for::<SurveyOccupant, f32, _>(
        &ic,
        &loop_values,
        Counting::default(),
        &mut carried,
        u.key.y,
    );
    assert_eq!(
        borrowed.counts(),
        owned.counts(),
        "not forwarded: the borrowed march's calls"
    );
    assert_eq!(words_of(&by_lent), words_of(&by_value));
    assert!(owned.counts()[0] > 0, "the march made no step");
}

#[test]
fn lent_forwards_every_cadence_method() {
    check_forwarding(|c| drive(&mut Lent(c)));
}

/// A forwarder that leaves `escape_final` to the trait's default, as a missed forward would.
#[cfg(feature = "controls")]
struct Partial<'a>(&'a mut Counting);

#[cfg(feature = "controls")]
impl Cadence<f32> for Partial<'_> {
    fn after_step(&mut self, s: &mut State<f32>, g: &mut Geom<f32>) {
        self.0.after_step(s, g);
    }
    fn done(&self) -> bool {
        self.0.done()
    }
    fn sample(&mut self, s: &State<f32>, i: u32, q: f32) {
        self.0.sample(s, i, q);
    }
    fn signals(&mut self, f: bool, c: bool) {
        self.0.signals(f, c);
    }
    fn regularised_drift(&mut self, d: f32) {
        self.0.regularised_drift(d);
    }
    fn bucket_d2(&self, r: &[[f32; 2]; 3]) -> f32 {
        self.0.bucket_d2(r)
    }
    fn clock(&mut self, c: u32) {
        self.0.clock(c);
    }
    fn resume(&mut self, s: &SimStateBase) {
        self.0.resume(s);
    }
    fn latched(&mut self) {
        self.0.latched();
    }
    fn non_finite(&mut self, d: u32) {
        self.0.non_finite(d);
    }
    fn failure(&self) -> Fired {
        self.0.failure()
    }
    fn finish(&self, out: SimStateBase) -> SimStateBase {
        self.0.finish(out)
    }
}

negative_control!(
    lent_forwards_every_cadence_method,
    "a forwarder that misses `escape_final`",
    expected = "not forwarded: escape_final",
    check_forwarding(|c| drive(&mut Partial(c)))
);

// ── the grid ──────────────────────────────────────────────────────────────────────────────────────────────────

/// Each texel of the window is one sample's, in its quad, and `sample_of` inverts `texel`; sample `i` read as the
/// texel of sample `i + shift`, 0 for the check itself.
fn check_cover(shift: usize) {
    for depth in 0..4 {
        let g = FlatGrid::new(depth);
        let w = g.width();
        let mut seen = vec![false; w * w];
        for i in 0..g.samples() {
            let [x, y] = g.texel((i + shift) % g.samples());
            assert!(!seen[y * w + x], "texel ({x}, {y}) twice at depth {depth}");
            seen[y * w + x] = true;
            assert_eq!(g.sample_of(x, y), i, "texel and sample disagree");
            let q = g.quads[i / QUAD_TEXELS as usize];
            let [s, t] = g.point(i);
            assert!(
                (s - q.c[0]).abs() < q.h && (t - q.c[1]).abs() < q.h,
                "sample {i} outside its quad"
            );
        }
        assert!(seen.iter().all(|&b| b));
    }
}

#[test]
fn flat_grid_texels_cover_the_window_once() {
    check_cover(0);
}

negative_control!(
    flat_grid_texels_cover_the_window_once,
    "each sample read as the next one's texel",
    expected = "texel and sample disagree",
    check_cover(1)
);
