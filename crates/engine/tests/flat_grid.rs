//! The flat grid's CPU-side guards (`engine::flat_grid`, `kernel::stage::survey`): the dispatch's shape read off the
//! kernel's WGSL, the tile's workgroup limit, the `total_substeps` bound asserted at dispatch, the settled gate, the
//! slot's word layout, the word buffer's separability on the CPU arm, the chunked march against the whole one for
//! every pair, and the live-slot list's passes. The GPU's arms are `tests/flat_grid_gpu.rs` and
//! `tests/chunked_march_gpu.rs`.
//!
//! `dispatch_shape` reads `target/spirv/survey.wgsl`, which `cargo xtask build-kernel` writes; it opens no device.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use engine::dispatch::validate::DispatchError;
use engine::field::FieldError;
use engine::first_slice::{uniforms, MarchKey};
use engine::flat_grid::{
    check_tile, survey_uniforms, FlatGrid, COUNT_ENTRY, QUAD_SIDE, QUAD_TEXELS, RESOLVE_ENTRY,
    SCAN_ENTRY, SCATTER_ENTRY, SURVEY_ENTRY,
};
use kernel::decode::Ic;
use kernel::detect::label::Fired;
use kernel::driver::advance::{Cadence, Lent};
use kernel::driver::carried::Carried;
use kernel::driver::failure::sim_failed;
#[cfg(feature = "controls")]
use kernel::driver::march::LoopUniforms;
use kernel::driver::wrapper::{integrate_carrying_for, integrate_owned_for};
use kernel::occupant::{Geom, State};
use kernel::payload::{
    pack_times, sd_is_failed, sd_is_finished, sd_is_resolved_outcome, sd_is_running, set_state,
    SimStateBase, STATE_BOUNDED, STATE_ESCAPE,
};
use kernel::stage::survey::{
    fresh, load_state, march_chunk, mark_words, pair_lane, record_words, state_words, store_state,
    OneWord, SlotMark, SurveyOccupant, SurveyUniforms,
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

/// The checks: the default pair's march, the list's three passes and the resolve pass at 64 lanes with no workgroup
/// memory, so shared memory is independent of the tile; the march writes the slots, the marks and the words
/// (bindings 3–5) and nothing else, the count pass the block counts (4), the scan the offsets and the list (1, 2), the
/// scatter the list (5), the resolve pass the reductions alone (1).
fn check_shape(wgsl: &str) {
    for (entry, writes) in [
        (SURVEY_ENTRY, vec![3, 4, 5]),
        (COUNT_ENTRY, vec![4]),
        (SCAN_ENTRY, vec![1, 2]),
        (SCATTER_ENTRY, vec![5]),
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
}

fn survey_wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/survey.wgsl"))
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

#[test]
fn dispatch_shape() {
    assert_eq!(QUAD_SIDE * QUAD_SIDE, QUAD_TEXELS);
    check_shape(&survey_wgsl());
}

/// `wgsl` with a workgroup accumulator declared and written in the body of `entry`.
#[cfg(feature = "controls")]
fn with_accumulator(wgsl: &str, entry: &str) -> String {
    let at = wgsl
        .find(&format!("fn {entry}("))
        .unwrap_or_else(|| panic!("no entry `{entry}`"));
    let body = wgsl[at..].find('{').expect("a body") + at + 1;
    let mut seeded = String::from("var<workgroup> acc: array<u32, 64>;\n");
    seeded.push_str(&wgsl[..body]);
    seeded.push_str("\n    acc[0] = 1u;\n");
    seeded.push_str(&wgsl[body..]);
    seeded
}

negative_control!(
    dispatch_shape,
    "a march entry that keeps an accumulator in workgroup memory",
    expected = "dispatch shape",
    check_shape(&with_accumulator(&survey_wgsl(), SURVEY_ENTRY))
);

negative_control!(
    dispatch_shape_scan,
    "a scan that keeps an accumulator in workgroup memory",
    expected = "dispatch shape",
    check_shape(&with_accumulator(&survey_wgsl(), SCAN_ENTRY))
);

// ── the workgroup limit ───────────────────────────────────────────────────────────────────────────────────────

/// A tile against wgpu's default per-dimension limit, 65535: a tile of 65535 workgroups accepted, one more refused.
/// `limit` is the limit the check is handed, the default's for the check itself.
fn check_limit(limit: u32) {
    let default = wgpu::Limits::default().max_compute_workgroups_per_dimension;
    assert_eq!(default, 65535);
    assert!(
        check_tile(64 * default, limit).is_ok(),
        "workgroups: a tile at the limit refused"
    );
    let err = check_tile(64 * (default + 1), limit)
        .expect_err("workgroups: a tile past the limit was not refused");
    assert!(err.0.contains("dispatch refused"), "{err}");
    assert!(
        check_tile(96, limit).is_err(),
        "a tile of 96 slots accepted"
    );
}

#[test]
fn survey_workgroups_within_the_device_limit() {
    check_limit(wgpu::Limits::default().max_compute_workgroups_per_dimension);
}

negative_control!(
    survey_workgroups_within_the_device_limit,
    "the check handed no limit",
    expected = "workgroups: a tile past the limit was not refused",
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
fn check_bound(build: fn(&MarchKey, u32) -> Result<SurveyUniforms, FieldError>) {
    assert!(
        build(&key_at(65_535, 65_537), 64).is_ok(),
        "the bound: 65535 × 65537 is on it and was refused"
    );
    let past = std::panic::catch_unwind(|| build(&key_at(65_535, 65_538), 64))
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
    check_bound(|k, slots| Ok(SurveyUniforms::new(
        &LoopUniforms::defaults(&k.loop_values),
        k.radius,
        k.stop_on_escape,
        slots,
        64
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

/// The default pair's lane once over slot 0 of `states`, never marched, from `records`: the slots' words after it.
fn lane_once(u: &SurveyUniforms, records: &[u32], mut states: Vec<u32>) -> Vec<u32> {
    let mut marks = vec![0; mark_words()];
    let mut words = kernel::payload::fgw_pack([0; 4], 0).to_vec();
    let list = [0, 0, 0, 1, 0];
    pair_lane::<SurveyOccupant>(
        0,
        u,
        &key().loop_values.thresholds,
        records,
        &mut states,
        &mut marks,
        &mut words,
        &list,
    );
    states
}

/// The figure-eight's record, stopping at the horizon.
fn figure_eight_record(u: &SurveyUniforms) -> Vec<u32> {
    let mut records = vec![0; record_words()];
    kernel::stage::decode::write_ic_at(&mut records, 0, &figure_eight());
    records[record_words() - 1] = u.landings();
    records
}

/// One sample's lane over a slot holding `slot`, from the figure-eight's record: the slot's words after it.
fn lane_over(slot: &SimStateBase) -> (Vec<u32>, Vec<u32>) {
    let u = survey_uniforms(&key(), 1).expect("the survey uniform");
    let mut states = vec![0; state_words()];
    store_state(&mut states, 0, slot);
    let before = states.clone();
    let after = lane_once(&u, &figure_eight_record(&u), states);
    (before, after)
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
    let horizon = survey_uniforms(&k, 1)
        .expect("the survey uniform")
        .horizon_tick();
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
        let mut u = survey_uniforms(&k, 1).expect("the survey uniform");
        u.key.w = u32::from(stop);
        let records = figure_eight_record(&u);
        wire(&mut u);
        let mut states = vec![0; state_words()];
        store_state(&mut states, 0, &stored_at(state, t_end));
        let before = states.clone();
        let states = lane_once(&u, &records, states);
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
    "the lane reading a horizon one tick on from the key's",
    expected = "the gate: bounded at the horizon was marched on",
    check_gate_lane(|u| u.slice.y += 1)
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
    let u = survey_uniforms(&k, 1).expect("the survey uniform");
    let ic = figure_eight();
    let whole = |on: bool| {
        let mut word = OneWord {
            word: kernel::payload::fgw_pack([0; 4], 0),
        };
        let out = march_chunk::<SurveyOccupant>(
            &ic,
            u.landings(),
            &u.marching_words(on),
            &k.loop_values.thresholds,
            &fresh(),
            &mut SlotMark::default(),
            &mut word,
        );
        (out, word)
    };
    let (plain, _) = whole(false);
    let (with, word) = whole(true);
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

// ── the cadence forwarding ────────────────────────────────────────────────────────────────────────────────

/// A `SimStateBase`'s words, so NaN-free equality is not assumed.
fn words_of(s: &SimStateBase) -> [u32; 32] {
    // SAFETY: as in `distinct`.
    unsafe { std::mem::transmute::<SimStateBase, [u32; 32]>(*s) }
}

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
    let loop_values = k.loop_values;
    let ic = figure_eight();
    let mut borrowed = Counting::default();
    let mut carried = Carried::unregistered();
    let by_lent = integrate_carrying_for::<SurveyOccupant, f32, _>(
        &ic,
        &loop_values,
        &mut borrowed,
        &mut carried,
        k.loop_values.horizon_steps,
    );
    let (by_value, owned) = integrate_owned_for::<SurveyOccupant, f32, _>(
        &ic,
        &loop_values,
        Counting::default(),
        &mut carried,
        k.loop_values.horizon_steps,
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

mod copy_offsets {
    //! The flat grid's copy offsets (`engine::variants`, on `FlatGrid`): copy 0 at the centre, copy `k` at Halton (2,3)
    //! point `k` minus ½ in units of the texel.
    //!
    //! **The criteria, fixed before the first run.**
    //! - copy 0's point is the texel's centre `((x + ½)/W, (y + ½)/W)`, bit for bit, and its offset is exactly `(0, 0)`;
    //! - copy `k`'s point, for k = 1..=15, is `((x + ½ + oₓ)/W, (y + ½ + o_y)/W)` with `o = Halton(k) − ½`, equal bit for
    //!   bit to the CPU field's `ensemble::point` on a `W × W` quad over the same window, for every sample of a depth-1
    //!   grid;
    //! - the records of copy `k` are the decode of that point: the records `latent_copies` writes for copy `k` equal
    //!   `latent_records`' on a grid whose points were moved there, here checked as copy 0 of `latent_copies` equal
    //!   `latent_records` word for word, and copy 1's differing from copy 0's in some record.
    //!
    //! **Controls.** The offsets applied along the swapped axes; copy 0 given copy 1's offset; the copies not offset.

    use engine::contract::sim_config::{Horizon, SimConfig, Window};
    use engine::field::ensemble::{offset, point};
    use engine::field::latent;
    use engine::first_slice::{uniforms, Quad};
    use engine::flat_grid::FlatGrid;
    use kernel::chart::Latent;
    use validation::negative_control;

    fn quad(grid: &FlatGrid) -> Quad<Latent<f32>> {
        let e = |k: usize| {
            let mut q = [0.0f32; 8];
            q[k] = 1.0;
            q
        };
        Quad {
            chart: Latent {
                z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
                q1: e(0),
                q2: e(1),
            },
            window: Window::SQUARE,
            size: [grid.width(), grid.width()],
        }
    }

    fn check_points(grid: &FlatGrid, at: impl Fn(&FlatGrid, usize, u32) -> [f64; 2]) {
        let q = quad(grid);
        let w = grid.width();
        for i in 0..grid.samples() {
            let [x, y] = grid.texel(i);
            let cpu_i = y * w + x;
            assert_eq!(
                at(grid, i, 0).map(f64::to_bits),
                grid.point(i).map(f64::to_bits),
                "sample {i}: copy 0 is not the centre"
            );
            for k in 1..=15 {
                assert_eq!(
                    {
                        let [s, t] = at(grid, i, k);
                        q.window.at(s, t).map(f64::to_bits)
                    },
                    point(&q, cpu_i, k).map(f64::to_bits),
                    "sample {i}: copy {k}'s point is not the CPU field's"
                );
            }
        }
    }

    #[test]
    fn copy_offsets() {
        assert_eq!(offset(0), [0.0, 0.0]);
        check_points(&FlatGrid::new(1), |g, i, k| g.copy_point(i, k));
    }

    negative_control!(
        copy_offsets,
        "the offsets applied along the swapped axes",
        expected = "is not the CPU field's",
        check_points(&FlatGrid::new(1), |g, i, k| {
            if k == 0 {
                return g.point(i);
            }
            let [x, y] = g.texel(i);
            let w = g.width() as f64;
            let [ox, oy] = offset(k);
            [(x as f64 + 0.5 + oy) / w, (y as f64 + 0.5 + ox) / w]
        })
    );

    negative_control!(
        copy_offsets_copy0,
        "copy 0 given copy 1's offset",
        expected = "copy 0 is not the centre",
        check_points(&FlatGrid::new(1), |g, i, k| g.copy_point(i, k.max(1)))
    );

    fn records(copies: u32) -> (engine::flat_grid::Slots, engine::flat_grid::Slots) {
        let g = FlatGrid::new(0);
        let q = quad(&g);
        let sim = SimConfig {
            horizon: Horizon { t: 1.0 },
            ..q.sim_key()
        };
        let key = uniforms(1.0).expect("the march key");
        let k_stop = key.loop_values.horizon_steps;
        let base = g
            .latent_records(&latent(&sim), Window::SQUARE, &sim, key.radius, k_stop)
            .expect("records");
        let all = g
            .latent_copies(
                &latent(&sim),
                Window::SQUARE,
                &sim,
                key.radius,
                k_stop,
                copies,
            )
            .expect("copies");
        (base, all)
    }

    fn check_records(base: &engine::flat_grid::Slots, all: &engine::flat_grid::Slots) {
        let n = base.len();
        assert_eq!(all.len(), n * 2, "two copies of the samples");
        assert_eq!(
            &all.records[..base.records.len()],
            &base.records[..],
            "copy 0's records are not the centre's"
        );
        assert_ne!(
            &all.records[base.records.len()..],
            &base.records[..],
            "copy 1's records are copy 0's"
        );
    }

    #[test]
    fn copy_offsets_records() {
        let (base, all) = records(1);
        check_records(&base, &all);
    }

    negative_control!(
        copy_offsets_records,
        "copies that are not offset",
        expected = "copy 1's records are copy 0's",
        {
            let (base, _) = records(1);
            check_records(&base, &base.repeated(1));
        }
    );
}

mod ftle_off_no_shadow {
    //! The shadow-off variants hold no shadow state, and no ensemble variant exists (`engine::variants`,
    //! `kernel::stage::survey_variants`).
    //!
    //! **The criteria, fixed before the first run.**
    //! - every shadow-off variant has zero shadow words and seven bindings (the uniform, the thresholds, the records, the
    //!   slots, the marks, the words, the list); every shadow-on one has the shadow's words and six; in the kernel's
    //!   source the shadow-off entry's parameters name no `shadows` buffer and no Benettin uniform;
    //! - no kernel survey entry is named for the ensemble or the copies: every entry is the default or an occupant's, with
    //!   the shadow off or on;
    //!
    //! **Controls.** A shadow-off variant with shadow words; a shadow-off entry that binds `shadows`; an entry named for
    //! the ensemble.

    use std::path::Path;

    use engine::variants::SurveyVariant;
    use validation::negative_control;

    fn source() -> String {
        let p =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/survey_variants.rs");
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
                    7,
                    "a shadow-off variant binds other than seven buffers"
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
}

mod occupant_ftle_baked {
    //! The occupant and the shadow are baked into the survey's entries (`kernel::stage::survey_variants`,
    //! `engine::variants`), never branched on at run time.
    //!
    //! **The criteria, fixed before the first run.**
    //! - `occupant_ftle_baked`: every compiled (regularisation, stepper, shadow) names its own entry, twenty of them, and each entry is
    //!   a function in the kernel's source; the default occupant with the shadow is refused.
    //! - `occupant_ftle_baked_no_branch`: no `if` in the kernel's variant lanes reads the shadow, the occupant or a
    //!   variant, and the per-dispatch uniform (`SurveyUniforms`) is its four rows, with no field for either.
    //! - `occupant_ftle_baked_e`: E = 0 and E = 3 dispatch the one entry: the selection's entry is the same at either E
    //!   (the copies are slots of the one dispatch).
    //! - `occupant_ftle_baked_same_sample`: for each stepper, a march with the shadow on writes the `SimState` the
    //!   wrapper's march with it off writes, word for word but the `S` word, which holds the shadow's sum, on the same
    //!   records, every odd one stopped at the last landing (a march not shortened, labelled as one to the horizon). The shadow's entries march through the wrapper (`kernel::stage::survey_variants`), so the wrapper is
    //!   the march it must leave alone.
    //!
    //! **Controls.** Two pairs sharing an entry; an `if` on the shadow in a lane; a selector that names another entry at
    //! E = 3; a shadow-on march compared with another occupant's shadow-off march; a shadow-on march relabelled by its
    //! stop in landings against the horizon in ticks.

    use std::collections::BTreeSet;
    use std::path::Path;

    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::contract::sim_config::{SimConfig, Window};
    use engine::field::latent;
    use engine::first_slice::{uniforms, Quad};
    use engine::flat_grid::{survey_uniforms, FlatGrid, Slots};
    use engine::variants::{Selection, SurveyVariant};
    use kernel::chart::Latent;
    use kernel::driver::advance::Advance;
    use kernel::driver::benettin::BenettinParams;
    use kernel::driver::wrapper::integrate_detecting_to;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::stage::survey::{load_state, read_record, record_words, state_words, store_state};
    use kernel::stage::survey_variants::{ftle_lane, shadow_words, FtleUniforms};
    use validation::negative_control;

    fn kernel_source() -> String {
        let p =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/survey_variants.rs");
        std::fs::read_to_string(p).expect("the kernel's survey variants")
    }

    fn check_entries(entries: &[&str], source: &str) {
        let distinct: BTreeSet<&&str> = entries.iter().collect();
        assert_eq!(
            distinct.len(),
            20,
            "two variants share an entry: {entries:?}"
        );
        for e in entries.iter().filter(|e| e.contains("_variants_")) {
            let f = e.trim_start_matches("stage_survey_variants_");
            assert!(
                source.contains(&format!("{f},"))
                    || source.contains(&format!(", {f};"))
                    || source.contains(&format!("pub fn {f}(")),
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
        assert!(SurveyVariant::new(Integrator::default(), true).is_err());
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
            64,
            "the per-dispatch uniform grew a row"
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

    /// The entry `entry_of` names for a selection at E = 0 and at E = 3: the same.
    fn check_e(entry_of: impl Fn(Selection) -> &'static str) {
        let sel = Selection {
            integrator: Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Yoshida4,
            },
            ftle: true,
            copies: 3,
        };
        assert_eq!(
            entry_of(sel),
            entry_of(Selection { copies: 0, ..sel }),
            "E = 0 and E = 3 dispatch different entries"
        );
    }

    #[test]
    fn occupant_ftle_baked_e() {
        check_e(|s| s.variant().expect("compiled").entry());
    }

    negative_control!(
        occupant_ftle_baked_e,
        "a selector that names another entry at E = 3",
        expected = "E = 0 and E = 3 dispatch different entries",
        check_e(|s| if s.copies == 3 {
            "stage_survey_variants_survey_none_kdk_plain"
        } else {
            s.variant().expect("compiled").entry()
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
        (at_last_landing(s, &key), key)
    }

    /// `slots` with every odd record's stop at the last landing, the horizon in landings: a march that is not shortened,
    /// labelled as one that reaches the horizon.
    fn at_last_landing(mut s: Slots, key: &engine::first_slice::MarchKey) -> Slots {
        let landings = survey_uniforms(key, 1).expect("uniform").landings();
        for i in (1..s.len()).step_by(2) {
            s.records[(i + 1) * record_words() - 1] = landings;
        }
        s
    }

    /// The relabel that compared a stop in landings with the horizon in ticks: `running` over every `bounded` record
    /// whose stop is below the horizon's tick.
    #[cfg(feature = "controls")]
    fn landings_against_ticks(on: &mut [u32], slots: &Slots, key: &engine::first_slice::MarchKey) {
        for i in 0..slots.len() {
            let (_, k_stop) = read_record(&slots.records, i * record_words());
            let mut st = load_state(on, i * state_words());
            if k_stop < key.loop_values.horizon_steps
                && kernel::payload::sd_state(st.packed_a) == kernel::payload::STATE_BOUNDED
            {
                st.packed_a =
                    kernel::payload::set_state(st.packed_a, kernel::payload::STATE_RUNNING);
                store_state(on, i * state_words(), &st);
            }
        }
    }

    fn marches<A: Advance>(
        slots: &Slots,
        key: &engine::first_slice::MarchKey,
    ) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
        let n = slots.len();
        let u = survey_uniforms(key, n as u32).unwrap_or_else(|e| panic!("{e}"));
        let f = FtleUniforms::new(
            BenettinParams {
                delta_0: 1e-5,
                n_renorm: 10,
            },
            key.loop_values.horizon_steps,
        );
        let (mut off, mut on) = (slots.states.clone(), slots.states.clone());
        let mut shadows = vec![0u32; n * shadow_words()];
        let ticks = kernel::driver::ticks::Ticks::new(
            u.loop_values(&key.loop_values.thresholds).delta_sync,
            key.loop_values.dt_macro,
        );
        for i in 0..n as u32 {
            let (ic, k_stop) = read_record(&slots.records, i as usize * record_words());
            let steps = if k_stop < u.landings() {
                ticks.landing(k_stop)
            } else {
                key.loop_values.horizon_steps
            };
            let plain = integrate_detecting_to::<A, f32>(
                &ic,
                &key.loop_values,
                u.radius(),
                steps,
                u.stop_on_escape(),
            );
            store_state(&mut off, i as usize * state_words(), &plain);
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

    /// The records stopped at landing 3, short of the horizon: the shadow-on march labels them as the plain survey does.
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
        occupant_ftle_baked_same_sample_last_landing,
        "the shadow-on march relabelled by its stop in landings against the horizon in ticks",
        expected = "the shadow changed the sample",
        {
            let (slots, key) = records();
            let (off, mut on, _) = marches::<Rk4>(&slots, &key);
            landings_against_ticks(&mut on, &slots, &key);
            check_same_sample(&off, &on, slots.len());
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
}

mod trajectories_per_pixel {
    //! Trajectories per render pixel (`engine::variants::trajectories_per_pixel`).
    //!
    //! **The criteria, fixed before the first run.** For E in 0, 1, 3, 7, 15 and the shadow off or on, the trajectories a
    //! pixel integrates are `E + 1` off and `2(E + 1)` on.
    //!
    //! **Controls.** A count that ignores the shadow; a count that ignores E.

    use engine::variants::trajectories_per_pixel as count_of;
    use validation::negative_control;

    fn check(count: impl Fn(u32, bool) -> u32) {
        for e in [0, 1, 3, 7, 15] {
            assert_eq!(count(e, false), e + 1, "E = {e}, shadow off");
            assert_eq!(count(e, true), 2 * (e + 1), "E = {e}, shadow on");
        }
    }

    #[test]
    fn trajectories_per_pixel() {
        check(count_of);
    }

    negative_control!(
        trajectories_per_pixel,
        "a count that ignores the shadow",
        expected = "shadow on",
        check(|e, _| e + 1)
    );

    negative_control!(
        trajectories_per_pixel_e,
        "a count that ignores E",
        expected = "E = 1, shadow off",
        check(|_, ftle| if ftle { 2 } else { 1 })
    );
}

mod variant_selection {
    //! Which edits select a survey variant (`engine::variants`), on the CPU.
    //!
    //! **The criteria, fixed before the first run.** Starting from the Potato tier with the shadow off:
    //! - a navigation edit selects the same variant and the table makes no pipeline;
    //! - a tier change that binds another occupant selects another variant, and the table makes exactly one pipeline for it;
    //! - the shadow switched on selects another variant, one more pipeline; switched off again, the first, none more;
    //! - a change of E selects the same variant, whatever E, and makes none;
    //! - E is not part of any variant's identity: E = 0 and E = 3 name the same entry.
    //!
    //! - `prepare` creates each wanted variant that is not yet made exactly once, whatever the order or repeats of
    //!   the request, keeps them all, and returns an error from a failed creation.
    //!
    //! **Control.** A selector that puts E into the key makes a pipeline per E and fails the last two.

    use std::collections::BTreeSet;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use engine::contract::sim_config::{Integrator, Regularisation};
    use engine::variants::{stepper_of, Edit, Selection, SurveyVariant, VariantTable};
    use kernel::occupant::table::{default_occupant, Tier};
    use validation::negative_control;

    fn start() -> Selection {
        Selection {
            integrator: Integrator {
                regularisation: Regularisation::None,
                stepper: stepper_of(default_occupant(Tier::Potato)),
            },
            ftle: false,
            copies: 0,
        }
    }

    /// The variants `key` names, over the edits, and the pipelines made: one per distinct key, as a table makes them.
    fn run(key: impl Fn(Selection) -> (SurveyVariant, u32)) -> Vec<usize> {
        let other_tier = Tier::ALL
            .into_iter()
            .find(|&t| default_occupant(t) != default_occupant(Tier::Potato))
            .expect("a tier that binds another occupant");
        let edits = [
            Edit::Navigation,
            Edit::Tier(other_tier),
            Edit::Ftle(true),
            Edit::Ftle(false),
            Edit::Copies(3),
            Edit::Copies(0),
            Edit::Copies(15),
        ];
        let mut made = BTreeSet::new();
        made.insert(key(start()));
        let mut at = start();
        let mut counts = Vec::new();
        for e in edits {
            at = at.apply(e);
            // `Edit::Tier` sets E from the tier too; the edits after it set their own.
            made.insert(key(at));
            counts.push(made.len());
        }
        counts
    }

    fn check(counts: &[usize]) {
        // After: navigation, tier, ftle on, ftle off, E = 3, E = 0, E = 15.
        assert_eq!(counts[0], 1, "a navigation edit made a pipeline");
        assert_eq!(counts[1], 2, "a tier change made other than one pipeline");
        assert_eq!(counts[2], 3, "the shadow made other than one pipeline");
        assert_eq!(counts[3], 3, "the shadow switched off made a pipeline");
        assert_eq!(counts[4], 3, "a change of E made a pipeline");
        assert_eq!(counts[5], 3, "E back to 0 made a pipeline");
        assert_eq!(counts[6], 3, "a change of E made a pipeline");
    }

    #[test]
    fn variant_selection() {
        check(&run(|s| (s.variant().expect("a compiled variant"), 0)));
    }

    /// The pipelines a table makes over a run of edits, each variant keyed by `key`.
    fn made_by_table(key: impl Fn(Selection) -> (SurveyVariant, u32)) -> usize {
        let mut table = std::collections::BTreeMap::new();
        let mut at = start();
        for e in [
            Edit::Navigation,
            Edit::Ftle(true),
            Edit::Copies(7),
            Edit::Copies(0),
        ] {
            at = at.apply(e);
            table.entry(key(at)).or_insert(());
        }
        table.len()
    }

    #[test]
    fn variant_selection_through_the_table() {
        let mut table = VariantTable::<u32>::default();
        let mut created = 0;
        let mut at = start();
        for e in [
            Edit::Navigation,
            Edit::Ftle(true),
            Edit::Copies(7),
            Edit::Copies(0),
        ] {
            at = at.apply(e);
            table
                .get(at.variant().expect("compiled"), |_| {
                    created += 1;
                    Ok::<_, ()>(created)
                })
                .expect("made");
        }
        assert_eq!(
            created, 2,
            "the table made other than one pipeline per variant"
        );
        assert_eq!(
            made_by_table(|s| (s.variant().expect("compiled"), 0)),
            2,
            "the table made other than one pipeline per variant"
        );
    }

    negative_control!(
        variant_selection_through_the_table,
        "a table keyed by E as well",
        expected = "the table made other than one pipeline per variant",
        assert_eq!(
            made_by_table(|s| (s.variant().expect("compiled"), s.copies)),
            2,
            "the table made other than one pipeline per variant"
        )
    );

    fn check_identity(a: Selection, b: Selection, key: impl Fn(Selection) -> (SurveyVariant, u32)) {
        assert_eq!(key(a), key(b), "E = 0 and E = 3 select different variants");
    }

    #[test]
    fn variant_selection_e_is_not_identity() {
        let (a, b) = (
            Selection {
                copies: 0,
                ..start()
            },
            Selection {
                copies: 3,
                ..start()
            },
        );
        check_identity(a, b, |s| (s.variant().expect("compiled"), 0));
    }

    negative_control!(
        variant_selection_e_is_not_identity,
        "E in the variant's identity",
        expected = "E = 0 and E = 3 select different variants",
        {
            let (a, b) = (
                Selection {
                    copies: 0,
                    ..start()
                },
                Selection {
                    copies: 3,
                    ..start()
                },
            );
            check_identity(a, b, |s| (s.variant().expect("compiled"), s.copies));
        }
    );

    negative_control!(
        variant_selection,
        "a selector with E in the variant's key",
        expected = "a change of E made a pipeline",
        check(&run(|s| (s.variant().expect("compiled"), s.copies)))
    );

    /// The pipelines `prepare` creates for a request of every variant twice, over a table holding the first; `naive`
    /// makes the request of every variant, ignoring what is made.
    fn prepare_creates(naive: bool) -> (usize, usize) {
        let all = SurveyVariant::all();
        let mut table = VariantTable::<u32>::default();
        table.get(all[0], |_| Ok::<_, ()>(0)).expect("made");
        let created = AtomicUsize::new(0);
        let wanted: Vec<SurveyVariant> = all.iter().chain(all.iter()).copied().collect();
        let make = |_| {
            created.fetch_add(1, Ordering::SeqCst);
            Ok::<_, ()>(1)
        };
        if naive {
            for _ in &all {
                make(()).expect("made");
            }
        } else {
            table.prepare(&wanted, |_| make(())).expect("prepared");
        }
        (created.load(Ordering::SeqCst), table.made().count())
    }

    #[test]
    fn variant_table_prepare_makes_each_missing_variant_once() {
        let missing = SurveyVariant::all().len() - 1;
        let (created, kept) = prepare_creates(false);
        assert_eq!(
            created, missing,
            "prepare created other than the missing variants once"
        );
        assert_eq!(
            kept,
            missing + 1,
            "prepare kept other than every wanted variant"
        );
        let mut table = VariantTable::<u32>::default();
        let failed = table.prepare(&SurveyVariant::all(), |_| Err::<u32, _>("no pipeline"));
        assert_eq!(failed, Err("no pipeline"), "prepare hid a failed creation");
    }

    negative_control!(
        variant_table_prepare_makes_each_missing_variant_once,
        "every variant created again, whether made or not",
        expected = "prepare created other than the missing variants once",
        assert_eq!(
            prepare_creates(true).0,
            SurveyVariant::all().len() - 1,
            "prepare created other than the missing variants once"
        )
    );
}

mod regularised_variants {
    //! Every (regularisation × stepper) pair the pair table did not measure bad has its own baked entry, each the stepper under the regularisation as one
    //! `Composed<S, G>` (`kernel::stage::survey_variants`, `engine::variants`), on the host: the CPU arm of each entry is
    //! the kernel's lane at the entry's own type.
    //!
    //! **The criteria, fixed before the first run.**
    //! - the table: every pair, the measured-bad ones too, names a shadow-off entry and the GPU's check passes it; a
    //!   regularised pair with the shadow is refused, a typed `NoVariant`, as only the `none` pairs have a joint shadow
    //!   march;
    //! - the types: in the kernel's source each entry's row is `Composed<S, G>` of its own pair's stepper and
    //!   regularisation, so a row cannot name another pair's type;
    //! - the lanes: the default's lane is `pair_lane`'s at the survey's occupant, word for word; a `none` pair's is the
    //!   bare stepper's under no regularisation, word for word; and any two pairs' lanes differ in at least one word, so
    //!   no entry is another pair's march under its name.
    //!
    //! **Controls.** A table that refuses a measured-bad pair on the GPU; a row swapped with another pair's; the lane of
    //! another stepper compared with the bare one; one pair's lane compared with itself as if it were another's.

    use std::path::Path;

    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::field::occupant::{check_gpu, warning};
    use engine::variants::{plain_entry, plain_lane, SurveyVariant};
    use kernel::chart::Latent;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::regularisation::{Composed, NoRegularisation};
    use kernel::stage::survey::{pair_lane, state_words, SurveyOccupant};
    use kernel::stage::survey_variants::PlainLane;
    use validation::negative_control;

    /// Every pair of the Run window's selectors; [`baked`] those the survey has an entry of.
    fn pairs() -> Vec<Integrator> {
        Regularisation::ALL
            .into_iter()
            .flat_map(|regularisation| {
                Stepper::ALL.into_iter().map(move |stepper| Integrator {
                    regularisation,
                    stepper,
                })
            })
            .collect()
    }

    /// The pairs the survey bakes an entry of: every pair, the measured-bad ones too (they run with their warning).
    fn baked() -> Vec<Integrator> {
        pairs()
    }

    fn check_table(refuse_measured_bad: bool) {
        for i in pairs() {
            assert!(
                SurveyVariant::new(i, false).is_ok(),
                "{i:?}: the survey has no entry of it"
            );
            assert_eq!(
                SurveyVariant::new(i, false).map(|v| Some(v.entry())),
                Ok(plain_entry(i))
            );
            let gpu = check_gpu(i).is_ok() && !(refuse_measured_bad && warning(i).is_some());
            assert!(gpu, "{i:?}: the GPU refuses a pair that has an entry");
            if i.regularisation != Regularisation::None {
                assert!(
                    SurveyVariant::new(i, true).is_err(),
                    "{i:?} has a shadow entry"
                );
            }
        }
        assert_eq!(SurveyVariant::all().len(), 20);
    }

    #[test]
    fn regularised_variants_table() {
        check_table(false);
    }

    negative_control!(
        regularised_variants_table,
        "a table that refuses the measured-bad pairs on the GPU",
        expected = "the GPU refuses a pair that has an entry",
        check_table(true)
    );

    fn kernel_source() -> String {
        let p =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/survey_variants.rs");
        std::fs::read_to_string(p).expect("the kernel's survey variants")
    }

    /// The type the entry row of `i` must hold, as the source writes it.
    fn expected_type(i: Integrator) -> String {
        let s = match i.stepper {
            Stepper::Kdk => "Kdk",
            Stepper::Yoshida4 => "Yoshida4",
            Stepper::Yoshida6 => "Yoshida6",
            Stepper::Rk4 => "Rk4",
        };
        let g = match i.regularisation {
            Regularisation::None => "NoRegularisation",
            Regularisation::LogH => "LogH<FieldLogH>",
            Regularisation::AarsethZare => "AarsethZare<FieldAz>",
            Regularisation::Heggie => "Heggie<FieldValues>",
        };
        format!("Composed<{s}, {g}>")
    }

    /// Panics unless the row naming the entry of `named` holds the type of `typed`.
    fn check_row(source: &str, named: Integrator, typed: Integrator) {
        let entry = plain_entry(named).expect("an entry");
        let name = entry.trim_start_matches("stage_survey_variants_");
        let row = format!("{}, {name};", expected_type(typed));
        assert!(
            source.contains(&row),
            "the entry {name} is not a row of {}",
            expected_type(typed)
        );
    }

    #[test]
    fn regularised_variants_rows() {
        let source = kernel_source();
        for i in baked().into_iter().filter(|&i| i != Integrator::default()) {
            check_row(&source, i, i);
        }
    }

    negative_control!(
        regularised_variants_rows,
        "the none × KDK entry checked against logH × KDK's type",
        expected = "is not a row of",
        {
            let i = |regularisation| Integrator {
                regularisation,
                stepper: Stepper::Kdk,
            };
            check_row(
                &kernel_source(),
                i(Regularisation::None),
                i(Regularisation::LogH),
            );
        }
    );

    /// Slots over the survey's plane at a horizon of 1, and the march key.
    fn records() -> (engine::flat_grid::Slots, engine::first_slice::MarchKey) {
        use engine::contract::sim_config::{Horizon, SimConfig, Window};
        use engine::first_slice::{uniforms, Quad};
        use engine::flat_grid::FlatGrid;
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
            horizon: Horizon { t: 1.0 },
            ..quad.sim_key()
        };
        let key = uniforms(1.0).expect("the march key");
        let s = FlatGrid::new(0)
            .latent_records(
                &engine::field::latent(&sim),
                Window::SQUARE,
                &sim,
                key.radius,
                key.loop_values.horizon_steps,
            )
            .expect("records");
        // A regularised march takes no step inside the first three macro-steps (they differ by stepper from the horizon
        // on), so the lanes are compared at the horizon.
        (s, key)
    }

    fn states_of(
        lane: PlainLane,
        slots: &engine::flat_grid::Slots,
        key: &engine::first_slice::MarchKey,
    ) -> Vec<u32> {
        let u = engine::flat_grid::survey_uniforms(key, slots.len() as u32).expect("uniform");
        engine::flat_grid::cpu_rounds(lane, &u, &key.loop_values.thresholds, slots, |_, _| true)
            .0
            .states
    }

    fn check_same(a: &[u32], b: &[u32], what: &str) {
        assert!(a == b, "{what}: the lane differs from the other's");
    }

    #[test]
    fn regularised_variants_lanes_are_their_pair() {
        let (slots, key) = records();
        assert!(slots.len() * state_words() > 0);
        let lane = |i| plain_lane(i).expect("a lane");
        let default = states_of(lane(Integrator::default()), &slots, &key);
        let by_survey = states_of(pair_lane::<SurveyOccupant>, &slots, &key);
        check_same(
            &default,
            &by_survey,
            "the default's lane and the survey's occupant's",
        );
        let none = |stepper| Integrator {
            regularisation: Regularisation::None,
            stepper,
        };
        let bare: [(Stepper, PlainLane); 4] = [
            (Stepper::Kdk, pair_lane::<Composed<Kdk, NoRegularisation>>),
            (
                Stepper::Yoshida4,
                pair_lane::<Composed<Yoshida4, NoRegularisation>>,
            ),
            (
                Stepper::Yoshida6,
                pair_lane::<Composed<Yoshida6, NoRegularisation>>,
            ),
            (Stepper::Rk4, pair_lane::<Composed<Rk4, NoRegularisation>>),
        ];
        for (stepper, bare) in bare {
            check_same(
                &states_of(lane(none(stepper)), &slots, &key),
                &states_of(bare, &slots, &key),
                &format!("{stepper:?} under none and bare"),
            );
        }
        let all: Vec<(Integrator, Vec<u32>)> = baked()
            .into_iter()
            .map(|i| (i, states_of(lane(i), &slots, &key)))
            .collect();
        for (n, (i, a)) in all.iter().enumerate() {
            assert!(a != &slots.states, "{i:?}: no sample was marched");
            for (j, b) in &all[n + 1..] {
                let n = a.iter().zip(b).filter(|(x, y)| x != y).count();
                eprintln!("{i:?} vs {j:?}: {n} words differ");
                assert!(a != b, "{i:?} and {j:?} share a lane's words");
            }
        }
    }

    negative_control!(
        regularised_variants_lanes_are_their_pair,
        "the lane of one stepper compared with the bare other",
        expected = "the lane differs from the other's",
        {
            let (slots, key) = records();
            let kdk = Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Kdk,
            };
            check_same(
                &states_of(plain_lane(kdk).expect("a lane"), &slots, &key),
                &states_of(pair_lane::<Composed<Rk4, NoRegularisation>>, &slots, &key),
                "KDK under none and bare RK4",
            );
        }
    );

    negative_control!(
        regularised_variants_lanes_share_words,
        "one pair's lane taken for another's",
        expected = "share a lane's words",
        {
            let (slots, key) = records();
            let a = states_of(
                plain_lane(Integrator::default()).expect("a lane"),
                &slots,
                &key,
            );
            let b = states_of(pair_lane::<SurveyOccupant>, &slots, &key);
            assert!(a != b, "the default and the default share a lane's words");
        }
    );

    /// FNV-1a of the words of `lane` over the depth-1 grid's 256 samples at the horizon of 1, every odd one stopped at
    /// landing 3.
    fn digest(lane: PlainLane) -> u64 {
        use engine::contract::sim_config::{Horizon, SimConfig, Window};
        use engine::first_slice::{uniforms, Quad};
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
            horizon: Horizon { t: 1.0 },
            ..quad.sim_key()
        };
        let key = uniforms(1.0).expect("the march key");
        let mut s = engine::flat_grid::FlatGrid::new(1)
            .latent_records(
                &engine::field::latent(&sim),
                Window::SQUARE,
                &sim,
                key.radius,
                key.loop_values.horizon_steps,
            )
            .expect("records");
        for i in (1..s.len()).step_by(2) {
            s.records[(i + 1) * kernel::stage::survey::record_words() - 1] = 3;
        }
        let words = states_of(lane, &s, &key);
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in words.iter().flat_map(|w| w.to_le_bytes()) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        h
    }

    /// The digest of the default pair's lane's words, held so that the other pairs' entries leave the default entry's
    /// march bitwise what it was. It changes only when the march's stored words do, and `survey_is_the_pinned_loop` holds
    /// the lane to the loop `march_pins` pins.
    const DEFAULT_LANE_DIGEST: u64 = 0x8b8c_d2d3_c767_976d;

    #[test]
    fn regularised_variants_default_lane_is_unchanged() {
        assert_eq!(
            digest(plain_lane(Integrator::default()).expect("a lane")),
            DEFAULT_LANE_DIGEST,
            "the default lane's words changed"
        );
    }

    negative_control!(
        regularised_variants_default_lane_is_unchanged,
        "the digest of logH × RK4's lane against the default's",
        expected = "the default lane's words changed",
        {
            let logh = Integrator {
                regularisation: Regularisation::LogH,
                stepper: Stepper::Rk4,
            };
            assert_eq!(
                digest(plain_lane(logh).expect("a lane")),
                DEFAULT_LANE_DIGEST,
                "the default lane's words changed"
            );
        }
    );
}

mod chunked_march {
    //! The chunked march is the whole march, on the CPU (`kernel::stage::survey::march_chunk`, `engine::flat_grid::cpu_rounds`):
    //! the GPU's arm is `tests/chunked_march_gpu.rs`.
    //!
    //! **The criteria, fixed before the first run.** For every pair, over a quad of fixtures (the figure-eight, a
    //! hierarchical triple, a close encounter and a perturbed figure-eight) to `T = 2`, sixteen landings, with the word
    //! marched, rounds of 1, 2, 3 and 7 intervals a chunk leave the `SimState` slots, the marks and the words the one
    //! unbounded chunk leaves, word for word; and a chunked run takes more than one round.
    //!
    //! And the whole march of each pair's lane is the pinned loop's (`kernel::driver::march::march_detecting`, what
    //! `march_pins` pins), every `SimState` word, on the same records.
    //!
    //! **Controls.** Chunks that start each round unregistered (the carried state cleared between rounds) leave Heggie ×
    //! RK4's and logH × RK4's march. The pinned loop stopped one landing short leaves the lane's.

    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::first_slice::{narrow, uniforms, MarchKey};
    use engine::flat_grid::{cpu_rounds, survey_uniforms, CpuSurvey, Slots};
    use engine::variants::plain_lane;
    use kernel::decode::Ic;
    use validation::negative_control;

    pub(super) fn hierarchy() -> Ic<f64> {
        let m: [f64; 3] = [0.45, 0.45, 0.1];
        let a: f64 = 0.2;
        let v = ((m[0] + m[1]) / a).sqrt();
        let mut ic = Ic {
            m,
            r: [[-a / 2.0, 0.0], [a / 2.0, 0.0], [3.0, 0.0]],
            p: [[0.0, -m[0] * v / 2.0], [0.0, m[1] * v / 2.0], [0.0, 0.0]],
        };
        let total: f64 = m.iter().sum();
        let com = [0, 1].map(|k| (0..3).map(|j| m[j] * ic.r[j][k]).sum::<f64>() / total);
        for r in &mut ic.r {
            r[0] -= com[0];
            r[1] -= com[1];
        }
        kernel::canon::canonicalise(&ic).ic
    }

    /// The figure-eight, a hierarchical triple, a close encounter and a perturbed figure-eight, a slot each, to `T = 2`,
    /// sixteen landings: the GPU arm's fixtures, without the repeats that fill its quad.
    fn records() -> (Slots, MarchKey) {
        let key = uniforms(2.0).expect("the march key");
        let eight = validation::drift::figure_eight().ic;
        let mut perturbed = eight;
        perturbed.p[2][0] += 0.12;
        let ics = [
            narrow(&eight),
            narrow(&hierarchy()),
            narrow(&validation::drift::close_encounter().ic),
            narrow(&perturbed),
        ];
        let mut slots = Slots::with_capacity(ics.len());
        for ic in &ics {
            slots.push(ic, None, key.radius, u32::MAX);
        }
        (slots, key)
    }

    fn pairs() -> Vec<Integrator> {
        Regularisation::ALL
            .into_iter()
            .flat_map(|regularisation| {
                Stepper::ALL.into_iter().map(move |stepper| Integrator {
                    regularisation,
                    stepper,
                })
            })
            .collect()
    }

    /// Every slot's carried state cleared to unregistered, as a chunk that re-registers would start.
    #[cfg(feature = "controls")]
    fn reregister(b: &mut CpuSurvey) {
        use kernel::stage::survey::{load_mark, mark_words, store_mark};
        for s in 0..b.marks.len() / mark_words() {
            let mut m = load_mark(&b.marks, s * mark_words());
            m.carried = kernel::driver::carried::Carried::unregistered();
            store_mark(&mut b.marks, s * mark_words(), &m);
        }
    }

    /// `pair` marched in chunks of each of `chunks` intervals against the whole march; `fault` runs between rounds.
    fn check(pair: Integrator, chunks: &[u32], fault: fn(&mut CpuSurvey)) {
        let (slots, key) = records();
        let lane = plain_lane(pair).expect("a lane");
        let u = survey_uniforms(&key, slots.len() as u32)
            .expect("uniform")
            .marching_words(true);
        let th = &key.loop_values.thresholds;
        let (whole, rounds) = cpu_rounds(lane, &u, th, &slots, |_, _| true);
        assert_eq!(rounds, 1, "{pair:?}: the whole march took {rounds} rounds");
        for &n in chunks {
            let (chunked, rounds) =
                cpu_rounds(lane, &u.chunked(n, u32::MAX), th, &slots, |_, b| {
                    fault(b);
                    true
                });
            assert!(rounds > 1, "{pair:?}: chunks of {n} took one round");
            assert!(
                chunked.states == whole.states,
                "{pair:?}: chunks of {n} left other SimState words than the whole march"
            );
            assert!(
                chunked.words == whole.words,
                "{pair:?}: chunks of {n} left other words than the whole march"
            );
            assert!(
                chunked.marks == whole.marks,
                "{pair:?}: chunks of {n} left other marks than the whole march"
            );
        }
    }

    #[test]
    fn chunked_equals_whole_every_pair_cpu() {
        for pair in pairs() {
            check(pair, &[1, 2, 3, 7], |_| {});
        }
    }

    negative_control!(
        chunked_equals_whole_every_pair_cpu,
        "Heggie × RK4's chunks re-registering at each round",
        expected = "left other SimState words than the whole march",
        check(Integrator::default(), &[1], reregister)
    );

    negative_control!(
        chunked_equals_whole_every_pair_cpu_logh,
        "logH × RK4's chunks re-registering at each round",
        expected = "left other SimState words than the whole march",
        check(
            Integrator {
                regularisation: Regularisation::LogH,
                stepper: Stepper::Rk4,
            },
            &[1],
            reregister
        )
    );
}

mod survey_is_the_pinned_loop {
    //! The survey's whole march of each pair is the pinned loop's (`kernel::driver::march::march_detecting`), word for
    //! word: the lane adds the word cadence and the mark around the same loop, and with the word off neither writes a
    //! `SimState` word.
    //!
    //! **The criteria, fixed before the first run.** For every pair, over the fixtures of `chunked_march` (the figure-eight,
    //! the hierarchical triple, a close encounter and a perturbed figure-eight) to `T = 2`, the `SimState` slots the pair's
    //! lane leaves in one whole round equal `march_detecting` of each record to the horizon, every word.
    //!
    //! **Control.** The loop stopped one landing short.

    use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
    use engine::first_slice::{narrow, uniforms};
    use engine::flat_grid::{cpu_rounds, survey_uniforms, Slots};
    use engine::variants::plain_lane;
    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::march::{march_detecting, LoopUniforms};
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::payload::SimStateBase;
    use kernel::regularisation::az::AarsethZare;
    use kernel::regularisation::heggie::Heggie;
    use kernel::regularisation::logh::LogH;
    use kernel::regularisation::{Composed, NoRegularisation};
    use kernel::stage::survey::{
        load_state, read_record, record_words, state_words, FieldAz, FieldLogH, FieldValues,
    };
    use validation::negative_control;

    type Loop = fn(&Ic<f32>, &LoopUniforms<f32>, CollisionRadius, bool, u32) -> SimStateBase;

    macro_rules! pairs {
        ($($reg:ident, $step:ident, $g:ty, $s:ty;)*) => {
            [$((
                Integrator {
                    regularisation: Regularisation::$reg,
                    stepper: Stepper::$step,
                },
                march_detecting::<Composed<$s, $g>, f32> as Loop,
            ),)*]
        };
    }

    fn pairs() -> [(Integrator, Loop); 16] {
        pairs![
            None, Kdk, NoRegularisation, Kdk;
            None, Yoshida4, NoRegularisation, Yoshida4;
            None, Yoshida6, NoRegularisation, Yoshida6;
            None, Rk4, NoRegularisation, Rk4;
            AarsethZare, Kdk, AarsethZare<FieldAz>, Kdk;
            AarsethZare, Yoshida4, AarsethZare<FieldAz>, Yoshida4;
            AarsethZare, Yoshida6, AarsethZare<FieldAz>, Yoshida6;
            AarsethZare, Rk4, AarsethZare<FieldAz>, Rk4;
            Heggie, Kdk, Heggie<FieldValues>, Kdk;
            Heggie, Yoshida4, Heggie<FieldValues>, Yoshida4;
            Heggie, Yoshida6, Heggie<FieldValues>, Yoshida6;
            Heggie, Rk4, Heggie<FieldValues>, Rk4;
            LogH, Kdk, LogH<FieldLogH>, Kdk;
            LogH, Yoshida4, LogH<FieldLogH>, Yoshida4;
            LogH, Yoshida6, LogH<FieldLogH>, Yoshida6;
            LogH, Rk4, LogH<FieldLogH>, Rk4;
        ]
    }

    fn records() -> Slots {
        let key = uniforms(2.0).expect("the march key");
        let eight = validation::drift::figure_eight().ic;
        let mut perturbed = eight;
        perturbed.p[2][0] += 0.12;
        let ics = [
            narrow(&eight),
            narrow(&super::chunked_march::hierarchy()),
            narrow(&validation::drift::close_encounter().ic),
            narrow(&perturbed),
        ];
        let mut slots = Slots::with_capacity(ics.len());
        for ic in &ics {
            slots.push(ic, None, key.radius, u32::MAX);
        }
        slots
    }

    /// Each pair's lane against its loop stopped `short` landings before the horizon.
    fn check(short: u32, only: Option<Integrator>) {
        let key = uniforms(2.0).expect("the march key");
        let slots = records();
        let u = survey_uniforms(&key, slots.len() as u32).expect("uniform");
        let th = &key.loop_values.thresholds;
        let values = u.loop_values(th);
        for (pair, pinned) in pairs() {
            if only.is_some_and(|o| o != pair) {
                continue;
            }
            let lane = plain_lane(pair).expect("a lane");
            let (whole, _) = cpu_rounds(lane, &u, th, &slots, |_, _| true);
            for s in 0..slots.len() {
                let (ic, _) = read_record(&slots.records, s * record_words());
                let by_loop = pinned(
                    &ic,
                    &values,
                    u.radius(),
                    u.stop_on_escape(),
                    u.landings() - short,
                );
                let by_lane = load_state(&whole.states, s * state_words());
                assert!(
                    words(&by_lane) == words(&by_loop),
                    "{pair:?}, record {s}: the lane's march is not the pinned loop's"
                );
            }
        }
    }

    fn words(s: &SimStateBase) -> [u32; 32] {
        // SAFETY: `SimStateBase` is 128 B of f32, u32 and u16 members, any bit pattern a value of each.
        unsafe { std::mem::transmute::<SimStateBase, [u32; 32]>(*s) }
    }

    #[test]
    fn survey_is_the_pinned_loop() {
        check(0, None);
    }

    negative_control!(
        survey_is_the_pinned_loop,
        "the default pair's loop stopped one landing short",
        expected = "the lane's march is not the pinned loop's",
        check(1, Some(Integrator::default()))
    );
}
