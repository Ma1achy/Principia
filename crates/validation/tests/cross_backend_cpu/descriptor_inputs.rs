//! The descriptor audited at the inputs that feed it (pitfalls §9; `kernel::branch_inputs`): for each `packed_a` field,
//! the branch inputs the list names for it are fork-tested between the f32 and the f64 arm, and a packing-level control
//! reads 0 forks where the input-level control finds them. A descriptor is exactly as deterministic as the branches
//! feeding it, and the pack is the same shift-and-mask whatever feeds it.
//!
//! **Criteria, written before the first run.**
//! - `descriptor_input_forks`: every field has at least one listed input, and each input read on identical operands gives
//!   the same decision at f32 and f64 on every boundary state: 0 forks per field.
//! - `descriptor_input_forks_packing_level`: with the runtime-`pow` substep count feeding `saturated`, the input level
//!   finds at least one fork and the packing level, each arm's bucket packed and read back, reads 0. The count is whatever the boundary
//!   states give.
//!
//! **Domain** (pitfalls §10): fixed inputs, per step.

use kernel::detect::collision::{classify, Separations};
use kernel::driver::failure::state_detail;
use kernel::driver::substep::n_sub;
use validation::negative_control;
use validation::tier_l::{
    app_key, boundary_states, escape_at, inputs_of, lagged, pack_decisions, runtime_n_sub_f32,
    runtime_n_sub_f64,
};

/// The descriptor fields a listed branch input feeds. `last_symbol`, `i_max` and `departed` are fed by the word's
/// crossings and the Chazy latch, branch families this list does not enumerate.
const FIELDS: [&str; 5] = ["state", "detail", "saturated", "dmin_pair", "d_min"];

/// The inputs no float decides, or the exception: integers, and `E_0`'s sign, which `tier_l_e0_sign` reports.
const NOT_FORK_TESTED: [&str; 2] = ["horizon", "e0_sign"];

fn word(b: &[bool; 3]) -> u32 {
    b.iter().fold(0, |w, &x| w * 2 + u32::from(x))
}

/// One input's decision word on a state at f32 and at f64, the same bits widened; `other` is the state the f64 arm reads,
/// `s` again unless a control shows that an arm reading another state is noticed. `runtime` reads the substep count
/// through the runtime `pow` control instead of the written form.
fn decide(
    input: &str,
    s: &kernel::occupant::State<f32>,
    other: &kernel::occupant::State<f32>,
    runtime: bool,
) -> (u32, u32) {
    let (key, params, _) = app_key();
    let wide = other.r.map(|v| v.map(f64::from));
    let (d32, d64) = (Separations::of(&s.r), Separations::of(&wide));
    match input {
        "d2" => (d32.min().to_bits(), d64.min().to_bits()),
        "n_sub_bucket" | "cap" => {
            let (a, b) = if runtime {
                let d2 = d32.min();
                (
                    runtime_n_sub_f32(d2, key.r_sub as f32, key.gamma_sub as f32, params.n_max),
                    runtime_n_sub_f64(d2, key.r_sub, key.gamma_sub, params.n_max),
                )
            } else {
                (
                    n_sub(d32.min(), &params.table, params.n_max),
                    n_sub(d64.min(), &params.table, params.n_max),
                )
            };
            if input == "cap" {
                (u32::from(a == params.n_max), u32::from(b == params.n_max))
            } else {
                (a, b)
            }
        }
        "collision" => {
            let v = |d| kernel::stage::parity::verdict_word(&classify(d, &params.radius));
            (v(&d32), v(&d64))
        }
        "sim_failed" => (
            state_detail(&s.r, &s.p),
            state_detail(&wide, &other.p.map(|v| v.map(f64::from))),
        ),
        "nhat_chord" | "e_rel" | "escaper" => {
            let n_lag = lagged(s, 2.0);
            let (a, b) = (
                escape_at::<f32>(s, n_lag),
                escape_at::<f64>(other, lagged(other, 2.0)),
            );
            match input {
                "nhat_chord" => (u32::from(a.settled), u32::from(b.settled)),
                "e_rel" => (word(&a.unbound), word(&b.unbound)),
                _ => (
                    a.escaper.0 as u32 * 4 + a.escaper.1,
                    b.escaper.0 as u32 * 4 + b.escaper.1,
                ),
            }
        }
        other => panic!("{other} has no fork test here and is not named in NOT_FORK_TESTED"),
    }
}

/// The boundary states with a NaN or an infinity in each component of `(r, p)` in turn, for the finite-state test.
fn non_finite(base: &kernel::occupant::State<f32>) -> Vec<kernel::occupant::State<f32>> {
    let mut out = Vec::new();
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        for k in 0..12 {
            let mut s = *base;
            let v = if k < 6 {
                &mut s.r[k / 2][k % 2]
            } else {
                &mut s.p[(k - 6) / 2][k % 2]
            };
            *v = bad;
            out.push(s);
        }
    }
    out
}

/// The states `input` is fork-tested on: the boundary states, and for the finite-state test those with a non-finite
/// component too.
fn pool_of(input: &str) -> Vec<kernel::occupant::State<f32>> {
    let mut pool = boundary_states(512);
    if input == "sim_failed" {
        let bad = non_finite(&pool[0]);
        pool.extend(bad);
    }
    pool
}

/// The states at which `input`'s decision differs between the arms. With `skew` the f64 arm reads the next state: not
/// identical input, which every row must notice.
fn forks_at(input: &str, runtime: bool, skew: bool) -> (usize, usize) {
    let pool = pool_of(input);
    let n = (0..pool.len())
        .filter(|&i| {
            let other = &pool[if skew { (i + 1) % pool.len() } else { i }];
            let (a, b) = decide(input, &pool[i], other, runtime);
            a != b
        })
        .count();
    (n, pool.len())
}

fn check_fields(runtime: bool) {
    for field in FIELDS {
        let inputs = inputs_of(field);
        assert!(!inputs.is_empty(), "no listed input feeds {field}");
        let mut forks = 0;
        for input in inputs.iter().filter(|i| !NOT_FORK_TESTED.contains(&i.name)) {
            let (n, of) = forks_at(input.name, runtime, false);
            println!("{field}: input {} forks at {n} of {of} states", input.name);
            forks += n;
        }
        assert_eq!(forks, 0, "{field} forks at its inputs");
    }
}

#[test]
fn descriptor_input_forks() {
    check_fields(false);
}

negative_control!(
    descriptor_input_forks,
    "the runtime-pow substep count feeding saturated forks at its input",
    expected = "forks at its inputs",
    check_fields(true)
);

/// A row that cannot fork guards nothing: with the f64 arm reading another state, the collision and finite-state rows
/// (and the others) must each find a fork.
fn check_rows_bite(skew: bool) {
    for input in ["d2", "collision", "sim_failed", "n_sub_bucket", "e_rel"] {
        let (n, of) = forks_at(input, false, skew);
        println!("{input}: {n} of {of} forks with the arms on other states: {skew}");
        assert!(n >= 1, "the {input} row finds no fork");
    }
}

#[test]
fn descriptor_input_rows_bite() {
    check_rows_bite(true);
}

negative_control!(
    descriptor_input_rows_bite,
    "with both arms on the same state, no row finds a fork",
    expected = "row finds no fork",
    check_rows_bite(false)
);

/// The `saturated` bit, each arm's own bucket packed (the input level) and each bucket packed and read back (the packing
/// level), and the forks of each.
fn forks_by_level(runtime: bool) -> (usize, usize) {
    let (_, params, _) = app_key();
    let (mut input_level, mut packing_level) = (0, 0);
    for s in boundary_states(512) {
        let (a, b) = decide("n_sub_bucket", &s, &s, runtime);
        let pack = |n| pack_decisions(n, params.n_max, false, 0);
        input_level += usize::from(pack(a) != pack(b));
        // The pack read back: a pack that corrupts the field, whatever fed it, shows here.
        let read = |n| kernel::payload::roundtrip::PackedA::unpack(pack(n)).saturated;
        packing_level += usize::from(read(a) != (a == params.n_max))
            + usize::from(read(b) != (b == params.n_max));
    }
    println!(
        "saturated: {input_level} forks at the input level, {packing_level} at the packing level"
    );
    (input_level, packing_level)
}

fn check_packing_level(runtime: bool) {
    let (input_level, packing_level) = forks_by_level(runtime);
    assert!(input_level >= 1, "the input level finds no fork");
    assert_eq!(packing_level, 0, "the packing level reads a fork");
}

#[test]
fn descriptor_input_forks_packing_level() {
    check_packing_level(true);
}

negative_control!(
    descriptor_input_forks_packing_level,
    "with the written form feeding it, the input level finds no fork either",
    expected = "the input level finds no fork",
    check_packing_level(false)
);

/// Each field of the field-view table is shown by a view that reads it.
mod fields_shown {
    use engine::synthetic::Synthetic;
    use kernel::payload::{ICDescriptor, STATE_ESCAPE, STATE_SIM_FAILED};
    use render::present::{self, Rgb};
    use render::raster::Grid;
    use validation::golden_scene::{appended, row_scene, Colouring, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    /// The registry entry `id`'s WGSL; panics naming `id` if the catalogue has no such view.
    fn source(id: &str) -> String {
        render::registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("the catalogue has no view `{id}`"))
            .source
    }

    /// Asserts that the view `id` reads `read` (e.g. `ctx.ic.q_mass`) outside its comments.
    fn reads(id: &str, read: &str) {
        let code: String = source(id)
            .lines()
            .map(|l| l.split("//").next().unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            code.contains(read),
            "the view `{id}` does not read `{read}`"
        );
    }

    fn rgb(p: [f32; 4]) -> Rgb {
        [p[0], p[1], p[2]].map(f64::from)
    }

    fn is_hatch(image: &[[f32; 4]], width: u32, (x, y): (u32, u32)) -> bool {
        let want = present::debug_invalid([f64::from(x) + 0.5, f64::from(y) + 0.5]);
        rgb(image[(y * width + x) as usize])
            .iter()
            .zip(&want)
            .all(|(a, b)| (a - b).abs() <= 1e-5)
    }

    /// The view `id` as a scene's colouring: its WGSL with its header's defaults, or `params` over them.
    fn view(id: &str, params: &[(&str, f64)]) -> Colouring {
        Colouring::Probe(
            source(id),
            params
                .iter()
                .map(|(n, v)| ((*n).to_owned(), vec![*v]))
                .collect(),
        )
    }

    /// Renders a two-quad row (one sample each, `e` ensemble copies) coloured by `colouring`, both samples first set by
    /// `base`, then sample 1 changed by `change`; asserts each tile shows data, not the hatch, at its first pixel, and that
    /// the two tiles differ there: the view shows what `change` changed. `what` names the case.
    fn check_moves(
        h: &GpuHarness,
        what: &str,
        colouring: Colouring,
        e: u32,
        base: &dyn Fn(&mut Synthetic, u32),
        change: &dyn Fn(&mut Synthetic),
    ) {
        let mut s: Scene =
            row_scene("descriptor row", 2, colouring).unwrap_or_else(|err| panic!("{err}"));
        let grid = Grid::new([2, 1], 1, e, 8).unwrap_or_else(|err| panic!("{err}"));
        s.set = Synthetic::flat(grid, 0);
        s.context.grid = grid;
        base(&mut s.set, 0);
        base(&mut s.set, 1);
        change(&mut s.set);
        let image = s
            .render(h.device(), h.queue())
            .unwrap_or_else(|err| panic!("{what}: {err}"));
        let (width, height) = s.size();
        // The first pixel of quad `q`'s tile, by the raster's own cell map (an ensemble's copies included).
        let first = |q: u32| {
            (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .find(|&(x, y)| grid.cell(x, y).quad == q)
                .unwrap_or_else(|| panic!("{what}: no pixel of quad {q}"))
        };
        let (p0, p1) = (first(0), first(1));
        for p in [p0, p1] {
            assert!(
                !is_hatch(&image, width, p),
                "{what}: the tile at {p:?} draws the hatch, not data"
            );
        }
        let (a, b) = (
            rgb(image[(p0.1 * width + p0.0) as usize]),
            rgb(image[(p1.1 * width + p1.0) as usize]),
        );
        assert!(
            a.iter().zip(&b).any(|(x, y)| (x - y).abs() > 1e-4),
            "{what}: the view does not change when only its field changes ({a:?} at both)"
        );
    }

    fn no_base(_: &mut Synthetic, _: u32) {}

    // ── ICDescriptor — all 12 (Part 6: `ctx.ic`) ───────────────────────────────────────────────────────────────────────

    /// The `ICDescriptor` member `name` of `d`, by its name.
    fn ic_field<'a>(d: &'a mut ICDescriptor, name: &str) -> &'a mut f32 {
        match name {
            "m0" => &mut d.m0,
            "m1" => &mut d.m1,
            "m2" => &mut d.m2,
            "q_mass" => &mut d.q_mass,
            "rho_mag" => &mut d.rho_mag,
            "lambda_mag" => &mut d.lambda_mag,
            "rho_ratio" => &mut d.rho_ratio,
            "rho_angle" => &mut d.rho_angle,
            "K_0" => &mut d.K_0,
            "V_0" => &mut d.V_0,
            "virial_ratio" => &mut d.virial_ratio,
            "r_min_pair_0" => &mut d.r_min_pair_0,
            other => panic!("`{other}` is no ICDescriptor field Part 6 names"),
        }
    }

    /// The ledger's `ICDescriptor` data members, its padding and tail left out.
    fn ic_members() -> Vec<&'static str> {
        ledger::payload::structs()
            .into_iter()
            .find(|s| s.name == "ICDescriptor")
            .expect("the ledger's ICDescriptor")
            .members
            .iter()
            .map(|m| m.name)
            .filter(|n| !n.starts_with('_'))
            .collect()
    }

    /// Checks each `ICDescriptor` member: a view `debug/generated/<m>` reads `ctx.ic.<m>`, and moves when `moved(m)`, the
    /// member changed in sample 1, changes (0.3 to 0.7 for each, all set to 0.5 first).
    fn check_ic(moved: fn(&str) -> &str) {
        let members = ic_members();
        assert_eq!(
            members.len(),
            12,
            "Part 6 names all 12 ICDescriptor fields; the ledger has {members:?}"
        );
        let h = gpu();
        for m in members {
            let id = format!("debug/generated/{m}");
            reads(&id, &format!("ctx.ic.{m}"));
            let other = moved(m);
            check_moves(
                &h,
                &id,
                view(&id, &[]),
                0,
                &|set, i| {
                    for f in ic_members() {
                        *ic_field(set.ic(i), f) = 0.5;
                    }
                    *ic_field(set.ic(i), other) = 0.3;
                },
                &|set| *ic_field(set.ic(1), other) = 0.7,
            );
        }
    }

    #[test]
    fn icdescriptor_all_12_shown() {
        check_ic(|m| m);
    }

    negative_control!(
        icdescriptor_all_12_shown,
        "q_mass's view checked with only rho_mag changed",
        expected = "debug/generated/q_mass: the view does not change",
        check_ic(|m| if m == "q_mass" { "rho_mag" } else { m })
    );

    // ── SimState scalars (Part 6: `ctx.sample`) ──────────────────────────────────────────────────────────────────────

    /// A sample at tick 1000, 8 landings, the shadow `δ₀` from the state, so its `ftle` and `diffusion` are valid and
    /// on their views' default ranges.
    fn stepped(set: &mut Synthetic, i: u32) {
        let mut sh = [[0.0f32; 2]; 3];
        sh[0][0] = 1e-6;
        set.sample(i).times(1000, 0).S(1.0).C_ty(0.1).r_sh(sh);
    }

    /// One scalar's case: its field, and the change to sample 1 that moves it (from [`stepped`]).
    type Case = (&'static str, fn(&mut Synthetic));

    /// Part 6's `SimState` scalars row, each with a change of it alone.
    const SCALARS: [Case; 14] = [
        ("d_min", |s| {
            s.sample(0).d_min(0.25);
            s.sample(1).d_min(2.0);
        }),
        ("ftle", |s| {
            s.sample(1).S(5.0);
        }),
        // `C_tt(8)` at `h = Δ_sync` is 0.65625: slopes 0.15 and 0.76, inside the view's default range.
        ("diffusion", |s| {
            s.sample(1).C_ty(0.5);
        }),
        ("dE_max", |s| {
            s.sample(0).drift_max(1e-6, 1e-6);
            s.sample(1).drift_max(1e-3, 1e-6);
        }),
        ("dLz_max", |s| {
            s.sample(0).drift_max(1e-6, 1e-6);
            s.sample(1).drift_max(1e-6, 1e-3);
        }),
        ("E_0", |s| {
            s.sample(0).E_0(-1.5);
            s.sample(1).E_0(-0.5);
        }),
        ("Lz_0", |s| {
            s.sample(0).Lz_0(-0.5);
            s.sample(1).Lz_0(0.5);
        }),
        ("S", |s| {
            s.sample(1).S(5.0);
        }),
        ("theta", |s| {
            s.sample(1).theta(2.0);
        }),
        ("mean_y", |s| {
            s.sample(0).mean_y(-0.5);
            s.sample(1).mean_y(0.5);
        }),
        ("C_ty", |s| {
            s.sample(1).C_ty(-1.0);
        }),
        ("closure_min", |s| {
            s.sample(0).closure_min(0.01);
            s.sample(1).closure_min(0.5);
        }),
        ("closure_step", |s| {
            s.sample(0).closure_step(10);
            s.sample(1).closure_step(50);
        }),
        ("total_substeps", |s| {
            // The view's declared range is the whole u32, [0, 2³² − 1], its default not auto.
            s.sample(0).total_substeps(1000);
            s.sample(1).total_substeps(3_000_000_000);
        }),
    ];

    /// Checks each of `cases`' fields: `debug/generated/<field>` reads `ctx.sample.<field>` and moves under its change.
    fn check_scalars(cases: &[Case]) {
        let h = gpu();
        for &(field, change) in cases {
            let id = format!("debug/generated/{field}");
            reads(&id, &format!("ctx.sample.{field}"));
            check_moves(&h, &id, Colouring::View(field), 0, &stepped, &change);
        }
    }

    #[test]
    fn simstate_scalars_shown() {
        check_scalars(&SCALARS);
    }

    negative_control!(
        simstate_scalars_shown,
        "the mean_y view checked with only E_0 changed",
        expected = "debug/generated/mean_y: the view does not change",
        check_scalars(&[("mean_y", |s| {
            s.sample(1).E_0(-0.5);
        })])
    );

    // ── sample_descriptor sub-fields (Part 6: the unpack layer) ──────────────────────────────────────────────────────

    /// A sample escaped (so `detail` has a meaning, payload §2) whose word holds two symbols, `a` then `b`, so
    /// `last_symbol` is meaningful too.
    fn worded(set: &mut Synthetic, i: u32) {
        let (w, _) = appended(&[0, 2]);
        set.sample(i)
            .word_raw(w)
            .state(STATE_ESCAPE)
            .detail(0)
            .last_symbol(2);
    }

    const SUBFIELDS: [Case; 5] = [
        ("state", |s| {
            s.sample(1).state(STATE_SIM_FAILED);
        }),
        ("detail", |s| {
            s.sample(1).detail(1);
        }),
        ("saturated", |s| {
            s.sample(1).saturated(true);
        }),
        ("dmin_pair", |s| {
            s.sample(1).dmin_pair(2);
        }),
        ("last_symbol", |s| {
            let (w, _) = appended(&[0, 3]);
            s.sample(1).word_raw(w).last_symbol(3);
        }),
    ];

    fn check_subfields(cases: &[Case]) {
        let h = gpu();
        for &(field, change) in cases {
            let id = format!("debug/generated/{field}");
            reads(&id, &format!("ctx.sample.{field}"));
            check_moves(&h, &id, Colouring::View(field), 0, &worded, &change);
        }
    }

    #[test]
    fn sample_descriptor_subfields_shown() {
        check_subfields(&SUBFIELDS);
    }

    negative_control!(
        sample_descriptor_subfields_shown,
        "the dmin_pair view checked with only saturated changed",
        expected = "debug/generated/dmin_pair: the view does not change",
        check_subfields(&[("dmin_pair", |s| {
            s.sample(1).saturated(true);
        })])
    );

    // ── times and derived (Part 6: the unpack/derive layer) ──────────────────────────────────────────────────────────

    /// The `times` row: each view, what it reads, and a change to sample 1 that moves it.
    type Derived = (&'static str, &'static str, fn(&mut Synthetic));

    const TIMES: [Derived; 5] = [
        ("debug/generated/t_end_step", "ctx.sample.t_end_step", |s| {
            s.sample(0).times(100, 10);
            s.sample(1).times(600, 10);
        }),
        (
            "debug/generated/t_dmin_step",
            "ctx.sample.t_dmin_step",
            |s| {
                s.sample(0).times(100, 10);
                s.sample(1).times(100, 60);
            },
        ),
        // ⌊|θ̃|/2π⌋: 0 at θ̃ = 1, 2 at θ̃ = 13.
        ("debug/derived/orbit_count", "ctx.sample.theta", |s| {
            s.sample(0).theta(1.0);
            s.sample(1).theta(13.0);
        }),
        // θ̃ < 0.
        ("debug/derived/retrograde", "ctx.sample.theta", |s| {
            s.sample(0).theta(1.0);
            s.sample(1).theta(-1.0);
        }),
        // ⌊log₂ total_substeps⌋: 1 at 3, 2 at 4.
        (
            "debug/derived/total_substeps_log2",
            "ctx.sample.total_substeps_log2",
            |s| {
                s.sample(0).total_substeps(3);
                s.sample(1).total_substeps(4);
            },
        ),
    ];

    fn check_times(cases: &[Derived]) {
        let h = gpu();
        for &(id, read, change) in cases {
            reads(id, read);
            check_moves(&h, id, view(id, &[]), 0, &no_base, &change);
        }
    }

    #[test]
    fn times_and_derived_shown() {
        check_times(&TIMES);
    }

    negative_control!(
        times_and_derived_shown,
        "total_substeps_log2 checked across 4 and 7, one octave, so ⌊log₂⌋ is 2 at both",
        expected = "debug/derived/total_substeps_log2: the view does not change",
        check_times(&[(
            "debug/derived/total_substeps_log2",
            "ctx.sample.total_substeps_log2",
            |s| {
                s.sample(0).total_substeps(4);
                s.sample(1).total_substeps(7);
            },
        )])
    );

    // ── Quad fields — all 9 (Part 6: `ctx.quad`) ─────────────────────────────────────────────────────────────────────

    /// Part 6's 9 quad fields: the view, the `ctx.quad` member it reads, the `RenderQuad` member (dd_generation_root
    /// §3.7a) behind it, and its two values, quad 0's then quad 1's.
    type QuadCase = (&'static str, &'static str, &'static str, Val, Val);

    #[derive(Clone, Copy)]
    enum Val {
        U(u32),
        F(f32),
    }

    const QUAD_FIELDS: [QuadCase; 9] = [
        (
            "debug/s_depth",
            "ctx.quad.depth",
            "quad_depth",
            Val::U(0),
            Val::U(1),
        ),
        (
            "debug/s_state",
            "ctx.quad.state",
            "quad_state",
            Val::U(0),
            Val::U(3),
        ),
        (
            "debug/s_coherence",
            "ctx.quad.coherence",
            "coherence_score",
            Val::F(0.2),
            Val::F(0.8),
        ),
        (
            "debug/s_impurity",
            "ctx.quad.impurity",
            "outcome_impurity",
            Val::F(0.2),
            Val::F(0.8),
        ),
        (
            "debug/s_spread",
            "ctx.quad.spread",
            "ensemble_spread",
            Val::F(0.2),
            Val::F(0.8),
        ),
        (
            "debug/s_suspect",
            "ctx.quad.suspect_frac",
            "suspect_fraction",
            Val::F(0.2),
            Val::F(0.8),
        ),
        (
            "debug/s_priority",
            "ctx.quad.priority",
            "priority_score",
            Val::F(0.2),
            Val::F(0.8),
        ),
        (
            "debug/s_cache_age",
            "ctx.quad.cache_age",
            "cache_age",
            Val::U(0),
            Val::U(1),
        ),
        (
            "debug/s_ancestor_gap",
            "ctx.quad.ancestor_gap",
            "ancestor_gap",
            Val::U(0),
            Val::U(1),
        ),
    ];

    fn set_quad(set: &mut Synthetic, q: u32, member: &str, v: Val) {
        let mut quad = set.quad(q);
        match v {
            Val::U(u) => quad.u32(member, u),
            Val::F(f) => quad.f32(member, f),
        }
        .unwrap_or_else(|e| panic!("{e}"));
    }

    fn check_quads(cases: &[QuadCase]) {
        let h = gpu();
        for &(id, read, member, a, b) in cases {
            reads(id, read);
            check_moves(
                &h,
                id,
                view(id, &[]),
                1,
                &|set, q| set_quad(set, q, member, a),
                &|set| set_quad(set, 1, member, b),
            );
        }
    }

    #[test]
    fn quad_fields_all_9_shown() {
        check_quads(&QUAD_FIELDS);
    }

    negative_control!(
        quad_fields_all_9_shown,
        "the coherence view checked with only outcome_impurity changed",
        expected = "debug/s_coherence: the view does not change",
        check_quads(&[(
            "debug/s_coherence",
            "ctx.quad.coherence",
            "outcome_impurity",
            Val::F(0.2),
            Val::F(0.8),
        )])
    );
}

/// The descriptor's `rho_angle` is read from the configuration block's own vectors.
mod rho_angle {
    use std::path::{Path, PathBuf};

    use kernel::chart::invariant::WarpReal;
    use kernel::chart::{
        BurrauThetaK, ChartDecode, EuclidPlane, InvariantLE, InvariantLK, Latent, MassSimplex,
        ShapeMap, ShapeSphere,
    };
    use kernel::decode::descriptor::describe;
    use kernel::decode::Ic;
    use kernel::generated::links::{Defaults, LinkReal};
    use kernel::payload::{ICDescriptorOf, PayloadReal};
    use kernel::real::Real;
    use kernel::stage::decode::{sample_with, UniformChart};
    use render::presets::DecodeChart;
    use validation::decode_preset as dp;
    use validation::negative_control;

    // ── The widths and §3.6's cases, written here ───────────────────────────────────────────────────────────────────────

    trait W:
        LinkReal + PayloadReal + WarpReal + From<f32> + Copy + PartialEq + std::fmt::Debug + 'static
    {
        const LABEL: &'static str;
        /// `π̂`, §3.2's image of π.
        const PI_HAT: Self;
        fn of(x: f64) -> Self;
        fn f(self) -> f64;
        fn bits(self) -> u64;
        fn nil() -> Self;
        /// `atan2(y, x)`: `Real::arctangent2`, at f32 the backend's own, unchanged, and at f64 the pinned libm's.
        fn angle2(y: Self, x: Self) -> Self;
    }

    impl W for f32 {
        const LABEL: &'static str = "f32";
        // f32's nearest π, 0x40490fdb, lies above π; rounded toward zero it is the value below.
        const PI_HAT: f32 = f32::from_bits(0x4049_0fda);
        fn of(x: f64) -> Self {
            x as f32
        }
        fn f(self) -> f64 {
            f64::from(self)
        }
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
        fn nil() -> Self {
            0.0
        }
        fn angle2(y: Self, x: Self) -> Self {
            Real::arctangent2(y, x)
        }
    }

    impl W for f64 {
        const LABEL: &'static str = "f64";
        const PI_HAT: f64 = std::f64::consts::PI;
        fn of(x: f64) -> Self {
            x
        }
        fn f(self) -> f64 {
            self
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
        fn nil() -> Self {
            0.0
        }
        fn angle2(y: Self, x: Self) -> Self {
            Real::arctangent2(y, x)
        }
    }

    /// dd_decoder §3.6's `rho_angle` of `ρ̃ = r`, `λ̃ = l`, case by case.
    fn case_angle<R: W>(r: [R; 2], l: [R; 2]) -> R {
        let cross = r[0] * l[1] - r[1] * l[0];
        let dot = r[0] * l[0] + r[1] * l[1];
        let zero = R::nil();
        if cross == zero {
            return if dot < zero { R::PI_HAT } else { zero };
        }
        let a = R::angle2(cross, dot);
        if a > R::PI_HAT || a <= zero - R::PI_HAT {
            R::PI_HAT
        } else {
            a
        }
    }

    /// The positions' Jacobi vectors `ρ = r₁ − r₀`, `λ = r₂ − (m₀r₀ + m₁r₁)/M₀₁`, the form the pole fix replaced (the controls).
    #[cfg(feature = "controls")]
    fn positional<R: W>(ic: &Ic<R>) -> ([R; 2], [R; 2]) {
        let [m0, m1, _] = ic.m;
        let [r0, r1, r2] = ic.r;
        let m01 = m0 + m1;
        let inner = [0, 1].map(|k| (m0 * r0[k] + m1 * r1[k]) / m01);
        (
            [r1[0] - r0[0], r1[1] - r0[1]],
            [r2[0] - inner[0], r2[1] - inner[1]],
        )
    }

    /// Which expectation: the fixed decode's, or a control's.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Expect {
        /// `Φ`'s `(ρ̃, λ̃)`, the configuration block's.
        Phi,
        /// The positions' Jacobi vectors (control).
        #[cfg(feature = "controls")]
        Positional,
        /// `Φ`'s vectors, `λ̃` mirrored in `ρ̃`'s axis (control).
        #[cfg(feature = "controls")]
        Mirrored,
    }

    fn expected<R: W>(expect: Expect, rho_t: [R; 2], lambda_t: [R; 2], _ic: &Ic<R>) -> R {
        match expect {
            Expect::Phi => case_angle(rho_t, lambda_t),
            #[cfg(feature = "controls")]
            Expect::Positional => {
                let (r, l) = positional(_ic);
                case_angle(r, l)
            }
            #[cfg(feature = "controls")]
            Expect::Mirrored => {
                // λ̃ reflected in ρ̃'s direction: λ̃' = 2(λ̃·ρ̂)ρ̂ − λ̃, formed in f64.
                let (r, l) = (rho_t.map(W::f), lambda_t.map(W::f));
                let n = r[0] * r[0] + r[1] * r[1];
                let s = 2.0 * (l[0] * r[0] + l[1] * r[1]) / n;
                case_angle(rho_t, [R::of(s * r[0] - l[0]), R::of(s * r[1] - l[1])])
            }
        }
    }

    fn words<R: W>(d: &ICDescriptorOf<R>) -> [R; 12] {
        [
            d.m0,
            d.m1,
            d.m2,
            d.q_mass,
            d.rho_mag,
            d.lambda_mag,
            d.rho_ratio,
            d.rho_angle,
            d.K_0,
            d.V_0,
            d.virial_ratio,
            d.r_min_pair_0,
        ]
    }

    const NAMES: [&str; 12] = [
        "m0",
        "m1",
        "m2",
        "q_mass",
        "rho_mag",
        "lambda_mag",
        "rho_ratio",
        "rho_angle",
        "K_0",
        "V_0",
        "virial_ratio",
        "r_min_pair_0",
    ];
    const RHO_ANGLE: usize = 7;

    // ── Every chart ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// One point of `chart` at width `R`, against `expect`.
    fn check_point<C, R>(chart: &C, uv: [f32; 2], expect: Expect, who: &str)
    where
        C: ChartDecode<Param = f32>,
        R: W,
    {
        let (u, v) = (<R as From<f32>>::from(uv[0]), <R as From<f32>>::from(uv[1]));
        let at = format!("{who} at {uv:?}, {}", R::LABEL);
        let d = chart.decode_at::<Defaults, R>(u, v);
        let want = expected(expect, d.config.rho_t, d.config.lambda_t, &d.ic);
        let off = sample_with::<C, Defaults, R>(chart, u, v, None);
        let v0 = off.descriptor.V_0.f();
        let target = if v0.is_finite() {
            R::of(v0 + 0.25 * v0.abs().max(1.0))
        } else {
            R::of(0.0)
        };
        let on = sample_with::<C, Defaults, R>(chart, u, v, Some(target));
        for (name, desc) in [
            ("chart decode's", &d.descriptor),
            ("decode stage's, η_E off,", &off.descriptor),
            ("decode stage's, η_E on,", &on.descriptor),
        ] {
            let got = desc.rho_angle;
            assert!(
                got.bits() == want.bits(),
                "{at}: the {name} rho_angle {got:?} is not §3.6's angle of Φ's (ρ̃, λ̃), {want:?}"
            );
        }
        for (name, out) in [("η_E off", &off), ("η_E on", &on)] {
            let have = words(&out.descriptor);
            let positional = words(&describe(&out.ic));
            for k in (0..12).filter(|k| *k != RHO_ANGLE) {
                assert!(
                    have[k].bits() == positional[k].bits(),
                    "{at}, {name}: {} {:?} is not its positional form {:?} of the stored (m, r, p)",
                    NAMES[k],
                    have[k],
                    positional[k]
                );
            }
        }
        assert!(
            on.descriptor.rho_angle.bits() == off.descriptor.rho_angle.bits(),
            "{at}: η_E moved rho_angle"
        );
    }

    fn lattice() -> Vec<[f32; 2]> {
        let mut out = vec![[0.5, 0.5]];
        for j in 0..9 {
            for i in 0..9 {
                out.push([(i as f32 + 0.5) / 9.0, (j as f32 + 0.5) / 9.0]);
            }
        }
        out
    }

    fn check_chart<C: UniformChart>(which: DecodeChart, expect: Expect) {
        let chart = C::from_uniform(&dp::uniforms(which).chart);
        for uv in lattice() {
            check_point::<C, f32>(&chart, uv, expect, &format!("{which:?}"));
            check_point::<C, f64>(&chart, uv, expect, &format!("{which:?}"));
        }
    }

    fn check_charts(expect: Expect) {
        for which in DecodeChart::ALL {
            match which {
                DecodeChart::Latent => check_chart::<Latent<f32>>(which, expect),
                DecodeChart::ShapeSphere => check_chart::<ShapeSphere<f32>>(which, expect),
                DecodeChart::InvariantLE => check_chart::<InvariantLE<f32>>(which, expect),
                DecodeChart::InvariantLK => check_chart::<InvariantLK<f32>>(which, expect),
                DecodeChart::MassSimplex => check_chart::<MassSimplex<f32>>(which, expect),
                DecodeChart::EuclidPlane => check_chart::<EuclidPlane<f32>>(which, expect),
                DecodeChart::BurrauThetaK => check_chart::<BurrauThetaK<f32>>(which, expect),
                DecodeChart::ThirdBody => {
                    check_chart::<kernel::chart::ThirdBody<f32>>(which, expect)
                }
                DecodeChart::SuvakovPlane => {
                    check_chart::<kernel::chart::SuvakovPlane<f32>>(which, expect)
                }
                DecodeChart::BurrauLattice => {
                    check_chart::<kernel::chart::BurrauLattice<f32>>(which, expect)
                }
                DecodeChart::JacobiAc => check_chart::<kernel::chart::JacobiAc<f32>>(which, expect),
            }
        }
    }

    #[test]
    fn rho_angle_is_phis_on_every_chart() {
        check_charts(Expect::Phi);
    }

    negative_control!(
        rho_angle_is_phis_on_every_chart,
        "rho_angle expected from the positions' Jacobi vectors must be found",
        expected = "is not §3.6's angle of Φ's",
        check_charts(Expect::Positional)
    );

    negative_control!(
        rho_angle_is_phis_on_every_chart_mirror,
        "rho_angle expected with λ̃ mirrored must be found",
        expected = "is not §3.6's angle of Φ's",
        check_charts(Expect::Mirrored)
    );

    // ── The λ̃ = 0 pole ─────────────────────────────────────────────────────────────────────────────────────────────────

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The decode factor, in f32 eps.
    fn factor() -> f64 {
        validation::gate::config(&root(), "decode-f32-eps")
            .expect("decode-f32-eps's gate.json")
            .threshold
            .value
    }

    /// The shape sphere on its exponential map at the point `n0` (at `(½, ½)`), phase `phase`, else the held parameters.
    fn sphere(n0: [f32; 3], phase: f32) -> ShapeSphere<f32> {
        let held = ShapeSphere::<f32>::from_uniform(&dp::uniforms(DecodeChart::ShapeSphere).chart);
        ShapeSphere {
            map: ShapeMap::Exponential,
            n0,
            e1: [0.0, 1.0, 0.0],
            e2: [0.0, 0.0, 1.0],
            phase,
            ..held
        }
    }

    const PHASES: [f32; 3] = [0.0, 0.3, 2.0];

    /// The f64 angle of `Φ`'s vectors at `c`'s `(½, ½)`, §3.6's cases on the f64 decode's configuration block.
    fn phi64(c: &ShapeSphere<f32>) -> f64 {
        let k = c.decode_at::<Defaults, f64>(0.5, 0.5).config;
        case_angle(k.rho_t, k.lambda_t)
    }

    fn check_pole(expect: Expect) {
        for phase in PHASES {
            for zeros in [[0.0f32, 0.0], [0.0, -0.0], [-0.0, 0.0], [-0.0, -0.0]] {
                let c = sphere([1.0, zeros[0], zeros[1]], phase);
                let at = format!("n₀ = {:?}, φ_f = {phase}", c.n0);
                let d32 = c.decode_at::<Defaults, f32>(0.5, 0.5);
                let d64 = c.decode_at::<Defaults, f64>(0.5, 0.5);
                assert!(
                    d32.config.lambda_t.iter().all(|x| *x == 0.0)
                        && d64.config.lambda_t.iter().all(|x| *x == 0.0),
                    "{at}: Φ's λ̃ is not 0, the pole is not reached"
                );
                let want32 = expected(expect, d32.config.rho_t, d32.config.lambda_t, &d32.ic);
                let want64 = expected(expect, d64.config.rho_t, d64.config.lambda_t, &d64.ic);
                for e in [None, Some(0.0)] {
                    let o32 = sample_with::<_, Defaults, f32>(&c, 0.5, 0.5, e.map(|x| x as f32));
                    let o64 = sample_with::<_, Defaults, f64>(&c, 0.5, 0.5, e);
                    assert!(
                    o32.descriptor.rho_angle.to_bits() == want32.to_bits()
                        && o64.descriptor.rho_angle.to_bits() == want64.to_bits(),
                    "{at}, E* {e:?}: rho_angle ({:?}, {:?}) at the λ̃ = 0 pole is not §3.6's angle of Φ's (ρ̃, λ̃)",
                    o32.descriptor.rho_angle,
                    o64.descriptor.rho_angle
                );
                    assert_eq!(
                        (
                            o32.descriptor.rho_angle.to_bits(),
                            o64.descriptor.rho_angle.to_bits()
                        ),
                        (0, 0),
                        "{at}, E* {e:?}: rho_angle at the λ̃ = 0 pole is not the constant +0"
                    );
                }
            }
        }
        let f = factor();
        let tau = std::f64::consts::TAU;
        for phase in PHASES {
            for k in 0..=8 {
                let e = 10f32.powi(-12 + k);
                for eps in [e, -e] {
                    for n0 in [[1.0, eps, 0.0], [1.0, 0.0, eps]] {
                        let c = sphere(n0, phase);
                        let d = c.decode_at::<Defaults, f32>(0.5, 0.5);
                        let want = expected(expect, d.config.rho_t, d.config.lambda_t, &d.ic);
                        let got = sample_with::<_, Defaults, f32>(&c, 0.5, 0.5, None)
                            .descriptor
                            .rho_angle;
                        assert!(
                        got.to_bits() == want.to_bits(),
                        "n₀ = {n0:?}, φ_f = {phase}: rho_angle {got:e} is not §3.6's angle of Φ's (ρ̃, λ̃), {want:e}"
                    );
                        let truth = phi64(&c);
                        let diff = (f64::from(got) - truth).rem_euclid(tau);
                        let diff = diff.min(tau - diff);
                        let err = diff / (f64::from(f32::EPSILON) * truth.abs().max(1.0));
                        assert!(
                        err <= f,
                        "n₀ = {n0:?}, φ_f = {phase}: the f32 rho_angle {got:e} is {err} eps from Φ's f64 angle \
                         {truth:e}, over the decode factor {f}"
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn rho_angle_at_and_near_the_lambda_pole() {
        check_pole(Expect::Phi);
    }

    negative_control!(
        rho_angle_at_and_near_the_lambda_pole,
        "rho_angle expected from the positions' Jacobi vectors at the pole must be found",
        expected = "is not §3.6's angle of Φ's",
        check_pole(Expect::Positional)
    );
}
