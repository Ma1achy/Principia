//! The evidence behind the drift thresholds and the `lin` range (TASK-M3-05; R-71, R-381, R-382; REQ-INT-085,
//! REQ-TOOL-150), measured through `validation::drift` on dd_integrator §5's test 2 and test 7, each occupant at f32 and
//! f64. Each test prints its table, with `--nocapture`, for the human's confirmation at the M3 gate:
//! - `drift_thresholds_proposal`: on test 2 Euler lights both predicates and no symplectic occupant lights either; on
//!   test 7 no symplectic occupant lights L_z. Test 7's energy spike and RK4 are recorded, not criteria. The measured
//!   populations are the register's.
//! - `drift_lin_range_proposal`: at the proposed `R`, Euler's and RK4's final drifts on test 2 are distinct 8-bit sRGB
//!   pixels, neither `c−` nor `c+`. The symplectic occupants may read `c0`, and test 7's drifts may saturate; both
//!   recorded, beside the default `symlog` view.
//!
//! **Domain** (pitfalls §10): the two fixtures, at the default sim key, on this platform's CPU; the GPU's f32 stands on
//! CPU-f32, as REQ-INT-030 has it.

#[cfg(feature = "controls")]
use kernel::occupant::euler::Euler;
#[cfg(feature = "controls")]
use kernel::occupant::kdk::Kdk;
use ledger::constants::{
    ConstantBuilder, Population, RelativeBasis, DRIFT_LIN_R_E, DRIFT_LIN_R_LZ,
    SUSPECT_ENERGY_THRESHOLD, SUSPECT_LZ_THRESHOLD,
};
use render::present::{self, DRIFT_LIN, DRIFT_SYMLOG};
use validation::drift::{self, Drifts, Fixture, Measured, EPS_DEFAULT};
use validation::negative_control;

const SYMPLECTIC: [&str; 3] = ["KDK", "Yoshida-4", "Yoshida-6"];

/// How far a measured population's end may sit from the register's, relatively: its figures are five digits, and a
/// libm's rounding moves a long f32 run's latch a little.
const REGISTER_TOL: f64 = 0.05;

/// The relative energy drift the stored latches give, which the energy predicate compares.
fn relative(d: &Drifts) -> f64 {
    d.de_max_stored / EPS_DEFAULT.max(f64::from(d.e_0_stored).abs())
}

fn runs(m: &Measured) -> [(&'static str, &Drifts); 2] {
    [("f32", &m.f32), ("f64", &m.f64)]
}

fn occupant<'a>(table: &'a [Measured], name: &str) -> &'a Measured {
    table
        .iter()
        .find(|m| m.occupant == name)
        .unwrap_or_else(|| panic!("no occupant `{name}`"))
}

/// Checks the criteria of REQ-INT-085 and R-382 at the thresholds `tau_e` and `tau_l`.
fn check_thresholds(test2: &[Measured], test7: &[Measured], tau_e: f64, tau_l: f64) {
    for (precision, d) in runs(occupant(test2, "Euler")) {
        assert!(
            relative(d) > tau_e,
            "Euler at {precision} doesn't light SUSPECT_ENERGY on test 2"
        );
        assert!(
            d.dlz_max_stored > tau_l,
            "Euler at {precision} doesn't light SUSPECT_LZ on test 2"
        );
    }
    for name in SYMPLECTIC {
        for (precision, d) in runs(occupant(test2, name)) {
            assert!(
                relative(d) <= tau_e,
                "{name} at {precision} lights SUSPECT_ENERGY on test 2"
            );
            assert!(
                d.dlz_max_stored <= tau_l,
                "{name} at {precision} lights SUSPECT_LZ on test 2"
            );
        }
        for (precision, d) in runs(occupant(test7, name)) {
            assert!(
                d.dlz_max_stored <= tau_l,
                "{name} at {precision} lights SUSPECT_LZ on test 7"
            );
        }
    }
}

/// Checks that the register's population holds what was measured, its ends within [`REGISTER_TOL`].
fn check_population(p: &Population, measured: &[f64]) {
    assert_eq!(measured.len() as u64, p.count, "`{}`'s count", p.name);
    let hi = measured.iter().copied().fold(f64::MIN, f64::max);
    assert!(
        (hi - p.hi).abs() <= REGISTER_TOL * p.hi,
        "`{}`: the register's top is {}, measured {hi}",
        p.name,
        p.hi
    );
    if p.lo > 0.0 {
        let lo = measured.iter().copied().fold(f64::MAX, f64::min);
        assert!(
            (lo - p.lo).abs() <= REGISTER_TOL * p.lo,
            "`{}`: the register's bottom is {}, measured {lo}",
            p.name,
            p.lo
        );
    }
}

/// `c`'s gap populations.
fn gap(c: &ConstantBuilder) -> (Population, Population) {
    match c.relative_basis {
        Some(RelativeBasis::Gap { below, above, .. }) => (below, above),
        _ => panic!("`{}` isn't set from a gap", c.name),
    }
}

/// `read` of each of the named occupants' runs on each table.
fn values(tables: &[&[Measured]], names: &[&str], read: fn(&Drifts) -> f64) -> Vec<f64> {
    tables
        .iter()
        .flat_map(|t| names.iter().map(|n| *occupant(t, n)))
        .flat_map(|m| [read(&m.f32), read(&m.f64)])
        .collect()
}

fn print_table(fixture: &str, table: &[Measured], tau_e: f64, tau_l: f64) {
    println!("{fixture}: occupant, precision: relative stored δE, |ΔE_final|, max|ΔE|; ΔL_z final, max|ΔL_z| (stored); E lit, L_z lit");
    for m in table {
        for (precision, d) in runs(m) {
            println!(
                "  {:<9} {precision}: {:.4e} {:.4e} {:.4e}; {:.4e} {:.4e} ({:.4e}); {} {}",
                m.occupant,
                relative(d),
                d.de_final.abs(),
                d.de_max,
                d.dlz_final,
                d.dlz_max,
                d.dlz_max_stored,
                relative(d) > tau_e,
                d.dlz_max_stored > tau_l,
            );
        }
    }
}

#[test]
fn drift_thresholds_proposal() {
    let test2 = drift::measure(&drift::figure_eight());
    let test7 = drift::measure(&drift::close_encounter());
    let (tau_e, tau_l) = (
        SUSPECT_ENERGY_THRESHOLD.number(),
        SUSPECT_LZ_THRESHOLD.number(),
    );
    println!("proposed: τ_E = {tau_e:e} on relative δE, τ_L = {tau_l:e} on absolute ΔL_z");
    print_table("test 2", &test2, tau_e, tau_l);
    print_table("test 7", &test7, tau_e, tau_l);
    check_thresholds(&test2, &test7, tau_e, tau_l);

    let (below, above) = gap(&SUSPECT_ENERGY_THRESHOLD);
    check_population(&below, &values(&[&test2], &SYMPLECTIC, relative));
    check_population(&above, &values(&[&test2], &["Euler"], relative));
    let (below, above) = gap(&SUSPECT_LZ_THRESHOLD);
    let stored_lz = |d: &Drifts| d.dlz_max_stored;
    check_population(&below, &values(&[&test2, &test7], &SYMPLECTIC, stored_lz));
    check_population(&above, &values(&[&test2], &["Euler"], stored_lz));
}

/// A short run of Euler and KDK, for the controls: whatever the horizon, Euler drifts and KDK's round-off is finite.
#[cfg(feature = "controls")]
fn short(fixture: Fixture) -> Vec<Measured> {
    let fixture = Fixture {
        horizon: 1.0,
        ..fixture
    };
    let both = |occupant, profile, f32: Drifts, f64: Drifts| Measured {
        occupant,
        profile,
        f32,
        f64,
    };
    use kernel::occupant::Stepper;
    SYMPLECTIC
        .iter()
        .map(|n| {
            both(
                n,
                Kdk::profile(),
                drift::run::<Kdk, f32>(&fixture),
                drift::run::<Kdk, f64>(&fixture),
            )
        })
        .chain([both(
            "Euler",
            Euler::profile(),
            drift::run::<Euler, f32>(&fixture),
            drift::run::<Euler, f64>(&fixture),
        )])
        .collect()
}

negative_control!(
    drift_thresholds_proposal,
    "the proposal's criteria read against an energy threshold above Euler's drift",
    expected = "doesn't light SUSPECT_ENERGY on test 2",
    {
        let t = short(drift::figure_eight());
        check_thresholds(&t, &t, 1e30, SUSPECT_LZ_THRESHOLD.number());
    }
);

negative_control!(
    drift_thresholds_energy_over_euler,
    "an energy threshold above Euler's drift",
    expected = "doesn't light SUSPECT_ENERGY on test 2",
    {
        let t = short(drift::figure_eight());
        check_thresholds(&t, &t, 1e30, 1e30);
    }
);

negative_control!(
    drift_thresholds_lz_over_euler,
    "an L_z threshold above Euler's drift",
    expected = "doesn't light SUSPECT_LZ on test 2",
    {
        let t = short(drift::figure_eight());
        check_thresholds(&t, &t, 0.0, 1e30);
    }
);

negative_control!(
    drift_thresholds_energy_under_symplectic,
    "an energy threshold under the symplectic occupants' drift",
    expected = "lights SUSPECT_ENERGY on test 2",
    {
        let t = short(drift::figure_eight());
        check_thresholds(&t, &t, 0.0, 0.0);
    }
);

negative_control!(
    drift_thresholds_lz_under_symplectic,
    "an L_z threshold under the symplectic occupants' drift",
    expected = "lights SUSPECT_LZ on test 2",
    {
        let t = short(drift::figure_eight());
        // Above KDK's energy drift and under Euler's, so that the L_z check is the one reached.
        let tau_e =
            relative(&occupant(&t, "Euler").f32).min(relative(&occupant(&t, "Euler").f64)) / 2.0;
        check_thresholds(&t, &t, tau_e, 0.0);
    }
);

negative_control!(
    drift_thresholds_population,
    "a population whose top isn't what was measured",
    expected = "the register's top",
    check_population(
        &Population {
            name: "control",
            lo: 0.0,
            hi: 1.0,
            count: 1
        },
        &[2.0]
    )
);

/// The final drift of an energy or an `L_z` run.
fn final_energy(d: &Drifts) -> f64 {
    d.de_final
}

fn final_lz(d: &Drifts) -> f64 {
    d.dlz_final
}

/// A linear colour as the 8-bit sRGB pixel it shows.
fn pixel(c: [f64; 3]) -> [u8; 3] {
    c.map(|v| (present::linear_to_srgb(v) * 255.0).round() as u8)
}

fn lin_pixel(x: f64, r: f64) -> [u8; 3] {
    pixel(present::dbg_drift(
        x as f32,
        DRIFT_LIN,
        false,
        r,
        EPS_DEFAULT,
        [0.5, 0.5],
    ))
}

/// The default `symlog` view's pixel of the final drift `x`, without the neutral band: the band's half-width is the
/// final state's own rounding scale, `K + |V|` or `S` (render contract Part 5; R-928), which a run's record does not
/// keep, so a drift within it, which the view draws at `c0`, prints at its own place here.
fn symlog_pixel(x: f64, r: f64) -> [u8; 3] {
    pixel(present::dbg_drift(
        x as f32,
        DRIFT_SYMLOG,
        false,
        r,
        EPS_DEFAULT,
        [0.5, 0.5],
    ))
}

/// Checks REQ-TOOL-150's criterion on test 2's table at `r`: Euler's and RK4's final drifts, at each precision, are
/// distinct pixels, neither the saturated end.
fn check_lin_range(table: &[Measured], read: fn(&Drifts) -> f64, r: f64) {
    let [lo, _, hi] = present::DRIFT_DIVERGING_SRGB8;
    for (euler, rk4, precision) in [
        (
            read(&occupant(table, "Euler").f32),
            read(&occupant(table, "RK4").f32),
            "f32",
        ),
        (
            read(&occupant(table, "Euler").f64),
            read(&occupant(table, "RK4").f64),
            "f64",
        ),
    ] {
        let (a, b) = (lin_pixel(euler, r), lin_pixel(rk4, r));
        for c in [a, b] {
            assert!(
                c != lo && c != hi,
                "at {precision}, a final drift is saturated at R = {r}"
            );
        }
        assert_ne!(
            a, b,
            "at {precision}, Euler's and RK4's final drifts are one pixel at R = {r}"
        );
    }
}

fn print_lin(
    fixture: &str,
    field: &str,
    table: &[Measured],
    read: fn(&Drifts) -> f64,
    max: fn(&Drifts) -> f64,
    r: f64,
) {
    println!(
        "{fixture}, {field}, R = {r:e}: occupant, precision: final, max; lin pixel, symlog pixel (no band)"
    );
    for m in table {
        for (precision, d) in runs(m) {
            println!(
                "  {:<9} {precision}: {:.4e} {:.4e}; {:?} {:?}",
                m.occupant,
                read(d),
                max(d),
                lin_pixel(read(d), r),
                symlog_pixel(read(d), r),
            );
        }
    }
}

#[test]
fn drift_lin_range_proposal() {
    let test2 = drift::measure(&drift::figure_eight());
    let test7 = drift::measure(&drift::close_encounter());
    let (r_e, r_l) = (DRIFT_LIN_R_E.number(), DRIFT_LIN_R_LZ.number());
    let max_e = |d: &Drifts| d.de_max;
    let max_l = |d: &Drifts| d.dlz_max;
    print_lin("test 2", "energy_drift", &test2, final_energy, max_e, r_e);
    print_lin("test 2", "Lz_drift", &test2, final_lz, max_l, r_l);
    print_lin("test 7", "energy_drift", &test7, final_energy, max_e, r_e);
    print_lin("test 7", "Lz_drift", &test7, final_lz, max_l, r_l);
    check_lin_range(&test2, final_energy, r_e);
    check_lin_range(&test2, final_lz, r_l);
}

/// Euler and RK4 at a short horizon, for the controls.
#[cfg(feature = "controls")]
fn short_lin() -> Vec<Measured> {
    let fixture = Fixture {
        horizon: 1.0,
        ..drift::figure_eight()
    };
    drift::measure(&fixture)
}

negative_control!(
    drift_lin_range_proposal,
    "the proposal's criterion read against a range so wide that Euler and RK4 are one pixel",
    expected = "are one pixel",
    check_lin_range(&short_lin(), final_energy, 1e9)
);

negative_control!(
    drift_lin_range_too_wide,
    "a range so wide that Euler and RK4 are one pixel",
    expected = "are one pixel",
    check_lin_range(&short_lin(), final_energy, 1e9)
);

negative_control!(
    drift_lin_range_too_narrow,
    "a range so narrow that Euler's drift saturates",
    expected = "is saturated",
    check_lin_range(&short_lin(), final_energy, 1e-12)
);

/// `M`, `I` of an IC in the sim's units (integrator contract Part 5), and its centre of mass.
fn units(ic: &kernel::decode::Ic<f64>) -> (f64, f64, [f64; 2]) {
    let total: f64 = ic.m.iter().sum();
    let com = [0, 1].map(|k| (0..3).map(|i| ic.m[i] * ic.r[i][k]).sum::<f64>() / total);
    let inertia = (0..3)
        .map(|i| ic.m[i] * (ic.r[i][0].powi(2) + ic.r[i][1].powi(2)))
        .sum();
    (total, inertia, com)
}

/// Checks that `fixture` holds the sim's units and its centre of mass at the origin.
fn check_units(fixture: &Fixture) {
    let (total, inertia, com) = units(&fixture.ic);
    assert!(
        (total - 1.0).abs() < 1e-12,
        "`{}`: M = {total}",
        fixture.name
    );
    assert!(
        (inertia - 1.0).abs() < 1e-12,
        "`{}`: I = {inertia}",
        fixture.name
    );
    assert!(
        com.iter().all(|c| c.abs() < 1e-12),
        "`{}`: R_com = {com:?}",
        fixture.name
    );
}

#[test]
fn drift_fixtures_are_the_definitions() {
    let test2 = drift::figure_eight();
    let test7 = drift::close_encounter();
    check_units(&test2);
    check_units(&test7);
    assert_eq!(test2.horizon, drift::T_CAP);
    assert_eq!(test7.horizon, drift::T_DEFAULT);
    // The figure-eight's masses are equal; its L_z, zero; its shape, closed: one period on, about where it began.
    assert!(test2.ic.m.iter().all(|m| (m - 1.0 / 3.0).abs() < 1e-12));
    let lz: f64 = (0..3)
        .map(|i| test2.ic.r[i][0] * test2.ic.p[i][1] - test2.ic.r[i][1] * test2.ic.p[i][0])
        .sum();
    assert!(lz.abs() < 1e-7, "L_z = {lz}");
    // Test 7's pericentre, above r_sub = 0.05, and about 0.067 (the module's note).
    let (ic, pericentre) = drift::hierarchy(
        drift::HIERARCHY_MASSES,
        drift::HIERARCHY_A,
        drift::HIERARCHY_E,
        drift::HIERARCHY_D,
    );
    assert!(
        (pericentre - 0.067).abs() < 0.001,
        "the pericentre is {pericentre}"
    );
    assert_eq!(ic.m, test7.ic.m);
}

negative_control!(
    drift_fixtures_are_the_definitions,
    "an IC out of the sim's units",
    expected = "I =",
    {
        let mut f = drift::figure_eight();
        f.ic.r[0][0] += 1.0;
        check_units(&f);
    }
);

/// Checks the sim key at horizon `t`: `dt_macro = max(1e-3, t/65535)`, `horizon_steps = ⌈t/dt_macro⌉`.
fn check_key(t: f64, dt: f64, steps: u32) {
    let key = drift::sim_key::<f64>(t);
    assert!(
        (key.dt_macro - dt).abs() <= 1e-15,
        "dt_macro {}",
        key.dt_macro
    );
    assert_eq!(key.horizon_steps, steps, "horizon_steps");
}

#[test]
fn drift_sim_key_at_and_past_the_floor() {
    check_key(50.0, 1e-3, 50_000);
    check_key(200.0, 200.0 / 65535.0, 65_535);
    // t/65535 = 1e-3 exactly at the floor's edge.
    check_key(65.535, 1e-3, 65_535);
    assert_eq!(drift::sim_key::<f32>(50.0).horizon_steps, 50_000);
}

negative_control!(
    drift_sim_key_at_and_past_the_floor,
    "a dt_macro under the floor",
    expected = "dt_macro",
    check_key(50.0, 50.0 / 65535.0, 50_000)
);

#[test]
fn drift_runs_are_read_whole() {
    let table = short_horizon_table();
    let euler = occupant(&table, "Euler");
    for d in [&euler.f32, &euler.f64] {
        assert_eq!(d.steps, 1000, "dt 1e-3 to T = 1");
        assert!(d.de_max >= d.de_final.abs() && d.de_max > 0.0);
        assert!(d.dlz_max >= d.dlz_final.abs());
        assert!(!d.saturated);
        let e = d.e_0.abs().max(EPS_DEFAULT);
        assert_eq!(d.rel_e_final(EPS_DEFAULT), d.de_final / e);
        assert_eq!(d.rel_e_max(EPS_DEFAULT), d.de_max / e);
        assert!(d.lz_0.abs() < 1e-5);
        assert_eq!(d.e_0_stored, d.e_0 as f32);
    }
    // The floor binds where |E₀| is under it.
    let mut small = euler.f64;
    small.e_0 = 1e-9;
    assert_eq!(small.rel_e_max(EPS_DEFAULT), small.de_max / EPS_DEFAULT);
    let names: Vec<_> = table.iter().map(|m| m.occupant).collect();
    assert_eq!(names, ["Euler", "RK4", "KDK", "Yoshida-4", "Yoshida-6"]);
    assert!(table
        .iter()
        .all(|m| { m.profile.symplectic == SYMPLECTIC.contains(&m.occupant) }));
}

negative_control!(
    drift_runs_are_read_whole,
    "an occupant the table doesn't hold",
    expected = "no occupant",
    {
        occupant(&short_horizon_table(), "Leapfrog");
    }
);

/// Every occupant to `T = 1` on test 2's orbit.
fn short_horizon_table() -> Vec<Measured> {
    let mut f = drift::figure_eight();
    f.horizon = 1.0;
    drift::measure(&f)
}

/// A builder of the hierarchy, as `drift::hierarchy`.
type Hierarchy = fn([f64; 3], f64, f64, f64) -> (kernel::decode::Ic<f64>, f64);

/// Checks the hierarchy's geometry in canonical units, the length scale `λ` from its pericentre: the binary's
/// separation and relative speed at apocentre, and the outer body's distance and relative speed about the binary's
/// centre of mass. `M = 1`, so lengths scale by `λ` and speeds by `λ^(−1/2)`. Unequal masses, so no weight is masked.
fn check_hierarchy(hierarchy: Hierarchy) {
    let (m, a, e, d) = ([0.5, 0.3, 0.2], 1.25, 0.8, 5.0);
    let (ic, pericentre) = hierarchy(m, a, e, d);
    let lambda = pericentre / (a * (1.0 - e));
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let dist = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).hypot(x[1] - y[1]);
    let mb = m[0] + m[1];
    let bary = |x: [f64; 2], y: [f64; 2]| [0, 1].map(|k| (m[0] * x[k] + m[1] * y[k]) / mb);
    let close = |got: f64, want: f64, what: &str| {
        assert!((got - want).abs() < 1e-9, "{what}: {got}, not {want}");
    };
    assert_eq!(ic.m, m);
    close(
        dist(ic.r[0], ic.r[1]),
        a * (1.0 + e) * lambda,
        "the binary's separation",
    );
    close(
        dist(ic.r[2], bary(ic.r[0], ic.r[1])),
        d * lambda,
        "the outer distance",
    );
    let va = (mb * (1.0 - e) / (a * (1.0 + e))).sqrt();
    close(
        dist(v(0), v(1)),
        va / lambda.sqrt(),
        "the binary's relative speed",
    );
    close(
        dist(v(2), bary(v(0), v(1))),
        (1.0 / d).sqrt() / lambda.sqrt(),
        "the outer speed",
    );
}

#[test]
fn drift_hierarchy_is_its_definition() {
    check_hierarchy(drift::hierarchy);
}

negative_control!(
    drift_hierarchy_is_its_definition,
    "a hierarchy whose pericentre is misreported",
    expected = "the binary's separation",
    check_hierarchy(|m, a, e, d| {
        let (ic, p) = drift::hierarchy(m, a, e, d);
        (ic, 2.0 * p)
    })
);

/// Checks the hierarchy's scale-free ratios at `M ≠ 1`, where the canonical scales are the same on every length and
/// every speed: the outer distance to the binary's separation, and the outer speed to the binary's relative speed.
fn check_hierarchy_ratios(hierarchy: Hierarchy) {
    let (m, a, e, d) = ([1.0, 0.6, 0.4], 1.25, 0.8, 5.0);
    let mt: f64 = m.iter().sum();
    let mb = m[0] + m[1];
    let (ic, _) = hierarchy(m, a, e, d);
    let dist = |x: [f64; 2], y: [f64; 2]| (x[0] - y[0]).hypot(x[1] - y[1]);
    let w = [m[0] / mb, m[1] / mb];
    let bary = |x: [f64; 2], y: [f64; 2]| [0, 1].map(|k| w[0] * x[k] + w[1] * y[k]);
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let lengths = dist(ic.r[2], bary(ic.r[0], ic.r[1])) / dist(ic.r[0], ic.r[1]);
    assert!(
        (lengths - d / (a * (1.0 + e))).abs() < 1e-9,
        "the length ratio is {lengths}"
    );
    let va = (mb * (1.0 - e) / (a * (1.0 + e))).sqrt();
    let speeds = dist(v(2), bary(v(0), v(1))) / dist(v(0), v(1));
    assert!(
        (speeds - (mt / d).sqrt() / va).abs() < 1e-9,
        "the speed ratio is {speeds}"
    );
}

#[test]
fn drift_hierarchy_ratios_at_any_total_mass() {
    check_hierarchy_ratios(drift::hierarchy);
}

negative_control!(
    drift_hierarchy_ratios_at_any_total_mass,
    "a hierarchy with its outer body moved",
    expected = "the length ratio",
    check_hierarchy_ratios(|m, a, e, d| drift::hierarchy(m, a, e, 2.0 * d))
);

// ── REQ-INT-040: no suspect bit in the ledger ────────────────────────────────────────────────────────────────────────

/// Asserts that none of `names` is a suspect bit: none names `suspect`.
fn check_ledger_names(names: &[String]) {
    if let Some(n) = names.iter().find(|n| n.to_lowercase().contains("suspect")) {
        panic!("the ledger stores a suspect bit, `{n}`");
    }
}

/// The payload ledger's stored names: every struct member, every packed word and every entry not derived at read. Here
/// and not in `kernel`'s tests, since `kernel` depends on the ledger at build time only (R-185).
fn ledger_stored_names() -> Vec<String> {
    let l = ledger::payload::ledger();
    let mut names: Vec<String> = ledger::payload::structs()
        .iter()
        .flat_map(|s| s.members.iter().map(|m| m.name.to_owned()))
        .collect();
    names.extend(l.words.iter().map(|w| w.name.to_owned()));
    names.extend(
        l.entries
            .iter()
            .filter(|e| !matches!(e.location, Some(ledger::schema::Location::Derived { .. })))
            .filter_map(|e| e.name.map(str::to_owned)),
    );
    names
}

#[test]
fn drift_suspect_no_stored_bit_in_the_ledger() {
    let names = ledger_stored_names();
    assert!(
        names.iter().any(|n| n == "packed_b"),
        "the ledger's stored names hold no `packed_b`, the drift latches' word"
    );
    check_ledger_names(&names);
}

negative_control!(
    drift_suspect_no_stored_bit_in_the_ledger,
    "a stored suspect flag is a suspect bit",
    expected = "the ledger stores a suspect bit",
    {
        let mut names = ledger_stored_names();
        names.push("suspect_energy".to_owned());
        check_ledger_names(&names);
    }
);

/// Each drift proposal's pass condition, recomputed on the measurement.
mod proposal_conditions {
    use kernel::canon::canonicalise;
    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::march::march_detecting;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{Geom, State, Stepper};
    use kernel::payload::{suspect_energy, suspect_lz};
    use ledger::constants::{DRIFT_LIN_R_E, DRIFT_LIN_R_LZ};
    use std::path::PathBuf;
    use validation::drift::{
        close_encounter, figure_eight, measure, sim_key, Drifts, Measured, FIGURE_EIGHT_V3,
        FIGURE_EIGHT_X1, T_DEFAULT,
    };
    use validation::gate::{self, Gate};
    use validation::negative_control;
    use validation::projection_parity::ProjectionParityGate;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn report_on(states: u32) -> gate::report::GateReport {
        let config = gate::config(&root(), "projection-parity").expect("the gate's config");
        let input = serde_json::json!({
            "description": "qa",
            "fuzz": { "seed": 9, "states": states },
            "dt": 0.001
        });
        ProjectionParityGate
            .run(&config, "qa.json", &input)
            .expect("the gate runs")
    }

    fn check_flagged(states: u32) {
        let report = report_on(states);
        let flags = report.flags().expect("a well-formed report");
        assert!(
            flags.iter().any(|f| f.contains("fewer than the 4")),
            "a verdict from {states} state(s) is not flagged: {flags:?}"
        );
    }

    #[test]
    fn projection_parity_flags_fewer_classes() {
        for states in 1..4 {
            check_flagged(states);
        }
        let flags = report_on(4).flags().expect("a well-formed report");
        assert!(flags.is_empty(), "four classes fed, yet flagged: {flags:?}");
    }

    negative_control!(
        projection_parity_flags_fewer_classes,
        "four classes are the minimum, so nothing flags them",
        expected = "is not flagged",
        check_flagged(4)
    );

    fn check_prints(text: &str, count: u32) {
        for class in [
            "generic",
            "close pair",
            "high momentum",
            "far off the centre of mass",
        ] {
            assert!(
                text.contains(class),
                "the report doesn't name `{class}`: {text}"
            );
        }
        assert!(text.contains(&format!("region count: {count}")), "{text}");
        assert!(text.contains("region minimum: 4 (REQ-INT-110)"), "{text}");
    }

    #[test]
    fn projection_parity_prints_its_classes_against_the_minimum() {
        let text = report_on(8).markdown().expect("a well-formed report");
        check_prints(&text, 4);
        let few = report_on(2).markdown().expect("a well-formed report");
        assert!(few.contains("region count: 2"), "{few}");
    }

    negative_control!(
        projection_parity_prints_its_classes_against_the_minimum,
        "a report with no classes",
        expected = "doesn't name",
        check_prints("region count: 4", 4)
    );

    // ── The proposals ───────────────────────────────────────────────────────────────────────────────────────────────

    /// The sRGB decode, written out.
    fn decode(c: u8) -> f64 {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    }

    /// The sRGB encode to 8 bits, written out.
    fn encode(l: f64) -> u8 {
        let c = if l <= 0.0031308 {
            12.92 * l
        } else {
            1.055 * l.powf(1.0 / 2.4) - 0.055
        };
        (c * 255.0).round() as u8
    }

    /// Render contract Part 5's `diverging`, 8-bit sRGB ends and neutral, mixed in linear RGB, `c0` at `t = 0.5`.
    const C_MINUS: [u8; 3] = [0x3B, 0x4C, 0xC0];
    const C_0: [u8; 3] = [0xDD, 0xDD, 0xDD];
    const C_PLUS: [u8; 3] = [0xB4, 0x04, 0x26];

    fn lin_pixel(x: f64, r: f64) -> [u8; 3] {
        let t = ((x + r) / (2.0 * r)).clamp(0.0, 1.0);
        let (a, b, u) = if t < 0.5 {
            (C_MINUS, C_0, t / 0.5)
        } else {
            (C_0, C_PLUS, (t - 0.5) / 0.5)
        };
        [0, 1, 2].map(|k| encode(decode(a[k]) + (decode(b[k]) - decode(a[k])) * u))
    }

    fn on<'a>(table: &'a [Measured], name: &str) -> &'a Measured {
        table
            .iter()
            .find(|m| m.occupant == name)
            .expect("an occupant measured")
    }

    /// The condition that Euler's and RK4's final drifts on test 2, at each precision, are distinct 8-bit pixels,
    /// neither at an end.
    fn check_range(table: &[Measured], read: fn(&Drifts) -> f64, r: f64) {
        for (euler, rk4) in [
            (&on(table, "Euler").f32, &on(table, "RK4").f32),
            (&on(table, "Euler").f64, &on(table, "RK4").f64),
        ] {
            let (a, b) = (lin_pixel(read(euler), r), lin_pixel(read(rk4), r));
            assert_ne!(a, b, "Euler's and RK4's pixels at R = {r:e} are equal");
            for c in [a, b] {
                assert!(
                    c != C_MINUS && c != C_PLUS,
                    "a final drift at R = {r:e} saturates: {c:?}"
                );
            }
        }
    }

    fn final_e(d: &Drifts) -> f64 {
        d.de_final
    }

    fn final_l(d: &Drifts) -> f64 {
        d.dlz_final
    }

    #[test]
    fn proposal_lin_range_separates_euler_and_rk4() {
        let table = measure(&figure_eight());
        check_range(&table, final_e, DRIFT_LIN_R_E.number());
        check_range(&table, final_l, DRIFT_LIN_R_LZ.number());
    }

    negative_control!(
        proposal_lin_range_separates_euler_and_rk4,
        "an R far under Euler's drift saturates it",
        expected = "saturates",
        check_range(
            &measure(&figure_eight()),
            final_e,
            DRIFT_LIN_R_E.number() / 1024.0
        )
    );

    fn lit(d: &Drifts) -> (bool, bool) {
        (
            suspect_energy(d.de_max_stored as f32, d.e_0_stored, 1e-6),
            suspect_lz(d.dlz_max_stored as f32),
        )
    }

    /// The condition, read as the predicates read it: the stored latches.
    fn check_thresholds(test2: &[Measured], test7: &[Measured]) {
        for run in [&on(test2, "Euler").f32, &on(test2, "Euler").f64] {
            assert_eq!(
                lit(run),
                (true, true),
                "Euler on test 2 must light both: {run:?}"
            );
        }
        for name in ["KDK", "Yoshida-4", "Yoshida-6"] {
            for run in [&on(test2, name).f32, &on(test2, name).f64] {
                assert_eq!(lit(run), (false, false), "{name} on test 2 lit: {run:?}");
            }
            for run in [&on(test7, name).f32, &on(test7, name).f64] {
                assert!(!lit(run).1, "{name} on test 7 lights L_z: {run:?}");
            }
        }
    }

    #[test]
    fn proposal_thresholds_hold_the_criterion() {
        check_thresholds(&measure(&figure_eight()), &measure(&close_encounter()));
    }

    negative_control!(
    proposal_thresholds_hold_the_criterion,
    "test 7 read as test 2: KDK's spike lights the energy predicate, which test 2's condition forbids",
    expected = "on test 2 lit",
    {
        let t7 = measure(&close_encounter());
        let mut as_test2 = measure(&figure_eight());
        as_test2.iter_mut().for_each(|m| {
            if let Some(from) = t7.iter().find(|n| n.occupant == m.occupant) {
                if m.occupant == "KDK" {
                    *m = *from;
                }
            }
        });
        check_thresholds(&as_test2, &t7);
    }
);

    // ── The fixtures' definitions (dd_integrator §5) ────────────────────────────────────────────────────────────────

    /// The figure-eight's period in `G = 1`, `mᵢ = 1`, the published value (Chenciner & Montgomery 2000; Simó).
    const PERIOD: f64 = 6.325_913_98;

    /// Marches `fixture`'s state for `t` by Yoshida-6 at `dt` and returns the largest coordinate change from the start.
    fn moved(ic: &Ic<f64>, t: f64, dt: f64) -> f64 {
        let mut s = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let mut g = Geom::new(&s.m, &s.r);
        for _ in 0..(t / dt).round() as u64 {
            let (n, h) = Yoshida6::step(&s, dt, &g);
            (s, g) = (n, h);
        }
        (0..3)
            .flat_map(|i| (0..2).map(move |k| (i, k)))
            .map(|(i, k)| (s.r[i][k] - ic.r[i][k]).abs())
            .fold(0.0, f64::max)
    }

    /// The period in the fixture's units: `√3` from the masses `1/3` (`a ∝ m`), then `λ^{3/2}`, `λ` the canonicalisation's
    /// length scale, at `G = M = 1`.
    fn fixture_period() -> f64 {
        let third = 1.0 / 3.0;
        let [x, y] = FIGURE_EIGHT_X1;
        let [vx, vy] = FIGURE_EIGHT_V3;
        let s = third_sqrt();
        let v = [[-vx / 2.0, -vy / 2.0], [-vx / 2.0, -vy / 2.0], [vx, vy]];
        let raw = Ic {
            m: [third; 3],
            r: [[x, y], [-x, -y], [0.0, 0.0]],
            p: v.map(|[a, b]| [third * s * a, third * s * b]),
        };
        PERIOD * 3f64.sqrt() * canonicalise(&raw).lambda.powf(1.5)
    }

    fn third_sqrt() -> f64 {
        (1.0f64 / 3.0).sqrt()
    }

    /// The orbit comes back to its start at its period, and is elsewhere at half of it (the bodies exchanged).
    fn check_return(t: f64) {
        let ic = figure_eight().ic;
        let halfway = moved(&ic, fixture_period() / 2.0, 1e-3);
        let back = moved(&ic, t, 1e-3);
        assert!(
            back <= 1e-3 * halfway,
            "the orbit at t = {t} is {back:e} from its start, halfway {halfway:e}"
        );
    }

    #[test]
    fn figure_eight_returns_at_its_period() {
        check_return(fixture_period());
    }

    negative_control!(
        figure_eight_returns_at_its_period,
        "a tenth of a period off, the orbit isn't back",
        expected = "from its start",
        check_return(1.1 * fixture_period())
    );

    /// Test 7's definition: the pericentre stays above `r_sub`, "so every step is one substep".
    fn check_one_substep(ic: &Ic<f64>) {
        let key = sim_key::<f64>(T_DEFAULT);
        let out = march_detecting::<Kdk, f64>(
            ic,
            &validation::drift::grid::<Kdk, _>(&key),
            CollisionRadius::none(),
            false,
            u32::MAX,
        );
        let steps = kernel::payload::tm_t_end_step(out.times);
        assert_eq!(steps, key.horizon_steps, "the run ended early");
        assert_eq!(
            out.total_substeps, key.horizon_steps,
            "dd test 7's definition: every step is one substep"
        );
    }

    #[test]
    fn close_encounter_is_one_substep() {
        let f = close_encounter();
        assert_eq!(f.horizon, T_DEFAULT);
        check_one_substep(&f.ic);
    }

    negative_control!(
        close_encounter_is_one_substep,
        "e = 0.99 takes the pericentre under r_sub, so the law substeps",
        expected = "every step is one substep",
        check_one_substep(
            &validation::drift::hierarchy(
                validation::drift::HIERARCHY_MASSES,
                validation::drift::HIERARCHY_A,
                0.99,
                validation::drift::HIERARCHY_D,
            )
            .0
        )
    );
}

/// The neutral band: a fresh sample renders neutral; a non-finite energy draws the hatch.
mod neutral_band {
    use kernel::decode::{self, Ic, Latent};
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::Pair;
    use kernel::driver::march::WrapperReal;
    use kernel::driver::monitor::Monitor;
    use kernel::generated::links::Defaults;
    use kernel::occupant::euler::Euler;
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::Geom;
    use kernel::payload::{pb_dE_max, pb_dLz_max, sd_detail, sd_state, STATE_SIM_FAILED};
    use render::present::{self, Rgb};
    #[cfg(feature = "controls")]
    use render::registry;
    #[cfg(feature = "controls")]
    use validation::drift::figure_eight;
    use validation::drift::{ic_at, integrate_fixture, AsR, Fixture};
    use validation::golden_scene::{row_scene, Colouring, DebugCase, Scene};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const ENERGY: &str = "debug/generated/energy_drift";
    const LZ: &str = "debug/generated/Lz_drift";
    const DERIVED: &str = "debug/derived/energy_drift";
    const EPS: f64 = 1e-6;
    /// `k·2⁻²³`, `k = 128`, relative to the reference: the band, which bounds the fresh draws' domain (`k_E`, `k_L` ≤
    /// 128) and sets their control's offset (render contract Part 5).
    #[cfg(feature = "controls")]
    const BAND: f64 = 128.0 / 8_388_608.0;
    /// The band factors, `k'·2⁻²³` of the rounding's own scale: 15 of `K + |V|` for the energy, 5 of `S` for `L_z`
    /// (render contract Part 5, "The neutral band").
    const BAND_E: f64 = 15.0 / 8_388_608.0;
    const BAND_LZ: f64 = 5.0 / 8_388_608.0;
    const R: [[f32; 2]; 3] = [[0.625, -0.25], [-0.5, 0.5], [-0.125, -0.25]];
    const P: [[f32; 2]; 3] = [[0.125, 0.25], [-0.25, -0.0625], [0.125, -0.1875]];

    fn gpu() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
    }

    fn view(id: &str) -> Colouring {
        Colouring::Debug(Box::leak(Box::new(DebugCase {
            name: format!("qa {id}"),
            id: id.to_owned(),
            params: Vec::new(),
            nudge: 0,
        })))
    }

    #[cfg(feature = "controls")]
    fn source(id: &str) -> String {
        registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .find(|e| e.id == id)
            .unwrap_or_else(|| panic!("no registry entry `{id}`"))
            .source
    }

    /// The view with `from` replaced by `to` in its source, the controls' way of breaking it.
    #[cfg(feature = "controls")]
    fn broken(id: &str, from: &str, to: &str) -> Colouring {
        let src = source(id);
        assert!(src.contains(from), "`{id}` has no `{from}`");
        Colouring::Probe(src.replace(from, to), Vec::new())
    }

    fn image(h: &GpuHarness, s: &Scene) -> Vec<Rgb> {
        s.render(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .map(|p| [p[0], p[1], p[2]].map(f64::from))
            .collect()
    }

    /// The sRGB decode of an 8-bit code.
    fn linear(v: u8) -> f64 {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }

    /// `c0` `#DDDDDD`, written out.
    fn c0() -> Rgb {
        [linear(0xDD); 3]
    }

    /// `diverging(c−, c0, c+)` at `t`, mixed in linear RGB.
    fn diverging(t: f64) -> Rgb {
        let lo = [linear(0x3B), linear(0x4C), linear(0xC0)];
        let hi = [linear(0xB4), linear(0x04), linear(0x26)];
        let (a, b, u) = if t < 0.5 {
            (lo, c0(), 2.0 * t)
        } else {
            (c0(), hi, 2.0 * t - 1.0)
        };
        [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * u)
    }

    fn symlog(x: f64) -> Rgb {
        let s = (1.0 + x.abs() / EPS).ln().copysign(x);
        diverging(0.5 + 0.5 * s / (1.0 + s.abs()))
    }

    fn bytes(c: Rgb) -> [u8; 3] {
        c.map(|v| (v * 255.0).round() as u8)
    }

    // ── A fresh sample ───────────────────────────────────────────────────────────────────────────────────────────────

    /// A small generator of latent draws, so the fixture is the same on every backend.
    fn draws(n: usize) -> Vec<[f64; 8]> {
        let mut state = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = move || {
            state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = state;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            (z >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
        };
        (0..n).map(|_| std::array::from_fn(|_| next())).collect()
    }

    /// The contract's `k_E = (9K + 15|V|)/|E_0|` and `k_L = 5·S/|Lz_0|`, in f64 from the state itself.
    fn bounds(ic: &Ic<f32>, e_0: f32, lz_0: f32) -> (f64, f64) {
        let f = |x: f32| f64::from(x);
        let k: f64 = (0..3)
            .map(|i| (f(ic.p[i][0]).powi(2) + f(ic.p[i][1]).powi(2)) / (2.0 * f(ic.m[i])))
            .sum();
        let v: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(a, b)| {
                f(ic.m[a]) * f(ic.m[b])
                    / (f(ic.r[a][0]) - f(ic.r[b][0])).hypot(f(ic.r[a][1]) - f(ic.r[b][1]))
            })
            .sum();
        let s: f64 = (0..3)
            .map(|i| (f(ic.r[i][0]) * f(ic.p[i][1])).abs() + (f(ic.r[i][1]) * f(ic.p[i][0])).abs())
            .sum();
        ((9.0 * k + 15.0 * v) / f(e_0).abs(), 5.0 * s / f(lz_0).abs())
    }

    /// Fills tile `i` of `s` with a fresh `ic`, its references the march's monitor's, its references moved by `offset` of
    /// themselves for the control; returns whether the sample is inside the band's bound for the view.
    fn fresh(s: &mut Scene, i: u32, ic: &Ic<f32>, energy: bool, offset: f32) -> bool {
        let cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        let m = cadence.monitor_state();
        let (e_0, lz_0) = (m.e_0(), m.lz_0());
        s.set
            .sample(i)
            .r(ic.r)
            .p(ic.p)
            .E_0(e_0 * (1.0 + offset))
            .Lz_0(lz_0 * (1.0 + offset))
            .times(1000, 500)
            .drift_max(0.0, 0.0);
        let d = s.set.ic(i);
        d.m0 = ic.m[0];
        d.m1 = ic.m[1];
        d.m2 = ic.m[2];
        let (k_e, k_l) = bounds(ic, e_0, lz_0);
        if energy {
            k_e <= 128.0
        } else {
            k_l <= 128.0
        }
    }

    /// Each in-domain fresh draw of `id` renders exactly `c0`; at least `least` of `draws` of them are in the domain. Out of
    /// the domain nothing is asserted, as the contract says such a sample may show: the count is printed.
    fn check_fresh(id: &str, energy: bool, colouring: Colouring, offset: f32, least: usize) {
        const TILES: u32 = 8;
        let h = gpu();
        let ics: Vec<Ic<f32>> = draws(96)
            .into_iter()
            .map(|z| ic_at::<f32>(&decode::decode::<Defaults, f64>(&Latent::new(z)).ic))
            .collect();
        let (mut inside, mut outside, mut outside_neutral) = (0, 0, 0);
        let want = bytes(c0());
        for chunk in ics.chunks(TILES as usize) {
            let mut s =
                row_scene("qa band", TILES, colouring.clone()).unwrap_or_else(|e| panic!("{e}"));
            let domain: Vec<bool> = (0u32..)
                .zip(chunk)
                .map(|(i, ic)| fresh(&mut s, i, ic, energy, offset))
                .collect();
            let img = image(&h, &s);
            let width = s.size().0;
            for (i, &inside_bound) in (0u32..).zip(&domain) {
                let neutral = s
                    .pixels(i)
                    .into_iter()
                    .all(|(x, y)| bytes(img[(y * width + x) as usize]) == want);
                if inside_bound {
                    inside += 1;
                    assert!(neutral, "`{id}`: fresh draw {i} is not neutral");
                } else {
                    outside += 1;
                    outside_neutral += usize::from(neutral);
                }
            }
        }
        println!(
        "`{id}`: {inside} inside the bound; {outside} outside, {outside_neutral} of them neutral"
    );
        assert!(inside >= least, "`{id}`: only {inside} draws in the domain");
    }

    #[test]
    fn band_fresh_decoded_sample_is_exactly_neutral() {
        check_fresh(ENERGY, true, view(ENERGY), 0.0, 48);
        check_fresh(DERIVED, true, view(DERIVED), 0.0, 48);
        check_fresh(LZ, false, view(LZ), 0.0, 48);
    }

    negative_control!(
        band_fresh_decoded_sample_is_exactly_neutral,
        "references off by four bands: not a fresh sample",
        expected = "is not neutral",
        check_fresh(ENERGY, true, view(ENERGY), 4.0 * BAND as f32, 48)
    );

    /// Reads tile `tile` of a case's reference.
    fn reference_tile(case: &str, tile: usize) -> Vec<[u8; 3]> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/golden")
            .join(case)
            .join("reference.png");
        let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap_or_else(|e| panic!("{e}"));
        let mut buf = vec![0; reader.output_buffer_size().expect("a size")];
        let info = reader
            .next_frame(&mut buf)
            .unwrap_or_else(|e| panic!("{e}"));
        let channels = info.color_type.samples();
        let (w, h) = (info.width as usize, info.height as usize);
        assert_eq!((w, h), (64, 8), "{case}: the showcase row's size");
        let mut out = Vec::new();
        for y in 0..8 {
            for x in 0..8 {
                let at = (y * w + tile * 8 + x) * channels;
                out.push([buf[at], buf[at + 1], buf[at + 2]]);
            }
        }
        out
    }

    /// A case's tile `tile` is one flat neutral: the references hold the image bytes as rendered, `c0` in linear RGB.
    fn check_reference_neutral(case: &str, tile: usize) {
        let want = bytes(c0());
        assert!(
            reference_tile(case, tile).iter().all(|p| *p == want),
            "{case}: tile {tile} is not the neutral {want:?}"
        );
    }

    #[test]
    fn band_references_hold_the_neutral_fresh_tile() {
        for case in [
            "debug-views/generated-energy_drift",
            "debug-views/generated-Lz_drift",
            "debug-views/derived-energy_drift",
        ] {
            check_reference_neutral(case, 0);
        }
    }

    negative_control!(
        band_references_hold_the_neutral_fresh_tile,
        "a tile that holds a real drift",
        expected = "is not the neutral",
        check_reference_neutral("debug-views/generated-energy_drift", 1)
    );

    // ── A drift past the band ─────────────────────────────────────────────────────────────────────────────────────────

    /// `(H, L_z)` of the dyadic state, by a tile of the scene.
    fn invariants(s: &mut Scene, i: u32) -> (f32, f32) {
        fill(s, i, 0.0, 0.0, 0.0, 0.0);
        let read = s.read(i);
        (read.energy_drift, read.Lz_drift)
    }

    fn fill(s: &mut Scene, i: u32, e_0: f32, lz_0: f32, de_max: f32, dlz_max: f32) {
        s.set
            .sample(i)
            .r(R)
            .p(P)
            .E_0(e_0)
            .Lz_0(lz_0)
            .times(1000, 500)
            .drift_max(de_max, dlz_max);
    }

    /// The band at tile `i` of `s` on the dyadic state, in f64: `15·2⁻²³·(K + |V|)` for the energy, `5·2⁻²³·S` for
    /// `L_z`, with the tile's own masses.
    fn band(s: &Scene, i: u32, energy: bool) -> f64 {
        let f = |x: f32| f64::from(x);
        let m = s.masses(i);
        if energy {
            let k: f64 = (0..3)
                .map(|j| (f(P[j][0]).powi(2) + f(P[j][1]).powi(2)) / (2.0 * f(m[j])))
                .sum();
            let v: f64 = [(0, 1), (0, 2), (1, 2)]
                .iter()
                .map(|&(a, b)| {
                    f(m[a]) * f(m[b]) / (f(R[a][0]) - f(R[b][0])).hypot(f(R[a][1]) - f(R[b][1]))
                })
                .sum();
            BAND_E * (k + v)
        } else {
            let s: f64 = (0..3)
                .map(|j| (f(R[j][0]) * f(P[j][1])).abs() + (f(R[j][1]) * f(P[j][0])).abs())
                .sum();
            BAND_LZ * s
        }
    }

    /// Multiples of the band, each way. The rounding of `H` on the state is under the band (render contract Part 5's
    /// bound), so a drift of `f` bands is known to `1 ± 1/f`; the brackets below hold that much.
    const PAST: [f64; 4] = [2.0, 16.0, -2.0, -16.0];

    /// Each tile of `PAST` is on its own side of `c0` and between the colours of its drift over and under by the rounding.
    fn check_past(id: &str, energy: bool, colouring: Colouring) {
        let h = gpu();
        let mut s =
            row_scene("qa band", PAST.len() as u32, colouring).unwrap_or_else(|e| panic!("{e}"));
        let mut xs = Vec::new();
        for (i, f) in (0u32..).zip(PAST) {
            let (e, l) = invariants(&mut s, i);
            let reference = f64::from(if energy { e } else { l });
            let x = f * band(&s, i, energy);
            assert!(reference != 0.0, "the state's reference is 0");
            if energy {
                fill(&mut s, i, (f64::from(e) - x) as f32, l, 0.0, 0.0);
            } else {
                fill(&mut s, i, e, (f64::from(l) - x) as f32, 0.0, 0.0);
            }
            xs.push(x);
        }
        let img = image(&h, &s);
        let width = s.size().0;
        for (i, (x, f)) in (0u32..).zip(xs.iter().zip(PAST)) {
            let (lo, hi) = (
                symlog(x * (1.0 - 1.0 / f.abs())),
                symlog(x * (1.0 + 1.0 / f.abs())),
            );
            for (px, py) in s.pixels(i) {
                let got = img[(py * width + px) as usize];
                assert!(
                    bytes(got) != bytes(c0()),
                    "`{id}`: the band swallowed {f} bands"
                );
                for k in 0..3 {
                    let (a, b) = (lo[k].min(hi[k]) - 1e-3, lo[k].max(hi[k]) + 1e-3);
                    assert!(
                        (a..=b).contains(&got[k]),
                        "`{id}`: {f} bands: channel {k} is {}, off its place [{a}, {b}]",
                        got[k]
                    );
                }
            }
        }
    }

    #[test]
    fn band_drift_past_it_keeps_its_place() {
        check_past(ENERGY, true, view(ENERGY));
        check_past(DERIVED, true, view(DERIVED));
        check_past(LZ, false, view(LZ));
    }

    negative_control!(
        band_drift_past_it_keeps_its_place,
        "a band 8 times wider swallows two bands",
        expected = "the band swallowed",
        check_past(
            LZ,
            false,
            broken(LZ, "ctx.sample.p);", "ctx.sample.p) * 8.0;")
        )
    );

    /// A drift inside the band with both predicates lit keeps its lines: rows and columns in black over `c0`.
    fn check_lit(id: &str, colouring: Colouring) {
        let h = gpu();
        let mut s = row_scene("qa band", 1, colouring).unwrap_or_else(|e| panic!("{e}"));
        let (e, l) = invariants(&mut s, 0);
        fill(&mut s, 0, e, l, 1024.0, 1024.0);
        let img = image(&h, &s);
        let width = s.size().0;
        for (x, y) in s.pixels(0) {
            let line = y % 4 == 0 || x % 4 == 0;
            let want = if line { [0, 0, 0] } else { bytes(c0()) };
            let got = bytes(img[(y * width + x) as usize]);
            assert_eq!(
                got, want,
                "`{id}`: pixel ({x}, {y}) with both predicates lit"
            );
        }
    }

    #[test]
    fn band_never_hides_a_lit_predicate() {
        for id in [ENERGY, DERIVED, LZ] {
            check_lit(id, view(id));
        }
    }

    negative_control!(
        band_never_hides_a_lit_predicate,
        "the styling handed the band's reading: nothing lit",
        expected = "with both predicates lit",
        check_lit(LZ, broken(LZ, "suspect_lz(ctx.sample.dLz_max)", "false"))
    );

    // ── Non-finite ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A failed run's stored marks, for the occupant `A` at `R` on `fixture`.
    fn check_marked<A: Pair, R: WrapperReal>(what: &str, fixture: &Fixture, detail: u32)
    where
        f64: AsR<R>,
    {
        let (out, _) = integrate_fixture::<A, R>(fixture);
        assert_eq!(
            sd_state(out.packed_a),
            STATE_SIM_FAILED,
            "{what}: not marked failed"
        );
        assert_eq!(sd_detail(out.packed_a), detail, "{what}: the detail");
        assert_eq!(pb_dE_max(out.packed_b).to_bits(), 0, "{what}: dE_max");
        assert_eq!(pb_dLz_max(out.packed_b).to_bits(), 0, "{what}: dLz_max");
    }

    fn fixture(name: &'static str, r: [[f64; 2]; 3], p: [[f64; 2]; 3]) -> Fixture {
        Fixture {
            name,
            ic: Ic {
                m: [0.25, 0.25, 0.5],
                r,
                p,
            },
            horizon: 0.002,
        }
    }

    /// Far apart and moving, so `E` is finite and `L_z` alone is non-finite at `scale`.
    fn lz_only(scale: f64) -> Fixture {
        fixture(
            "L_z alone non-finite",
            [[scale, 0.0], [-scale, scale], [0.0, -scale]],
            [[1e6, 1e6], [-1e6, 1e6], [0.0, -2e6]],
        )
    }

    /// Coincident bodies from rest: `E₀ = −∞` on a finite state, so the run fails before its first step with detail 2, a
    /// non-finite derived quantity (`kernel::driver::failure`). Before the failure path ended a march on its first failure,
    /// it marched on into a NaN state and read 0 there.
    fn coincident() -> Fixture {
        fixture(
            "coincident",
            [[0.0, 0.0], [0.0, 0.0], [0.0, 0.5]],
            [[0.0; 2]; 3],
        )
    }

    fn check_every_occupant<A: Pair>(name: &str) {
        check_marked::<A, f32>(&format!("{name}, f32, coincident"), &coincident(), 2);
        check_marked::<A, f64>(&format!("{name}, f64, coincident"), &coincident(), 2);
        check_marked::<A, f32>(&format!("{name}, f32, L_z alone"), &lz_only(4e33), 2);
    }

    #[test]
    fn non_finite_marks_every_occupant_failed() {
        check_every_occupant::<Euler>("Euler");
        check_every_occupant::<Kdk>("KDK");
        check_every_occupant::<Rk4>("RK4");
        check_every_occupant::<Yoshida4>("Yoshida-4");
        check_every_occupant::<Yoshida6>("Yoshida-6");
    }

    negative_control!(
        non_finite_marks_every_occupant_failed,
        "a healthy run",
        expected = "not marked failed",
        check_marked::<Kdk, f32>("the figure-eight", &figure_eight(), 2)
    );

    /// A NaN measurement followed by finite states stays non-finite.
    fn check_stays(seen_after: bool) {
        let m = [0.25_f64, 0.25, 0.5];
        let r = [[-0.5, -0.25], [0.5, -0.25], [0.0, 0.25]];
        let p = [[0.1, 0.0], [-0.1, 0.0], [0.0, 0.0]];
        let geom = Geom::new(&m, &r);
        let mut mon = Monitor::new(&m, &r, &p, &geom);
        if seen_after {
            let bad = [[f64::NAN, 0.0], [-0.1, 0.0], [0.0, 0.0]];
            mon.update(&m, &r, &bad, &geom);
        }
        for _ in 0..3 {
            mon.update(&m, &r, &p, &geom);
        }
        assert!(mon.non_finite(), "the monitor forgot a NaN measurement");
    }

    #[test]
    fn non_finite_stays_past_a_finite_state() {
        check_stays(true);
    }

    negative_control!(
        non_finite_stays_past_a_finite_state,
        "no NaN measured",
        expected = "forgot a NaN",
        check_stays(false)
    );

    /// Sets tile `i` to the stored output of a failed run, as a `SimState` carries it; the masses are the IC's.
    fn failed_tile(s: &mut Scene, i: u32, fx: &Fixture) {
        let (out, _) = integrate_fixture::<Kdk, f32>(fx);
        s.set
            .sample(i)
            .r(out.r)
            .p(out.p)
            .E_0(out.E_0)
            .Lz_0(out.Lz_0)
            .times(2, 1)
            .drift_max(pb_dE_max(out.packed_b), pb_dLz_max(out.packed_b))
            .state(sd_state(out.packed_a))
            .detail(sd_detail(out.packed_a));
        let d = s.set.ic(i);
        d.m0 = 0.25;
        d.m1 = 0.25;
        d.m2 = 0.5;
    }

    /// The first pixel of tile `i` that is not the invalid hatch, with what it is.
    fn off_hatch(s: &Scene, img: &[Rgb], i: u32) -> Option<String> {
        let width = s.size().0;
        s.pixels(i).into_iter().find_map(|(x, y)| {
            let got = bytes(img[(y * width + x) as usize]);
            let want = bytes(present::debug_invalid([
                f64::from(x) + 0.5,
                f64::from(y) + 0.5,
            ]));
            (got != want).then(|| format!("pixel ({x}, {y}) is {got:?}, the hatch {want:?}"))
        })
    }

    /// The cases of [`check_invalid`], by tile.
    const NON_FINITE: [&str; 4] = [
        "a stored -inf reference on a finite state",
        "a NaN reference, its sign set, on a finite state",
        "a failed run's output: coincident bodies, E_0 = -inf at the IC, stored 0.0",
        "a failed run's output: overflowing momenta, E_0 = +inf at the IC, stored 0.0",
    ];

    /// render_gui_spec §10.1: a non-finite operand draws the hatch, never a place on the ramp; so does a
    /// failed sample in every drift view, its references being failed-state values (payload §1). Every view and
    /// case is judged before it fails, so the failure lists them all.
    fn check_invalid(ids: &[(&str, Colouring)]) {
        let h = gpu();
        let mut failures = Vec::new();
        for (id, colouring) in ids {
            let mut s =
                row_scene("qa band", 4, colouring.clone()).unwrap_or_else(|e| panic!("{e}"));
            fill(&mut s, 0, f32::NEG_INFINITY, f32::NEG_INFINITY, 0.0, 0.0);
            let nan = f32::from_bits(0xFFC0_0000);
            fill(&mut s, 1, nan, nan, 0.0, 0.0);
            failed_tile(&mut s, 2, &coincident());
            failed_tile(
                &mut s,
                3,
                &fixture(
                    "momenta whose squares overflow at f32",
                    [[-0.5, -0.25], [0.5, -0.25], [0.0, 0.25]],
                    [[3e19, 0.0], [-3e19, 0.0], [0.0, 0.0]],
                ),
            );
            let img = image(&h, &s);
            for (i, what) in (0u32..).zip(NON_FINITE) {
                if let Some(off) = off_hatch(&s, &img, i) {
                    failures.push(format!("`{id}`, {what}: {off}"));
                }
            }
        }
        assert!(failures.is_empty(), "not invalid:\n{}", failures.join("\n"));
    }

    #[test]
    fn drift_views_draw_a_non_finite_operand_invalid() {
        check_invalid(&[
            (ENERGY, view(ENERGY)),
            (DERIVED, view(DERIVED)),
            (LZ, view(LZ)),
        ]);
    }

    negative_control!(
        drift_views_draw_a_non_finite_operand_invalid,
        "a view with no hatch at all",
        expected = "not invalid",
        check_invalid(&[(LZ, {
            // Its drift a constant and its failed-sample gate gone, so no operand reaches a hatch.
            let Colouring::Probe(src, extra) = broken(
                LZ,
                "let x = ctx.sample.Lz_drift;",
                "let x = 0.0 * ctx.sample.Lz_0 + 1.0;",
            ) else {
                unreachable!("broken gives a probe")
            };
            let gate = "if (sd_is_failed(ctx.sample.state)) { return debug_invalid(ctx.frag_xy); }";
            assert!(src.contains(gate), "`{LZ}` has no failed-sample gate");
            Colouring::Probe(src.replace(gate, ""), extra)
        })])
    );
}

/// The drift views' expected colour on non-finite operands.
mod look_colour {
    use render::present::{self, Rgb};
    use validation::golden_scene::Look;
    use validation::negative_control;

    /// The drift's floor in these tests; the place below is written out from it.
    const EPS: f64 = 1e-6;
    /// Past the hatch's and the suspect styling's periods, so that each stripe and each line is met.
    const SIDE: u32 = 16;

    /// The absence NaN, whose hatch `dbg_drift` draws by itself: the case the rest are not.
    const ABSENT: u32 = 0x7fc0_0000;
    /// NaNs other than the absence NaN: its sign set, a quiet payload, a signalling one, and both of the last with the sign.
    const OTHER_NANS: [u32; 5] = [
        0xffc0_0000,
        0x7fc0_0001,
        0x7f80_0001,
        0xffc0_0001,
        0xff80_0001,
    ];

    /// Every non-finite operand under test, by name.
    fn non_finite() -> Vec<(String, f32)> {
        let mut all = vec![
            ("+inf".to_owned(), f32::INFINITY),
            ("-inf".to_owned(), f32::NEG_INFINITY),
            (format!("NaN {ABSENT:#010x}"), f32::from_bits(ABSENT)),
        ];
        all.extend(OTHER_NANS.map(|bits| (format!("NaN {bits:#010x}"), f32::from_bits(bits))));
        all
    }

    /// The cases as `(what, x, reference)`: each non-finite `reference` under finite `x`, of each sign and past the band;
    /// each non-finite `x` over a finite `reference`; each non-finite `x` over each non-finite `reference`.
    fn cases() -> Vec<(String, f32, f32)> {
        let mut all = Vec::new();
        for (name, v) in non_finite() {
            for x in [0.25_f32, -0.25, 0.0] {
                all.push((format!("x = {x}, reference {name}"), x, v));
            }
            for reference in [1.0_f32, 0.0] {
                all.push((format!("x {name}, reference = {reference}"), v, reference));
            }
            for (other, w) in non_finite() {
                all.push((format!("x {name}, reference {other}"), v, w));
            }
        }
        all
    }

    fn drift(x: f32, reference: f32, energy: bool, lz: bool) -> Look {
        Look::Drift {
            x,
            reference,
            lin_r: 1.0,
            eps: EPS,
            energy,
            lz,
        }
    }

    /// `colour` is the path under test. Every case is judged before the check fails, so the failure lists them all, each
    /// at its first pixel off the hatch and once whatever its predicates.
    fn check_non_finite(colour: impl Fn(Look, [u32; 2]) -> Rgb) {
        let mut failures = Vec::new();
        for (what, x, reference) in cases() {
            'case: for (energy, lz) in [(false, false), (true, false), (false, true), (true, true)]
            {
                for py in 0..SIDE {
                    for px in 0..SIDE {
                        let got = colour(drift(x, reference, energy, lz), [px, py]);
                        let want =
                            present::debug_invalid([f64::from(px) + 0.5, f64::from(py) + 0.5]);
                        if got != want {
                            failures.push(format!(
                            "{what}, energy {energy}, lz {lz}: pixel ({px}, {py}) is {got:?}, the hatch {want:?}"
                        ));
                            break 'case;
                        }
                    }
                }
            }
        }
        assert!(failures.is_empty(), "not invalid:\n{}", failures.join("\n"));
    }

    /// The look as it would be with no non-finite guard: the ramp, the suspect styling over it. The look's `x` is the drift
    /// as read, its neutral band already applied there.
    #[cfg(feature = "controls")]
    fn unguarded(look: Look, [px, py]: [u32; 2]) -> Rgb {
        let Look::Drift {
            x,
            lin_r,
            eps,
            energy,
            lz,
            ..
        } = look
        else {
            panic!("the control takes a drift look, not {look:?}");
        };
        let frag = [f64::from(px) + 0.5, f64::from(py) + 0.5];
        present::dbg_suspect(
            present::dbg_drift(x, present::DRIFT_SYMLOG, false, lin_r, eps, frag),
            x,
            energy,
            lz,
            frag,
        )
    }

    #[test]
    fn look_drift_non_finite_operand_draws_the_hatch() {
        check_non_finite(Look::colour);
    }

    negative_control!(
        look_drift_non_finite_operand_draws_the_hatch,
        "the ramp and the suspect styling with no non-finite guard",
        expected = "not invalid",
        check_non_finite(unguarded)
    );

    /// `symlog`'s place on `diverging` for a drift past the band, written out from render contract Part 5.
    fn place(x: f64) -> f64 {
        let s = (1.0 + x.abs() / EPS).ln();
        let signed = if x < 0.0 { -s } else { s };
        0.5 + 0.5 * signed / (1.0 + signed.abs())
    }

    /// `colour` is the path under test. No predicate is lit, so each pixel shows the ramp alone.
    fn check_finite(colour: impl Fn(Look, [u32; 2]) -> Rgb) {
        let mut failures = Vec::new();
        for (x, reference) in [(0.25_f32, 1.0_f32), (-0.25, 1.0), (0.25, 0.0)] {
            let want = present::drift_ramp(place(f64::from(x)), false);
            for pixel in [[0, 0], [1, 0], [0, 1], [SIDE - 1, SIDE - 1]] {
                let got = colour(drift(x, reference, false, false), pixel);
                if got.iter().zip(want).any(|(g, w)| (g - w).abs() > 1e-12) {
                    failures.push(format!(
                    "x = {x}, reference = {reference}: pixel {pixel:?} is {got:?}, its place {want:?}"
                ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "off its place:\n{}",
            failures.join("\n")
        );
    }

    #[test]
    fn look_drift_finite_operands_keep_their_place() {
        check_finite(Look::colour);
    }

    negative_control!(
        look_drift_finite_operands_keep_their_place,
        "a guard that hatches every sample",
        expected = "off its place",
        check_finite(|_, [px, py]| present::debug_invalid([
            f64::from(px) + 0.5,
            f64::from(py) + 0.5
        ]))
    );
}
