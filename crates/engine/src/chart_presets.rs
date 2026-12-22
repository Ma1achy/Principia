//! The six named latent-plane presets of the reference apps: `shape`, `prho`, `plambda`, `shape_pl`, `config_basin`
//! and `config_stability` (prin-rs's `Chart`, principia-ii's `state.ts`), each a plane `(z₀, q₁, q₂)` of the one latent
//! chart, with the horizon the reference ran it at. The decoder's `μ_max = 5` and `q_max = 2` are the registered ones
//! (`kernel::generated::constants`); nothing here restates them.
//!
//! **Window to plane.** The reference slices a latent chart by a box `centre ± half` in the plane's own coordinates,
//! `z = z₀ + a·q₁ + b·q₂` for `a, b` in the box. This chart reads `z = z₀ + (2s − 1)·q₁ + (2t − 1)·q₂` over the unit
//! square. The reference's `config_slice` puts the box centre at `2·pan − 1 + zoom`; its `latent_ui_slice` puts `pan` at
//! the centre. The plan is unclear here; chose `config_slice`'s, as prin-rs's saved configs use it.
//!
//! **Links.** The two decoders do not read a latent number alike: the reference has `β = π·σ(z_β)`,
//! `α = 0.05 + (π/2 − 0.1)·σ(z_α)`, `μ = μ_max·tanh(z_μ/2)`; this chart's default links have `β = z_β + π/2`,
//! `α = (π/2)·σ(z_α)`, `μ = μ_max·tanh(z_μ)`. The momentum links agree. So a slice is carried across in physical
//! coordinates: each component's reference window edges go through the reference link and back through this chart's
//! inverse link, and the plane runs between the two edges. Don't copy the reference's `z` verbatim: only `prho` and
//! `plambda` survive that. The edges agree with the reference exactly, and so does the centre of a window about
//! `z₀ = 0`; inside a window the two links' curvatures differ and the picture is warped, measured at the quarter points
//! as at most 2e-4 rad on `config_basin`, 1.2e-2 rad on `config_stability` and 0.29 rad of `β` on `shape` and `shape_pl`.
//! The plane is only right on the default links, so [`ChartPreset::edits`] sends them and [`ChartPreset::of`] requires
//! them.
//!
//! **Not carried.** A reference config also names a collision radius and an escape radius. The escape rule is Fewbody's,
//! which reads no radius, and the collision radius is the user's setting, which picking a preset leaves as it is: a
//! config preset sets the plane and the horizon only.

use crate::contract::set_field::SimField;
use crate::contract::sim_config::{
    Horizon, Latent, Links, Lock, Plane, SimConfig, SliceFrame, Z_Q3,
};

/// A named reference chart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChartPreset {
    /// `(z_α, z_β)` about the equilateral start.
    Shape,
    /// The inner momentum pair `(z_q0, z_q1)`.
    Prho,
    /// The outer momentum pair `(z_q2, z_q3)`.
    Plambda,
    /// The coupled plane: `α` with `p_λ` y and `β` with `p_λ` x.
    ShapePl,
    /// The saved basin-mode slice.
    ConfigBasin,
    /// The saved stability slice.
    ConfigStability,
}

/// The reference's configuration slice, in its own units: the ten saved slots, the zoom and pan of its window and the
/// basis magnitude.
struct Config {
    z: [f64; 10],
    zoom: f64,
    pan: [f64; 2],
    mag: f64,
}

impl ChartPreset {
    /// Every preset, in the switcher's order.
    pub const ALL: [ChartPreset; 6] = [
        ChartPreset::Shape,
        ChartPreset::Prho,
        ChartPreset::Plambda,
        ChartPreset::ShapePl,
        ChartPreset::ConfigBasin,
        ChartPreset::ConfigStability,
    ];

    /// The preset's id, as a saved record names it.
    pub fn id(self) -> &'static str {
        match self {
            ChartPreset::Shape => "shape",
            ChartPreset::Prho => "prho",
            ChartPreset::Plambda => "plambda",
            ChartPreset::ShapePl => "shape_pl",
            ChartPreset::ConfigBasin => "config_basin",
            ChartPreset::ConfigStability => "config_stability",
        }
    }

    /// The name the switcher shows.
    pub fn name(self) -> &'static str {
        match self {
            ChartPreset::Shape => "shape: z_α × z_β",
            ChartPreset::Prho => "prho: z_q0 × z_q1",
            ChartPreset::Plambda => "plambda: z_q2 × z_q3",
            ChartPreset::ShapePl => "shape_pl: (z_α + z_q3) × (z_β + z_q2)",
            ChartPreset::ConfigBasin => "config_basin",
            ChartPreset::ConfigStability => "config_stability",
        }
    }

    /// The half-width of the reference's default box on a latent plane.
    fn default_half() -> f64 {
        3.0
    }

    /// The saved slice of a config preset.
    fn config(self) -> Option<Config> {
        match self {
            ChartPreset::ConfigBasin => Some(Config {
                z: [
                    0.006, -0.052, -0.063, 0.095, -0.024, -0.088, 0.036, -0.123, -0.029, -0.044,
                ],
                zoom: 0.009_095_268_722_082_687,
                pan: [0.315_439_696_369_407_33, 0.831_421_501_766_114_6],
                mag: 4.0,
            }),
            ChartPreset::ConfigStability => Some(Config {
                z: [
                    -0.098, 0.11, -0.034, 0.067, -0.093, -0.066, 0.027, -0.114, 0.107, -0.116,
                ],
                zoom: 0.637_63,
                pan: [0.175_12, 0.177_27],
                mag: 1.0,
            }),
            _ => None,
        }
    }

    /// The reference's slice in its own latent numbers: the centre `z₀`, the directions, the box's centre and half.
    fn reference(self) -> (Latent, Latent, Latent, [f64; 2], f64) {
        let unit =
            |i: usize, k: f64| -> Latent { std::array::from_fn(|j| if j == i { k } else { 0.0 }) };
        if let Some(c) = self.config() {
            // The slot permutation of the module doc: the reference's horizontal e_β is index 1, its vertical e_α is 0.
            let z0: Latent = [
                c.z[1], c.z[0], c.z[4], c.z[5], c.z[6], c.z[7], c.z[8], c.z[9],
            ];
            // The reference's box: centre `2·pan − 1 + zoom`, half `zoom`, in units of the basis.
            let centre = [2.0 * c.pan[0] - 1.0 + c.zoom, 2.0 * c.pan[1] - 1.0 + c.zoom];
            return (z0, unit(1, c.mag), unit(0, c.mag), centre, c.zoom);
        }
        let (q1, q2) = match self {
            ChartPreset::Shape => (unit(0, 1.0), unit(1, 1.0)),
            ChartPreset::Prho => (unit(2, 1.0), unit(3, 1.0)),
            ChartPreset::Plambda => (unit(4, 1.0), unit(5, 1.0)),
            // The reference's basis is not normalised (each direction has norm √2) and the pairing is by its own slots,
            // so don't Gram-Schmidt it or pair α with p_λ x: both render a different slice.
            _ => (
                std::array::from_fn(|j| if j == 0 || j == 5 { 1.0 } else { 0.0 }),
                std::array::from_fn(|j| if j == 1 || j == 4 { 1.0 } else { 0.0 }),
            ),
        };
        ([0.0; 8], q1, q2, [0.0; 2], ChartPreset::default_half())
    }

    /// The plane that shows the reference's slice on this chart's default links: each component's window edges mapped
    /// through [`to_this_chart`], the plane between them.
    pub fn plane(self) -> Plane {
        let (zc, q1, q2, centre, half) = self.reference();
        let mut plane = Plane {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        };
        for i in 0..8 {
            let (q, c) = if q1[i] != 0.0 {
                (q1[i], centre[0])
            } else if q2[i] != 0.0 {
                (q2[i], centre[1])
            } else {
                plane.z0[i] = to_this_chart(i, zc[i]);
                continue;
            };
            debug_assert!(q1[i] == 0.0 || q2[i] == 0.0, "one direction per component");
            let lo = to_this_chart(i, zc[i] + (c - half) * q);
            let hi = to_this_chart(i, zc[i] + (c + half) * q);
            plane.z0[i] = 0.5 * (lo + hi);
            let along = 0.5 * (hi - lo);
            if q1[i] != 0.0 {
                plane.q1[i] = along;
            } else {
                plane.q2[i] = along;
            }
        }
        plane
    }

    /// The horizon, in time units of the canonical gauge.
    pub fn horizon(self) -> f64 {
        50.0
    }

    /// The slice frame for the preset's plane: the normal the default slice moves through, `z_q3` unless the plane shows
    /// it, else the first dimension the plane does not touch; both tilt targets on it.
    pub fn frame(self) -> SliceFrame {
        let plane = self.plane();
        let shown = |i: usize| plane.q1[i] != 0.0 || plane.q2[i] != 0.0;
        let normal = [Z_Q3 as usize]
            .into_iter()
            .chain(0..plane.q1.len())
            .find(|&i| !shown(i))
            .expect("a plane shows at most four of the eight dimensions");
        SliceFrame::along(normal as u32)
    }

    /// The preset whose plane `sim` holds on the default links, if any.
    pub fn of(sim: &SimConfig) -> Option<ChartPreset> {
        (sim.links == Links::defaults())
            .then(|| {
                ChartPreset::ALL
                    .into_iter()
                    .find(|p| p.plane() == sim.plane)
            })
            .flatten()
    }

    /// The edits that put `sim` on this preset: the latent chart over the unit square with no held `L_z`, the default links, the lock off at
    /// the new centre, the plane with the slice frame that fits it, and the horizon. One command, one history entry.
    pub fn edits(self, sim: &SimConfig) -> Vec<SimField> {
        let plane = self.plane();
        let mut chart = sim.chart.clone();
        chart.id = crate::contract::sim_config::ChartId::Latent;
        chart.window = crate::contract::sim_config::Window::SQUARE;
        chart.lz_star = None;
        vec![
            SimField::Chart(chart),
            SimField::Lock(Lock {
                locked: false,
                z_locked: plane.z0,
            }),
            SimField::Links(Links::defaults()),
            SimField::Z0(plane.z0),
            SimField::SliceFrame {
                frame: self.frame(),
                basis: Some((plane.q1, plane.q2)),
            },
            SimField::Horizon(Horizon::at(self.horizon())),
        ]
    }

    /// A line each: the preset, the plane's centre and directions, and the horizon.
    pub fn provenance(self) -> Vec<String> {
        let plane = self.plane();
        let names = ["z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "z_μ1", "z_μ2"];
        let dir = |q: &Latent| {
            q.iter()
                .zip(names)
                .filter(|(v, _)| **v != 0.0)
                .map(|(v, n)| format!("{v}·{n}"))
                .collect::<Vec<_>>()
                .join(" + ")
        };
        vec![
            format!("{} ({})", self.name(), self.id()),
            format!("z₀ = {:?}", plane.z0),
            format!("q₁ = {}, q₂ = {}", dir(&plane.q1), dir(&plane.q2)),
            format!("horizon T = {}", self.horizon()),
            "from the reference apps' saved slices; their collision and escape radii are not carried".to_owned(),
        ]
    }
}

/// The plane of the box `centre ± half` on the directions `q1`, `q2` about `z0`.
fn sigmoid(z: f64) -> f64 {
    1.0 / (1.0 + libm::exp(-z))
}

/// The latent number on this chart's default links that has the physical value the reference's latent number `z` has
/// on component `i`: `α` through `0.05 + (π/2 − 0.1)·σ` then this chart's `(π/2)·σ`, `β` through `π·σ` then this
/// chart's `z + π/2`, a mass control through `tanh(z/2)` then `tanh`, the momenta unchanged.
fn to_this_chart(i: usize, z: f64) -> f64 {
    match i {
        0 => {
            let alpha = 0.05 + (core::f64::consts::FRAC_PI_2 - 0.1) * sigmoid(z);
            let x = alpha / core::f64::consts::FRAC_PI_2;
            libm::log(x / (1.0 - x))
        }
        1 => core::f64::consts::PI * sigmoid(z) - core::f64::consts::FRAC_PI_2,
        6 | 7 => 0.5 * z,
        _ => z,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Criteria, written before the run. Each preset's plane is decoded by this chart's default links at the window's four
    // corners and compared with the reference's own formulas (prin-rs's decoder: `β = π·σ(z_β)`, `α = 0.05 +
    // (π/2 − 0.1)·σ(z_α)`, `μ = 5·(2σ − 1)` into `softmax(0, μ₁, μ₂)`, `p = 2·(2σ − 1)`) evaluated on the reference's
    // window corners, `z = z₀ + a·q₁ + b·q₂` for the box `centre ± half` on the reference's saved numbers:
    // - every corner: `α`, `β`, the three masses and the four momentum controls agree to 1e-9;
    // - the centre of a window about `z₀ = 0` (shape, prho, plambda, shape_pl: odd links about 0): the same to 1e-9;
    // - the centre of a saved config: `α`, `β`, the masses and the controls within 0.02 (the links' curvatures differ
    //   inside the window; the edges do not).
    // Controls: the reference's latent numbers copied into this chart unmapped fail on `β` (shape) and on a mass
    // (config_stability).

    /// The reference's own decode of the latent point `z`: `(α, β, masses, momentum controls)`.
    type Decoded = (f64, f64, [f64; 3], [f64; 4]);

    fn sigmoid(z: f64) -> f64 {
        1.0 / (1.0 + libm::exp(-z))
    }

    fn reference_decode(z: &Latent) -> Decoded {
        let alpha = 0.05 + (core::f64::consts::FRAC_PI_2 - 0.1) * sigmoid(z[0]);
        let beta = core::f64::consts::PI * sigmoid(z[1]);
        let mu = [
            5.0 * (2.0 * sigmoid(z[6]) - 1.0),
            5.0 * (2.0 * sigmoid(z[7]) - 1.0),
        ];
        let w = [1.0, libm::exp(mu[0]), libm::exp(mu[1])];
        let sum: f64 = w.iter().sum();
        let q = [2, 3, 4, 5].map(|i| 2.0 * (2.0 * sigmoid(z[i]) - 1.0));
        (alpha, beta, w.map(|v| v / sum), q)
    }

    fn this_decode(z: &Latent) -> Decoded {
        use kernel::decode::{config, mass, momentum};
        use kernel::generated::links::Defaults;
        let (alpha, beta) = config::angles::<Defaults, f64>([z[0], z[1]]);
        let m = mass::decode::<Defaults, f64>([z[6], z[7]]).m;
        let q = momentum::controls::<Defaults, f64>([z[2], z[3], z[4], z[5]]);
        (alpha, beta, m, q)
    }

    /// A preset with the reference's saved slots, zoom, pan and basis magnitude, copied from the reference.
    type Saved = (ChartPreset, [f64; 10], f64, [f64; 2], f64);

    const SAVED: [Saved; 2] = [
        (
            ChartPreset::ConfigBasin,
            [
                0.006, -0.052, -0.063, 0.095, -0.024, -0.088, 0.036, -0.123, -0.029, -0.044,
            ],
            0.009_095_268_722_082_687,
            [0.315_439_696_369_407_33, 0.831_421_501_766_114_6],
            4.0,
        ),
        (
            ChartPreset::ConfigStability,
            [
                -0.098, 0.11, -0.034, 0.067, -0.093, -0.066, 0.027, -0.114, 0.107, -0.116,
            ],
            0.637_63,
            [0.175_12, 0.177_27],
            1.0,
        ),
    ];

    /// The reference's window of `p`, from the saved numbers: `(z₀, q₁, q₂, centre, half)`.
    fn window_of(p: ChartPreset) -> (Latent, Latent, Latent, [f64; 2], f64) {
        let e =
            |i: usize, k: f64| -> Latent { std::array::from_fn(|j| if j == i { k } else { 0.0 }) };
        if let Some((_, z, zoom, pan, mag)) = SAVED.iter().find(|s| s.0 == p) {
            let z0 = [z[1], z[0], z[4], z[5], z[6], z[7], z[8], z[9]];
            let c = [2.0 * pan[0] - 1.0 + zoom, 2.0 * pan[1] - 1.0 + zoom];
            return (z0, e(1, *mag), e(0, *mag), c, *zoom);
        }
        let (q1, q2) = match p {
            ChartPreset::Shape => (e(0, 1.0), e(1, 1.0)),
            ChartPreset::Prho => (e(2, 1.0), e(3, 1.0)),
            ChartPreset::Plambda => (e(4, 1.0), e(5, 1.0)),
            _ => (
                std::array::from_fn(|j| if j == 0 || j == 5 { 1.0 } else { 0.0 }),
                std::array::from_fn(|j| if j == 1 || j == 4 { 1.0 } else { 0.0 }),
            ),
        };
        ([0.0; 8], q1, q2, [0.0; 2], 3.0)
    }

    fn off(a: &Decoded, b: &Decoded) -> (f64, &'static str) {
        let mut worst = ((a.0 - b.0).abs(), "alpha");
        let mut take = |d: f64, name| {
            if d > worst.0 {
                worst = (d, name);
            }
        };
        take((a.1 - b.1).abs(), "beta");
        for k in 0..3 {
            take((a.2[k] - b.2[k]).abs(), "mass");
        }
        for k in 0..4 {
            take((a.3[k] - b.3[k]).abs(), "momentum");
        }
        worst
    }

    /// `verbatim`: the plane is the reference's latent numbers unmapped.
    fn check_window(verbatim: bool) {
        for p in ChartPreset::ALL {
            let (zc, q1, q2, c, h) = window_of(p);
            let plane = if verbatim {
                Plane {
                    z0: std::array::from_fn(|i| zc[i] + c[0] * q1[i] + c[1] * q2[i]),
                    q1: q1.map(|v| h * v),
                    q2: q2.map(|v| h * v),
                }
            } else {
                p.plane()
            };
            for (s, t) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.5)] {
                let (a, b) = (c[0] + (2.0 * s - 1.0) * h, c[1] + (2.0 * t - 1.0) * h);
                let want =
                    reference_decode(&std::array::from_fn(|i| zc[i] + a * q1[i] + b * q2[i]));
                let got = this_decode(&at_point(&plane, s, t));
                let (d, what) = off(&want, &got);
                let centre = s == 0.5 && t == 0.5;
                let limit = if centre && p.config().is_some() {
                    0.02
                } else {
                    1e-9
                };
                assert!(
                    d < limit,
                    "{} at ({s}, {t}): {what} is off by {d:e}",
                    p.id()
                );
            }
        }
    }

    fn at_point(plane: &Plane, s: f64, t: f64) -> Latent {
        std::array::from_fn(|i| {
            plane.z0[i] + (2.0 * s - 1.0) * plane.q1[i] + (2.0 * t - 1.0) * plane.q2[i]
        })
    }

    #[test]
    fn a_preset_decodes_to_the_references_window() {
        check_window(false);
    }

    validation::negative_control!(
        a_preset_decodes_to_the_references_window,
        "the reference's latent numbers copied into this chart's decoder unmapped",
        expected = "is off by",
        check_window(true)
    );

    fn check_axes(coupled_wrong: bool) {
        let momentum = |p: ChartPreset, a: usize, b: usize| {
            let plane = p.plane();
            assert_eq!(plane.z0, [0.0; 8], "{}", p.id());
            for i in 0..8 {
                let (w1, w2) = (
                    if i == a { 3.0 } else { 0.0 },
                    if i == b { 3.0 } else { 0.0 },
                );
                assert_eq!((plane.q1[i], plane.q2[i]), (w1, w2), "{} index {i}", p.id());
            }
        };
        momentum(ChartPreset::Prho, 2, 3);
        momentum(ChartPreset::Plambda, 4, 5);
        // shape_pl couples α with p_λ y (index 5) and β with p_λ x (index 4): the coupled indices are the supports.
        let plane = ChartPreset::ShapePl.plane();
        let (h, v) = if coupled_wrong { (4, 5) } else { (5, 4) };
        assert!(
            plane.q1[0] != 0.0 && plane.q1[h] != 0.0,
            "shape_pl horizontal: {:?}",
            plane.q1
        );
        assert!(
            plane.q2[1] != 0.0 && plane.q2[v] != 0.0,
            "shape_pl vertical: {:?}",
            plane.q2
        );
    }

    #[test]
    fn the_momentum_presets_and_the_coupled_one_pair_the_references_slots() {
        check_axes(false);
    }

    validation::negative_control!(
        the_momentum_presets_and_the_coupled_one_pair_the_references_slots,
        "shape_pl with α paired to p_λ x, the genuinely different plane",
        expected = "shape_pl",
        check_axes(true)
    );

    fn check_edits(horizon_off: bool, links_off: bool) {
        let mut base = crate::outcome_presets::Preset::LzEnergy.sim();
        base.horizon.t = 100.0;
        let mut other = Links::defaults();
        other.alpha = crate::contract::sim_config::Links::defaults().beta;
        for p in ChartPreset::ALL {
            let frame = p.frame();
            let plane = p.plane();
            for i in [frame.normal, frame.tilt_x, frame.tilt_y] {
                let i = i as usize;
                assert_eq!(
                    (plane.q1[i], plane.q2[i]),
                    (0.0, 0.0),
                    "{} shows its own normal",
                    p.id()
                );
            }
            let mut sim = base.clone();
            sim.links = other.clone();
            for edit in p.edits(&base) {
                match edit {
                    SimField::Chart(c) => sim.chart = c,
                    SimField::Lock(l) => sim.lock = l,
                    SimField::Links(l) if !links_off => sim.links = l,
                    SimField::Links(_) => {}
                    SimField::Z0(z) => sim.plane.z0 = z,
                    SimField::SliceFrame { frame, basis } => {
                        sim.slice.frame = frame;
                        let (q1, q2) = basis.expect("the plane's basis");
                        sim.plane.q1 = q1;
                        sim.plane.q2 = q2;
                    }
                    SimField::Horizon(h) if !horizon_off => sim.horizon = h,
                    SimField::Horizon(_) => {}
                    other => panic!("{} edits {other:?}", p.id()),
                }
            }
            assert_eq!(sim.chart.id, crate::contract::sim_config::ChartId::Latent);
            assert_eq!(
                sim.chart.window,
                crate::contract::sim_config::Window::SQUARE
            );
            assert_eq!(sim.chart.lz_star, None);
            assert_eq!(sim.plane, plane, "{} plane", p.id());
            assert_eq!(sim.horizon.t, 50.0, "{} horizon", p.id());
            assert_eq!(sim.links, Links::defaults(), "{} links", p.id());
            assert_eq!(ChartPreset::of(&sim), Some(p));
            sim.links = other.clone();
            assert_eq!(
                ChartPreset::of(&sim),
                None,
                "{} named off the default links",
                p.id()
            );
        }
    }

    #[test]
    fn the_edits_put_the_key_on_the_preset() {
        check_edits(false, false);
    }

    validation::negative_control!(
        the_edits_put_the_key_on_the_preset,
        "the links edit left out",
        expected = "links",
        check_edits(false, true)
    );

    #[test]
    fn the_edits_set_the_horizon() {
        check_edits(false, false);
    }

    validation::negative_control!(
        the_edits_set_the_horizon,
        "the horizon edit left out",
        expected = "horizon",
        check_edits(true, false)
    );

    // Criteria, written before the run, on the decoded field (f32 records; the equilateral centre is the reference's
    // named state at `z₀ = 0`): the centre sample of shape, prho, plambda and shape_pl has its three sides equal to
    // 1e-4 relative; on a 4 × 4 field of prho and plambda every sample's positions equal the first's to 1e-6 (the
    // positions don't depend on the momentum coordinates) while the momenta are not all equal. Controls: the centre of
    // config_basin (z₀ ≠ 0) is not equilateral, and the positions over shape's field are not constant.
    /// Side lengths, positions and momenta.
    type Sides = ([f64; 3], [[f64; 2]; 3], [[f64; 2]; 3]);

    /// The three side lengths, positions and momenta of the preset's decode at the unit-square point `uv`, at f64.
    fn sides(p: ChartPreset, uv: [f64; 2]) -> Sides {
        use kernel::chart::Latent;
        use kernel::generated::links::Defaults;
        let plane = p.plane();
        let chart = Latent {
            z0: plane.z0,
            q1: plane.q1,
            q2: plane.q2,
        };
        let sim = crate::outcome_presets::Preset::LzEnergy.sim();
        let ic =
            crate::decode_dispatch::decode_held_with::<_, Defaults>(&chart, uv, &sim, None, None)
                .expect("decode")
                .ic;
        let d = |a: usize, b: usize| (ic.r[a][0] - ic.r[b][0]).hypot(ic.r[a][1] - ic.r[b][1]);
        ([d(0, 1), d(0, 2), d(1, 2)], ic.r, ic.p)
    }

    fn check_centre(centre: ChartPreset) {
        let (s, _, _) = sides(centre, [0.5, 0.5]);
        let mean = (s[0] + s[1] + s[2]) / 3.0;
        for d in s {
            assert!(
                ((d - mean) / mean).abs() < 1e-4,
                "{} centre is not equilateral: {s:?}",
                centre.id()
            );
        }
    }

    fn check_constant(constant: ChartPreset) {
        let n = 4;
        let at = |i: usize, j: usize| [(i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64];
        let (_, r0, p0) = sides(constant, at(0, 0));
        let mut moved = false;
        for j in 0..n {
            for i in 0..n {
                let (_, r, p) = sides(constant, at(i, j));
                for b in 0..3 {
                    for k in 0..2 {
                        assert!(
                            (r[b][k] - r0[b][k]).abs() < 1e-6,
                            "{} positions vary at ({i}, {j})",
                            constant.id()
                        );
                        moved |= p[b][k] != p0[b][k];
                    }
                }
            }
        }
        assert!(moved, "{} momenta are constant", constant.id());
    }

    #[test]
    fn the_centre_of_a_default_preset_is_the_equilateral_start() {
        for p in [
            ChartPreset::Shape,
            ChartPreset::Prho,
            ChartPreset::Plambda,
            ChartPreset::ShapePl,
        ] {
            check_centre(p);
        }
    }

    validation::negative_control!(
        the_centre_of_a_default_preset_is_the_equilateral_start,
        "a saved config's centre read as the equilateral one",
        expected = "equilateral",
        check_centre(ChartPreset::ConfigBasin)
    );

    #[test]
    fn the_momentum_presets_hold_one_configuration() {
        check_constant(ChartPreset::Prho);
        check_constant(ChartPreset::Plambda);
    }

    validation::negative_control!(
        the_momentum_presets_hold_one_configuration,
        "shape's field read as a constant-configuration slice",
        expected = "positions vary",
        check_constant(ChartPreset::Shape)
    );
}
