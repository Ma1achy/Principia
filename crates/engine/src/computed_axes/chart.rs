//! A registered chart's own axes, as the figure's rulers read them. Each axis's name is its chart's descriptor's
//! ([`crate::chart_authoring::Authored`]), the one place a chart names its axes; its value at a chart point is the
//! kernel's own forward of the chart's parameter (`θ(u)`, `K(v)`, `L_z(s, t)`, `E(t)`), read through the sim key's
//! window, so a ruler reads the numbers the decode used. A physical axis reads under the key's mapping of it: warped,
//! the warp's `K(t)` and `L_z` on the warp's line; linear, `K_max·t` and `(2s − 1)·L_max(K_max)`. The mass simplex
//! reads its named `x` and `y`, the shear before the interior buffer `ε_m`, which moves a decoded mass by at most `3ε_m`
//! from them. A tilt is not read: the rulers are the untilted chart's.
//!
//! **Along an edge.** The ruler under the figure reads the horizontal axis along the figure's bottom edge, the one beside
//! it the vertical axis along its left edge, as a linear window's [`super::edge_axis`] does. A warped axis has no `a + b·x`
//! form: its ticks are its round values placed where the quantity takes them ([`super::solve_ticks`]).
//!
//! **Inside the square.** A nonlinear chart's parameter `(u, v)` is defined on `[0, 1]²`; past it the edge kinds
//! (`crate::edge`) decide what is drawn. The ruler reads the quantity at the parameter held to `[0, 1]`, and its ticks
//! lie on the part of the edge inside the square.

use kernel::chart::shape_sphere::ShapeMap;
use kernel::chart::{
    invariant, BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, InvariantLE, Mapping, ShapeSphere,
};

use super::{solve_ticks, AxisError, EdgeAxis, Side, Term, Tick};
use crate::chart_authoring::registry::potential;
use crate::chart_authoring::Authored;
use crate::contract::sim_config::{SimConfig, Window};
use crate::edge::table::declared;
use crate::edge::Kind;
use crate::field::chart::{Curve, Curved, Decode, Held};

/// The axes of a chart that is not the latent plane's, through the key's window.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartAxes {
    /// The registry's names, horizontal then vertical.
    pub names: [&'static str; 2],
    /// The key's window on the chart's own parameter.
    pub window: Window,
    /// The kinds the registry declares on the chart's edges, `[axis][side]`.
    pub kinds: Option<[[Kind; 2]; 2]>,
    forward: Forward,
}

/// What each axis reads at a chart point.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Forward {
    /// The chart's parameter is its coordinates: the free-fall plane's `(ξ, η)`, the Šuvakov plane's `(p₁, p₂)`.
    Identity,
    /// `(L_z, E)` under each axis's mapping: `L_z(s, t) = (2s − 1)·L_max(K(t))` warped, `(2s − 1)·L_max(K_max)` linear;
    /// `E(t) = U + K(t)`, `U` the frozen configuration's potential.
    InvariantLe {
        chart: InvariantLE<f32>,
        mapping: [Mapping; 2],
        u_pot: f64,
    },
    /// The simplex's `x = u` and `y = (1 − x)·v`, before the interior buffer.
    MassSimplex,
    /// `θ(u)` in degrees and `K(v)`, warped or `K_max·v` linear.
    ThetaK(BurrauThetaK<f32>, Mapping),
    /// `θ(u)` in degrees and `L_z(v)`.
    ThetaLz(BurrauThetaLz<f32>),
    /// `θ(u)` in degrees and the blend's share `δm = v`.
    ThetaDeltaM(BurrauThetaDeltaM<f32>),
    /// The shape sphere's angles in degrees, the azimuth `θ = 360°·s` and the polar angle `φ = 180°·(1 − t)`. The key
    /// builds the spherical map only; under the exponential map the axes are no angles, so they read nothing.
    Sphere(ShapeSphere<f32>),
}

/// The descriptor's names of `chart`'s two axes, each up to its gloss ("θ, the azimuth" is "θ").
fn names_of(chart: &impl Authored) -> [&'static str; 2] {
    chart
        .descriptor()
        .axes
        .map(|a| a.name().split(", ").next().unwrap_or(a.name()))
}

/// `chart`'s names and the kinds on its edges.
fn parts(chart: &impl Authored) -> ([&'static str; 2], Option<[[Kind; 2]; 2]>) {
    (names_of(chart), kinds_of(chart))
}

/// The kinds the registry declares on `chart`'s edges at its default axes, `[axis][side]`.
fn kinds_of(chart: &impl Authored) -> Option<[[Kind; 2]; 2]> {
    declared(chart.name()).map(|axes| axes.map(|axis| axis.map(|edge| edge.default)))
}

/// The `(L_z, E)` chart's `U`, the frozen configuration's and the same at every pixel: the field's own decode under the
/// key's links, read at the square's centre with no hold (the chart takes none) and no tilt. A decode that fails leaves `E` unknown,
/// never the chart unnamed.
fn frozen_potential(chart: &Curved<InvariantLE<f32>>, sim: &SimConfig) -> f64 {
    let mut probe = sim.clone();
    probe.chart.lz_star = None;
    // Untilted: the rulers are the untilted chart's, and a linear `E` reads the untilted centre's `U₀`.
    let untilted = Curved {
        tilt: None,
        ..*chart
    };
    Decode::decode(&untilted, [0.5, 0.5], &probe).map_or(f64::NAN, |d| potential(&d.ic))
}

impl ChartAxes {
    /// The axes of the chart `sim` names; `None` on the latent chart, whose axes are its plane's
    /// ([`super::LinearWindow::latent`]), and on a key whose chart does not build.
    pub fn of(sim: &SimConfig) -> Option<Self> {
        // Exhaustive on purpose: a chart added to the key gets its names and its forward here, or does not compile.
        let ((names, kinds), forward) = match Held::of(sim).ok()? {
            Held::Latent(_) => return None,
            Held::ThirdBody(c) => (parts(&c), Forward::Identity),
            Held::SideRatio(c) => (parts(&c), Forward::Identity),
            Held::SuvakovPlane(c) => (parts(&c), Forward::Identity),
            Held::InvariantLe(c) => {
                let chart = c.chart.bare();
                let u_pot = frozen_potential(&c, sim);
                let forward = Forward::InvariantLe {
                    chart,
                    mapping: c.mapping,
                    u_pot,
                };
                (parts(&chart), forward)
            }
            Held::MassSimplex(c) => (parts(&c.chart.bare()), Forward::MassSimplex),
            Held::BurrauThetaK(c) => {
                let chart = c.chart.bare();
                (parts(&chart), Forward::ThetaK(chart, c.mapping[1]))
            }
            Held::BurrauThetaLz(c) => {
                let chart = c.chart.bare();
                (parts(&chart), Forward::ThetaLz(chart))
            }
            Held::BurrauThetaDeltaM(c) => {
                let chart = c.chart.bare();
                (parts(&chart), Forward::ThetaDeltaM(chart))
            }
            Held::ShapeSphere(c) => {
                let chart = c.chart.bare();
                (parts(&chart), Forward::Sphere(chart))
            }
        };
        Some(ChartAxes {
            names,
            window: sim.chart.window,
            kinds,
            forward,
        })
    }

    /// The badge's name: the two axes' names, "L_z × E".
    pub fn name(&self) -> String {
        format!("{} × {}", self.names[0], self.names[1])
    }

    /// Each axis's unit, where it has one: degrees on an angle [`ChartAxes::value`] reads in degrees; none on the
    /// dimensionless quantities (`G = 1`, unit masses) and on the shape sphere's exponential map, whose axes read nothing.
    pub fn units(&self) -> [Option<&'static str>; 2] {
        match self.forward {
            Forward::ThetaK(..) | Forward::ThetaLz(_) | Forward::ThetaDeltaM(_) => {
                [Some("°"), None]
            }
            Forward::Sphere(c) if matches!(c.map, ShapeMap::Spherical) => [Some("°"), Some("°")],
            _ => [None, None],
        }
    }

    /// Whether the chart's parameter is its coordinates, so the window alone is the axes (a linear window).
    pub fn is_linear(&self) -> bool {
        self.forward == Forward::Identity
    }

    /// Whether the parameter is defined on `[0, 1]²` only, the nonlinear charts'.
    fn bounded(&self) -> bool {
        !self.is_linear()
    }

    /// Axis `k`'s value (0 horizontal, 1 vertical) at the chart point `p`, the parameter the window gives a pixel; an
    /// angle in degrees.
    pub fn value(&self, k: usize, p: [f64; 2]) -> f64 {
        let p = if self.bounded() {
            p.map(|x| x.clamp(0.0, 1.0))
        } else {
            p
        };
        let [u, v] = p;
        match (self.forward, k) {
            (Forward::Identity, _) => p[k],
            (Forward::InvariantLe { chart, mapping, .. }, 0) => match mapping[0] {
                Mapping::Warped => chart.0.targets(u, v).lz,
                Mapping::Linear => (2.0 * u - 1.0) * invariant::l_max(f64::from(chart.0.k_max)),
            },
            (
                Forward::InvariantLe {
                    chart,
                    mapping,
                    u_pot,
                },
                _,
            ) => match mapping[1] {
                Mapping::Warped => chart.energy(u_pot, v),
                Mapping::Linear => u_pot + f64::from(chart.0.k_max) * v,
            },
            (Forward::MassSimplex, 0) => u,
            (Forward::MassSimplex, _) => (1.0 - u) * v,
            (Forward::ThetaK(c, _), 0) => c.theta(u).to_degrees(),
            (Forward::ThetaK(c, Mapping::Warped), _) => c.kinetic(v),
            (Forward::ThetaK(c, Mapping::Linear), _) => f64::from(c.k_max) * v,
            (Forward::ThetaLz(c), 0) => c.theta(u).to_degrees(),
            (Forward::ThetaLz(c), _) => c.lz(v),
            (Forward::ThetaDeltaM(c), 0) => c.theta(u).to_degrees(),
            (Forward::ThetaDeltaM(_), _) => v,
            (Forward::Sphere(c), k) => match c.map {
                ShapeMap::Spherical => [360.0 * u, 180.0 * (1.0 - v)][k],
                ShapeMap::Exponential => f64::NAN,
            },
        }
    }

    /// The chart point of the pixel at the fraction `x` of `side`'s edge of the figure showing `span = [s₀, t₀, s₁, t₁]`
    /// of the field.
    pub fn point(&self, side: Side, span: [f64; 4], x: f64) -> [f64; 2] {
        let [s0, t0, s1, t1] = span;
        let along = |a: f64, b: f64| a + x * (b - a);
        let (s, t) = match side {
            Side::Bottom => (along(s0, s1), t0),
            Side::Top => (along(s0, s1), t1),
            Side::Left => (s0, along(t0, t1)),
            Side::Right => (s1, along(t0, t1)),
        };
        self.window.at(s, t)
    }

    /// The edge `side`'s axis over the figure showing `span` of the field, about `want` ticks placed to `tol` of their
    /// values: its name, its value at each end, its round values where the quantity takes them.
    ///
    /// The plan is unclear here: an axis whose value is the same all along the edge it is read on (`L_z` at the
    /// `(L_z, E)` chart's apex row, `E = U`, where the band has no width) has no scale there; chose the opposite edge's
    /// (the top, or the right), the nearest place it has one, because a ruler of one number tells the reader nothing.
    pub fn edge(
        &self,
        side: Side,
        span: [f64; 4],
        want: usize,
        tol: f64,
    ) -> Result<EdgeAxis, AxisError> {
        let k = match side {
            Side::Bottom | Side::Top => 0,
            Side::Left | Side::Right => 1,
        };
        let read = |side: Side| move |x: f64| self.value(k, self.point(side, span, x));
        let flat = |side: Side| {
            let f = read(side);
            f(0.0) == f(1.0)
        };
        let side = match side {
            Side::Bottom if flat(Side::Bottom) && !flat(Side::Top) => Side::Top,
            Side::Left if flat(Side::Left) && !flat(Side::Right) => Side::Right,
            other => other,
        };
        let f = read(side);
        let (low, high) = (f(0.0), f(1.0));
        if !low.is_finite() || !high.is_finite() {
            return Err(AxisError::NonFinite);
        }
        if low == high {
            return Err(AxisError::NoExtent);
        }
        // The part of the edge inside the chart's square, where the quantity moves.
        let (x0, x1) = if self.bounded() {
            let p = |x: f64| self.point(side, span, x)[k];
            let (a, b) = (p(0.0), p(1.0) - p(0.0));
            let cut = |w: f64| ((w - a) / b).clamp(0.0, 1.0);
            let (c0, c1) = (cut(0.0), cut(1.0));
            (c0.min(c1), c0.max(c1))
        } else {
            (0.0, 1.0)
        };
        let inner = |y: f64| f(x0 + y * (x1 - x0));
        // A ruler whose ticks cannot be placed to `tol` keeps its ends, with no ticks.
        let (ticks, step) = solve_ticks(&inner, want, tol).unwrap_or((Vec::new(), 0.0));
        let ticks = ticks
            .into_iter()
            .map(|t| Tick {
                x: x0 + t.x * (x1 - x0),
                value: t.value,
            })
            .collect();
        let linear = self.is_linear().then_some([low, high - low]);
        Ok(EdgeAxis {
            side,
            terms: vec![Term {
                index: k,
                coordinate: self.names[k],
                coefficient: 1.0,
                sign: 1.0,
                share: 1.0,
                offset: low,
                slope: high - low,
            }],
            name: self.names[k].to_owned(),
            linear,
            ticks,
            step,
            marks: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outcome_presets::Preset;
    use validation::negative_control;

    const WHOLE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

    /// Each preset's chart is named by its descriptor's axes, and the latent chart by none.
    /// Criterion: the names are the descriptor's of the chart the field decodes, for every preset; the latent key has
    /// no `ChartAxes`. Control: the latent key's plane names (`z_α`, `z_β`) are not the `(L_z, E)` chart's.
    fn names_hold(sim_of: &dyn Fn(Preset) -> SimConfig) {
        for p in Preset::ALL {
            let sim = sim_of(p);
            let axes = ChartAxes::of(&sim).expect("a registered chart");
            let want = match Held::of(&p.sim()).expect("the preset builds") {
                Held::Latent(_) => panic!("a preset on the latent chart"),
                Held::ThirdBody(c) => names_of(&c),
                Held::SideRatio(c) => names_of(&c),
                Held::SuvakovPlane(c) => names_of(&c),
                Held::InvariantLe(c) => names_of(&c.chart.bare()),
                Held::MassSimplex(c) => names_of(&c.chart.bare()),
                Held::BurrauThetaK(c) => names_of(&c.chart.bare()),
                Held::BurrauThetaLz(c) => names_of(&c.chart.bare()),
                Held::BurrauThetaDeltaM(c) => names_of(&c.chart.bare()),
                Held::ShapeSphere(c) => names_of(&c.chart.bare()),
            };
            assert_eq!(axes.names, want, "{}: not the descriptor's names", p.id());
        }
        let mut latent = Preset::LzEnergy.sim();
        latent.chart.id = crate::contract::sim_config::ChartId::Latent;
        assert!(
            ChartAxes::of(&latent).is_none(),
            "the latent chart has its plane's axes"
        );
    }

    #[test]
    fn every_preset_is_named_by_its_descriptor() {
        names_hold(&|p| p.sim());
        assert_eq!(
            ChartAxes::of(&Preset::LzEnergy.sim()).unwrap().name(),
            "L_z × E"
        );
        assert_eq!(
            ChartAxes::of(&Preset::BurrauThetaK.sim()).unwrap().name(),
            "θ × K"
        );
    }

    negative_control!(
        every_preset_is_named_by_its_descriptor,
        "the (L_z, E) preset swapped for the θ × K chart",
        expected = "not the descriptor's names",
        names_hold(&|p| if p == Preset::LzEnergy {
            Preset::BurrauThetaK.sim()
        } else {
            p.sim()
        })
    );

    /// The `θ × K` chart's rulers over the whole square. Criterion, written before the run: the bottom ruler reads `θ`
    /// in degrees from `θ_min` to `θ_max` of the key, to 1e-9°; the left ruler reads `K` from 0 to `K_max`, to 1e-12;
    /// every `K` tick sits at `v = √(K/K_max)` (`γ_K = 2`), to 1e-6 of the edge, and at least three ticks are checked.
    /// Control: ticks placed linearly, `v = K/K_max`, miss the round values.
    fn theta_k_holds(linear: bool) {
        let sim = Preset::BurrauThetaK.sim();
        let axes = ChartAxes::of(&sim).unwrap();
        let crate::contract::sim_config::ChartId::BurrauThetaK {
            theta_range,
            k_max,
            gamma_k,
            ..
        } = sim.chart.id
        else {
            panic!("another chart");
        };
        assert_eq!(gamma_k, 2.0, "the register's γ_K");
        let theta = axes.edge(Side::Bottom, WHOLE, 6, 1e-12).unwrap();
        let t = &theta.terms[0];
        assert_eq!(theta.name, "θ");
        assert!((t.offset - theta_range[0].to_degrees()).abs() < 1e-9);
        assert!((t.offset + t.slope - theta_range[1].to_degrees()).abs() < 1e-9);
        let k = axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap();
        let t = &k.terms[0];
        assert_eq!((k.name.as_str(), t.offset), ("K", 0.0));
        assert!((t.offset + t.slope - k_max).abs() < 1e-12);
        assert!(k.ticks.len() >= 3, "{:?}", k.ticks);
        for tick in &k.ticks {
            let x = if linear { tick.value / k_max } else { tick.x };
            let want = (tick.value / k_max).sqrt();
            assert!(
                (x - want).abs() < 1e-6,
                "a K tick off its value: {} at {x}, want {want}",
                tick.value
            );
        }
    }

    #[test]
    fn theta_k_rulers_read_theta_and_k() {
        theta_k_holds(false);
    }

    negative_control!(
        theta_k_rulers_read_theta_and_k,
        "K's ticks placed linearly",
        expected = "a K tick off its value",
        theta_k_holds(true)
    );

    /// The `(L_z, E)` chart's rulers. Criterion: `E` reads `U` to `U + K_max` up the left edge, `U = −1/(3√3)` the
    /// equilateral triangle's at equal masses, to 1e-6 (the f32 key); the bottom edge is the apex row, `L_z = 0`
    /// throughout, so `L_z` is read along the top edge, `∓√(2K_max)`, to 1e-6. Control: the apex row's flat ruler is
    /// refused (`NoExtent`) where the top edge's fallback is kept off.
    fn lz_energy_holds(fallback: bool) {
        let sim = Preset::LzEnergy.sim();
        let axes = ChartAxes::of(&sim).unwrap();
        let u = -1.0 / (3.0 * 3.0_f64.sqrt());
        let e = axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap();
        let t = &e.terms[0];
        assert_eq!(e.name, "E");
        assert!((t.offset - u).abs() < 1e-6, "U = {}", t.offset);
        assert!(
            (t.offset + t.slope).abs() < 1e-6,
            "U + K_max = {}",
            t.offset + t.slope
        );
        let lz = if fallback {
            axes.edge(Side::Bottom, WHOLE, 6, 1e-12)
        } else {
            axes.edge(Side::Top, [0.0, 0.0, 1.0, 0.0], 6, 1e-12)
        }
        .expect("the L_z ruler has a scale");
        let t = &lz.terms[0];
        let l = (2.0 * -u).sqrt();
        assert_eq!(lz.name, "L_z");
        assert!((t.offset + l).abs() < 1e-6 && (t.offset + t.slope - l).abs() < 1e-6);
    }

    #[test]
    fn lz_energy_rulers_read_lz_and_e() {
        lz_energy_holds(true);
    }

    negative_control!(
        lz_energy_rulers_read_lz_and_e,
        "the apex row read, no fallback",
        expected = "the L_z ruler has a scale",
        lz_energy_holds(false)
    );

    /// The `(L_z, E)` chart with both axes linear. Criterion, written before the run: `L_z` is read along the bottom edge
    /// itself (no fallback: a linear `L_z` has its full range on every row), `∓√(2K_max)` to 1e-6; `E` reads `U` to
    /// `U + K_max`, and every `E` tick sits at `v = (E − U)/K_max` to 1e-6, at least three checked. Control: the key's
    /// mapping left warped fails, its `L_z` flat on the apex row and read off the top edge (the preset's `γ_K = 1`
    /// makes a warped `E` affine too, so `E` alone does not tell the two apart).
    fn lz_energy_linear_holds(mapping: Mapping) {
        let mut sim = Preset::LzEnergy.sim();
        sim.chart.mapping = [mapping.into_key(); 2];
        let axes = ChartAxes::of(&sim).unwrap();
        let e = axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap();
        let t = &e.terms[0];
        let (u, k_max) = (t.offset, t.slope);
        assert!(e.ticks.len() >= 3, "{:?}", e.ticks);
        for tick in &e.ticks {
            let want = (tick.value - u) / k_max;
            assert!(
                (tick.x - want).abs() < 1e-6,
                "an E tick off its value: {} at {}, want {want}",
                tick.value,
                tick.x
            );
        }
        let lz = axes.edge(Side::Bottom, WHOLE, 6, 1e-12).unwrap();
        assert_eq!(lz.side, Side::Bottom, "L_z read off the bottom edge");
        let t = &lz.terms[0];
        let l = (2.0 * k_max).sqrt();
        assert!((t.offset + l).abs() < 1e-6 && (t.offset + t.slope - l).abs() < 1e-6);
    }

    #[test]
    fn linear_lz_energy_rulers_read_the_affine_axes() {
        lz_energy_linear_holds(Mapping::Linear);
    }

    negative_control!(
        linear_lz_energy_rulers_read_the_affine_axes,
        "the axes left warped",
        expected = "L_z read off the bottom edge",
        lz_energy_linear_holds(Mapping::Warped)
    );

    /// The key's mapping for the kernel's.
    trait IntoKey {
        fn into_key(self) -> crate::contract::sim_config::Mapping;
    }

    impl IntoKey for Mapping {
        fn into_key(self) -> crate::contract::sim_config::Mapping {
            match self {
                Mapping::Warped => crate::contract::sim_config::Mapping::Warped,
                Mapping::Linear => crate::contract::sim_config::Mapping::Linear,
            }
        }
    }

    /// The `(L_z, E)` chart's `E` under links off the defaults. Criterion: the `E` ruler's low end is `U` of the field's
    /// own decode at another pixel, `(0.2, 0.7)` (the frozen shape's `U` is the same at every pixel), to 1e-9. Control:
    /// `U` probed under the default links, which these masses move by more than 1e-6, fails.
    fn links_hold(default_probe: bool) {
        let mut sim = Preset::LzEnergy.sim();
        if let crate::contract::sim_config::ChartId::InvariantLe { z_mass, .. } = &mut sim.chart.id
        {
            *z_mass = [0.4, -0.3];
        }
        if let Some(mu) = sim.links.mass.params.values_mut().next() {
            *mu *= 0.5;
        }
        let Held::InvariantLe(c) = Held::of(&sim).unwrap() else {
            panic!("another chart");
        };
        let want = potential(&Decode::decode(&c, [0.2, 0.7], &sim).unwrap().ic);
        let low = if default_probe {
            let mut plain = sim.clone();
            plain.links = crate::contract::sim_config::Links::defaults();
            let u = potential(&Decode::decode(&c, [0.5, 0.5], &plain).unwrap().ic);
            assert!((u - want).abs() > 1e-6, "the links do not move U");
            u
        } else {
            let axes = ChartAxes::of(&sim).unwrap();
            axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap().terms[0].offset
        };
        assert!(
            (low - want).abs() < 1e-9,
            "E's low end is not the field's U: {low} against {want}"
        );
    }

    #[test]
    fn lz_energy_reads_u_under_the_keys_links() {
        links_hold(false);
    }

    negative_control!(
        lz_energy_reads_u_under_the_keys_links,
        "U probed under the default links",
        expected = "not the field's U",
        links_hold(true)
    );

    /// The `(L_z, E)` chart tilted 20° into its first hidden coordinate about `(0.1, 0.1)`. Criterion: the `E` ruler's
    /// low end is the untilted chart's `U` (the rulers are the untilted chart's), the field's own decode of the untilted
    /// key at `(0.2, 0.7)`, to 1e-9. Control: `U` probed through the tilt at the square's centre, which the tilt moves by
    /// more than 1e-6, fails.
    fn tilt_holds(tilted_probe: bool) {
        use crate::contract::sim_config::{ChartTilt, TiltMap};
        let plain = Preset::LzEnergy.sim();
        let mut sim = plain.clone();
        sim.chart.id = sim
            .chart
            .id
            .with_tilt(Some(ChartTilt {
                tau1: 20.0,
                tau2: 0.0,
                map: TiltMap::Sheet,
                x: 0,
                y: 0,
                pivot: [0.1, 0.1],
            }))
            .expect("the chart tilts");
        let (Held::InvariantLe(flat), Held::InvariantLe(tilted)) =
            (Held::of(&plain).unwrap(), Held::of(&sim).unwrap())
        else {
            panic!("another chart");
        };
        let want = potential(&Decode::decode(&flat, [0.2, 0.7], &plain).unwrap().ic);
        let low = if tilted_probe {
            let u = potential(&Decode::decode(&tilted, [0.5, 0.5], &sim).unwrap().ic);
            assert!((u - want).abs() > 1e-6, "the tilt does not move U");
            u
        } else {
            let axes = ChartAxes::of(&sim).unwrap();
            axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap().terms[0].offset
        };
        assert!(
            (low - want).abs() < 1e-9,
            "E's low end is not the untilted U: {low} against {want}"
        );
    }

    #[test]
    fn a_tilted_lz_energy_reads_the_untilted_u() {
        tilt_holds(false);
    }

    negative_control!(
        a_tilted_lz_energy_reads_the_untilted_u,
        "U probed through the tilt",
        expected = "not the untilted U",
        tilt_holds(true)
    );

    /// The shape sphere's rulers. Criterion: its names are "θ" and "φ"; `θ` reads 0° to 360° along the bottom edge and
    /// `φ` 180° to 0° up the left, to 1e-9. Control: the descriptor's whole names, glosses kept, are not the ruler's.
    fn sphere_holds(gloss: bool) {
        let axes = ChartAxes::of(&Preset::ShapeSphere.sim()).unwrap();
        let names = if gloss {
            ["θ, the azimuth", "φ, the polar angle"]
        } else {
            ["θ", "φ"]
        };
        assert_eq!(axes.names, names, "not the sphere's short names");
        let theta = axes.edge(Side::Bottom, WHOLE, 6, 1e-12).unwrap();
        let phi = axes.edge(Side::Left, WHOLE, 6, 1e-12).unwrap();
        let ends = |e: &EdgeAxis| (e.terms[0].offset, e.terms[0].offset + e.terms[0].slope);
        let close =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9;
        assert!(close(ends(&theta), (0.0, 360.0)), "θ {:?}", ends(&theta));
        assert!(close(ends(&phi), (180.0, 0.0)), "φ {:?}", ends(&phi));
    }

    #[test]
    fn the_shape_sphere_reads_its_angles() {
        sphere_holds(false);
    }

    negative_control!(
        the_shape_sphere_reads_its_angles,
        "the descriptor's names with their glosses",
        expected = "not the sphere's short names",
        sphere_holds(true)
    );

    /// A key the probe decode refuses (a held `L_z` on the `(L_z, E)` chart, which takes none) keeps its names; and a
    /// ruler whose ticks cannot be placed (a tolerance of 0) keeps its ends. Criterion: names "L_z × E"; the `θ × K`
    /// chart's `K` ruler at tolerance 0 reads 0 to `K_max`. Control: a window with no finite centre has no ends.
    fn kept_holds(centre: f64) {
        let mut held = Preset::LzEnergy.sim();
        held.chart.lz_star = Some(0.1);
        assert_eq!(
            ChartAxes::of(&held).expect("still the chart").name(),
            "L_z × E"
        );
        let mut sim = Preset::BurrauThetaK.sim();
        sim.chart.window.centre[1] = centre;
        let axes = ChartAxes::of(&sim).unwrap();
        let k = axes
            .edge(Side::Left, WHOLE, 6, 0.0)
            .expect("the ruler lost its ends");
        let t = &k.terms[0];
        assert_eq!(t.offset, 0.0);
        assert!(t.offset + t.slope > 0.0);
    }

    #[test]
    fn a_failed_probe_or_solve_keeps_the_names_and_the_ends() {
        kept_holds(0.5);
    }

    negative_control!(
        a_failed_probe_or_solve_keeps_the_names_and_the_ends,
        "a window with no finite centre",
        expected = "the ruler lost its ends",
        kept_holds(f64::NAN)
    );
}
