//! The parity suite's measure: the whole `SimState` of every pixel of one fixture on two dispatches, diffed field by
//! field, each field held to the tier the parity contract gives it, and the label flips reported (contract §2, §6).
//!
//! **The tiers** ([`tier`]). B: integer and integer-packed fields, exact where the two runs took the same branch
//! decisions. N: quantities fixed at the start (`E_0`, `L_z0`), where nothing amplifies, close to [`N_RTOL`]. S:
//! everything accumulated along the trajectory, which chaos makes uncorrelated: never asserted pointwise.
//!
//! **What is asserted** ([`assert_parity`]). On a fixture marked non-chaotic: every pixel's label equal, every tier B
//! field equal, tier N within [`N_RTOL`], the end time within [`T_END_WINDOW`] of the horizon. On a chaotic fixture
//! nothing about a label or an end state is asserted: a label that differs there is chaos, and the report counts it.
//!
//! **Domain** (pitfalls §10): full trajectories on a fixed grid. A flip here says the inputs drifted apart over the
//! march; it does not say an operation disagreed on identical inputs, which is the stateless test's question and is
//! not run here ([`FlipReport::stateless`] reads "not measured").

use kernel::payload::SimState;
use serde::Deserialize;

/// A field's tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// Integer-exact, given the same branch decisions.
    B,
    /// Tight numerical: nothing amplifies it.
    N,
    /// Structural only: accumulated along the trajectory.
    S,
}

/// The relative tolerance of tier N, the contract's starting figure for the monitored `E_0` and `L_z0`; a measured value
/// on a second dispatch replaces it.
pub const N_RTOL: f64 = 1e-6;

/// How far the end time, as a fraction of the horizon, may differ between two dispatches on a non-chaotic pixel: a
/// proposal until a second dispatch measures it.
pub const T_END_WINDOW: f64 = 0.05;

/// One field's values over a pixel, as numbers that compare exactly: integers and booleans exactly, floats widened.
pub type Values = Vec<f64>;

/// Every field of `s` with its name and tier. The destructuring is exhaustive on purpose: a field added to `SimState`
/// is a compile error here until it is given a tier.
pub fn fields(s: &SimState) -> Vec<(&'static str, Tier, Values)> {
    let SimState {
        r,
        p,
        r_sh,
        p_sh,
        S,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        state,
        detail,
        saturated,
        dmin_pair,
        last_symbol,
        I_max,
        departed,
        d_min,
        dE_max,
        dLz_max,
        t_end_step,
        t_dmin_step,
        total_substeps,
        budget_exhausted,
        floor_hits,
        cap_hits,
        dE_reg_final,
        dE_reg_max,
        closure_min,
        closure_step,
        coll_floor,
        word,
        ftle,
        ftle_valid,
        diffusion,
        diffusion_slope_valid,
        total_substeps_log2,
        t_end_fraction,
        t_dmin_fraction,
        orbit_count,
        retrograde,
        is_resolved_outcome,
        is_running,
        is_failed,
        is_finished,
        ensemble_spread,
        energy_drift,
        Lz_drift,
        n,
    } = *s;
    let f = |x: f32| vec![f64::from(x)];
    let u = |x: u32| vec![f64::from(x)];
    let b = |x: bool| vec![f64::from(u8::from(x))];
    let flat = |a: [[f32; 2]; 3]| a.iter().flatten().map(|&x| f64::from(x)).collect();
    use Tier::{B, N, S as Sx};
    vec![
        ("r", Sx, flat(r)),
        ("p", Sx, flat(p)),
        ("r_sh", Sx, flat(r_sh)),
        ("p_sh", Sx, flat(p_sh)),
        ("S", Sx, f(S)),
        ("theta", Sx, f(theta)),
        ("mean_y", Sx, f(mean_y)),
        ("C_ty", Sx, f(C_ty)),
        ("E_0", N, f(E_0)),
        ("Lz_0", N, f(Lz_0)),
        ("state", B, u(state)),
        ("detail", B, u(detail)),
        ("saturated", B, b(saturated)),
        ("dmin_pair", B, u(dmin_pair)),
        ("last_symbol", B, u(last_symbol)),
        ("I_max", B, u(I_max)),
        ("departed", Sx, b(departed)),
        ("d_min", Sx, f(d_min)),
        ("dE_max", Sx, f(dE_max)),
        ("dLz_max", Sx, f(dLz_max)),
        ("t_end_step", B, u(t_end_step)),
        ("t_dmin_step", B, u(t_dmin_step)),
        ("total_substeps", B, u(total_substeps)),
        ("budget_exhausted", B, b(budget_exhausted)),
        ("floor_hits", B, u(floor_hits)),
        ("cap_hits", B, u(cap_hits)),
        ("dE_reg_final", Sx, f(dE_reg_final)),
        ("dE_reg_max", Sx, f(dE_reg_max)),
        ("closure_min", Sx, f(closure_min)),
        ("closure_step", B, u(closure_step)),
        ("coll_floor", B, u(coll_floor)),
        ("word", B, word.iter().map(|&w| f64::from(w)).collect()),
        ("ftle", Sx, f(ftle)),
        ("ftle_valid", B, b(ftle_valid)),
        ("diffusion", Sx, f(diffusion)),
        ("diffusion_slope_valid", B, b(diffusion_slope_valid)),
        ("total_substeps_log2", B, u(total_substeps_log2)),
        ("t_end_fraction", Sx, f(t_end_fraction)),
        ("t_dmin_fraction", Sx, f(t_dmin_fraction)),
        ("orbit_count", B, u(orbit_count)),
        ("retrograde", B, b(retrograde)),
        ("is_resolved_outcome", B, b(is_resolved_outcome)),
        ("is_running", B, b(is_running)),
        ("is_failed", B, b(is_failed)),
        ("is_finished", B, b(is_finished)),
        ("ensemble_spread", Sx, f(ensemble_spread)),
        ("energy_drift", Sx, f(energy_drift)),
        ("Lz_drift", Sx, f(Lz_drift)),
        ("n", Sx, n.iter().map(|&x| f64::from(x)).collect()),
    ]
}

/// The tier of the field named `name`.
pub fn tier(name: &str) -> Option<Tier> {
    fields(&SimState::default())
        .into_iter()
        .find(|f| f.0 == name)
        .map(|f| f.1)
}

/// How one field differs over the pixels of two runs.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldDiff {
    /// The field.
    pub name: &'static str,
    /// Its tier.
    pub tier: Tier,
    /// How many pixels differ.
    pub differing: usize,
    /// The largest relative difference over the pixels, `|a − b| / max(|a|, |b|, 1)`; 0 where they are equal.
    pub max_rel: f64,
    /// The largest absolute difference.
    pub max_abs: f64,
}

/// A pixel whose label (`state`, `detail`) differs between the two runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Flip {
    /// The pixel, row by row from the bottom left.
    pub pixel: usize,
    /// Its `(state, detail)` on the first run.
    pub a: (u32, u32),
    /// Its `(state, detail)` on the second.
    pub b: (u32, u32),
}

/// Two runs of one fixture, compared.
#[derive(Clone, Debug, PartialEq)]
pub struct Diff {
    /// The pixel count.
    pub pixels: usize,
    /// Every field's difference, in [`fields`]' order.
    pub fields: Vec<FieldDiff>,
    /// The pixels whose label differs.
    pub flips: Vec<Flip>,
}

fn same(x: f64, y: f64) -> bool {
    x == y || (x.is_nan() && y.is_nan())
}

/// The field-by-field difference of two runs of one grid.
pub fn diff(a: &[SimState], b: &[SimState]) -> Diff {
    assert_eq!(
        a.len(),
        b.len(),
        "two runs of one grid have one pixel count"
    );
    let proto = fields(&SimState::default());
    let mut out: Vec<FieldDiff> = proto
        .iter()
        .map(|(name, tier, _)| FieldDiff {
            name,
            tier: *tier,
            differing: 0,
            max_rel: 0.0,
            max_abs: 0.0,
        })
        .collect();
    let mut flips = Vec::new();
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        for (d, ((_, _, u), (_, _, v))) in out.iter_mut().zip(fields(x).into_iter().zip(fields(y)))
        {
            let mut any = false;
            for (p, q) in u.iter().zip(&v) {
                if !same(*p, *q) {
                    any = true;
                    let abs = (p - q).abs();
                    d.max_abs = d.max_abs.max(abs);
                    d.max_rel = d.max_rel.max(abs / p.abs().max(q.abs()).max(1.0));
                }
            }
            d.differing += usize::from(any);
        }
        if (x.state, x.detail) != (y.state, y.detail) {
            flips.push(Flip {
                pixel: i,
                a: (x.state, x.detail),
                b: (y.state, y.detail),
            });
        }
    }
    Diff {
        pixels: a.len(),
        fields: out,
        flips,
    }
}

/// Panics naming what a fixture's two runs break. A non-chaotic fixture is held to the policy in the module; a chaotic
/// one to nothing but its shape, because a differing label or end state there is the instrument's subject.
pub fn assert_parity(d: &Diff, chaotic: bool) {
    if chaotic {
        return;
    }
    assert!(
        d.flips.is_empty(),
        "non-chaotic fixture: {} of {} pixels changed label",
        d.flips.len(),
        d.pixels
    );
    for f in &d.fields {
        match f.tier {
            Tier::B => assert!(
                f.differing == 0,
                "non-chaotic fixture: tier B field {} differs in {} pixels",
                f.name,
                f.differing
            ),
            Tier::N => assert!(
                f.max_rel <= N_RTOL,
                "non-chaotic fixture: tier N field {} differs by {:.3e} against {N_RTOL:.0e}",
                f.name,
                f.max_rel
            ),
            Tier::S if f.name == "t_end_fraction" => assert!(
                f.max_abs <= T_END_WINDOW,
                "non-chaotic fixture: the end time differs by {:.4} of the horizon, window {T_END_WINDOW}",
                f.max_abs
            ),
            Tier::S => {}
        }
    }
}

/// A fixture of the parity suite, from `fixtures/gates/parity_fixtures/<name>.json`.
#[derive(Clone, Debug, Deserialize)]
pub struct Fixture {
    /// The fixture's name.
    pub name: String,
    /// Whether a label on it is chaotic: marked by the measurement in `why`, never assumed.
    pub chaotic: bool,
    /// The window's centre in the latent chart.
    pub centre: [f64; 2],
    /// The window's half-widths.
    pub half: [f64; 2],
    /// Pixels across and down.
    pub size: [usize; 2],
    /// The horizon.
    pub horizon: f64,
    /// What was measured to mark it.
    pub why: String,
}

impl Fixture {
    /// The fixture `name` under `root`'s `fixtures/gates/parity_fixtures/`.
    pub fn load(root: &std::path::Path, name: &str) -> Fixture {
        let path = root
            .join("fixtures/gates/parity_fixtures")
            .join(format!("{name}.json"));
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    /// The sim key the fixture marches.
    pub fn sim(&self) -> engine::contract::sim_config::SimConfig {
        let mut sim = super::zero_view(self.horizon);
        sim.chart.window = engine::contract::sim_config::Window {
            centre: self.centre,
            half: self.half,
        };
        sim
    }
}

/// What the label-flip report says of two runs of one fixture.
#[derive(Clone, Debug, PartialEq)]
pub struct FlipReport {
    /// The fixture.
    pub fixture: String,
    /// Whether it is marked chaotic.
    pub chaotic: bool,
    /// The two dispatches' names.
    pub dispatches: [String; 2],
    /// The pixel count and the flips.
    pub pixels: usize,
    /// Each flip.
    pub flips: Vec<Flip>,
}

impl FlipReport {
    /// What the stateless test says of each flip: whether the branch operation itself agreed on identical inputs. It
    /// needs a device entry that returns branch inputs; until one is run the report says so.
    pub fn stateless(&self) -> &'static str {
        "not measured"
    }

    /// The report as text: the domain first, then the rate and each flip.
    pub fn render(&self) -> String {
        let mut s = format!(
            "label-flip report: {} vs {} on fixture {} ({})\n\
             domain: full trajectories on one fixed grid; a flip is a label that differs after the inputs drifted apart, \
             not an operation that disagreed on identical inputs\n\
             flips: {} of {} pixels ({:.4})\n",
            self.dispatches[0],
            self.dispatches[1],
            self.fixture,
            if self.chaotic { "chaotic" } else { "non-chaotic" },
            self.flips.len(),
            self.pixels,
            self.flips.len() as f64 / self.pixels.max(1) as f64,
        );
        for f in &self.flips {
            s += &format!(
                "  pixel {}: state/detail {:?} -> {:?}, branch operation on identical inputs: {}\n",
                f.pixel,
                f.a,
                f.b,
                self.stateless()
            );
        }
        s
    }
}
