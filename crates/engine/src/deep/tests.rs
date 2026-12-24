//! The linearised decoder. Each test's pass criterion is written above it, before it was run.

mod events;
mod switchover;

use std::num::NonZeroUsize;

use kernel::decode::degenerate::Degenerate;
use kernel::decode::Decoded;
use kernel::generated::links::{Defaults, StickBreaking, TanhQ};
use kernel::slope::{declaration, Cause, Components, Declaration, Tier};
use kernel::stage::decode::ic_words;

use super::linearise::{admitted, area, assemble, components, Refusal};
use super::morph::Probe;
use super::{delta, linearise, table, Linearised};
use crate::contract::links::{switched, Block};
use crate::contract::sim_config::{ChartId, ChartTilt, KernelVariant, Mapping, SimConfig, TiltMap};
use crate::field::chart::{Decode, Held};
use crate::field::Marcher;
use crate::outcome_presets::Preset;
use crate::path::blend::{Blend, LatentLeaves, Leaves};
use crate::path::{BlendPath, PathError, View};
use crate::quadtree::repeat::Repeats;
use crate::quadtree::{Quad, QuadAddress};

/// A latent key whose plane crosses mass, shape and momentum controls off zero.
fn latent() -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.id = ChartId::Latent;
    sim.plane.z0 = [0.1, -0.2, 0.3, -0.1, 0.2, 0.4, 0.4, -0.3];
    sim.plane.q1 = [0.3, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0];
    sim.plane.q2 = [0.0, 0.2, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
    sim
}

/// Every chart the field holds, the latent one also with `L_z` held and under other links at a moved `q_max`.
fn keys() -> Vec<(String, SimConfig)> {
    let mut linked = latent();
    let to = <TanhQ as kernel::generated::links::Link<1, 1>>::NAME;
    let mut choice = switched(Block::Momenta.of(&linked.links), to);
    for v in choice.params.values_mut() {
        *v *= 0.5;
    }
    *Block::Momenta.of_mut(&mut linked.links) = choice;
    let mut held = latent();
    held.chart.lz_star = Some(0.1);
    let mut keys = vec![
        ("latent".to_owned(), latent()),
        ("latent, L_z held".to_owned(), held),
        ("latent, tanh momenta".to_owned(), linked),
    ];
    keys.extend(Preset::ALL.map(|p| (p.id().to_owned(), p.sim())));
    keys
}

/// The key of the quad at `level` that holds the point `(0.37, 0.61)` of `sim`'s square.
fn quad(sim: &SimConfig, level: i32) -> SimConfig {
    let cell = |x: f64| (x * crate::quadtree::pow2(level)).floor() as i32;
    Quad {
        address: QuadAddress {
            level,
            i: cell(0.37),
            j: cell(0.61),
        },
        n: 1,
    }
    .sim(sim)
}

fn patch(name: &str, sim: &SimConfig) -> Linearised {
    linearise(sim).unwrap_or_else(|r| panic!("{name}: no patch: {r:?}"))
}

fn exact(sim: &SimConfig, uv: [f64; 2]) -> Components {
    let held = Held::of(sim).expect("a chart");
    let out = held
        .decode(Repeats::of_sim(sim).reduce(uv), sim)
        .expect("a decode");
    components(&out.ic)
}

// Pass criterion: on every chart the field holds, in a level-20 quad, the patch at offset 0 equals the field's own
// decode of the quad's centre in every component, and carries its tag and descriptor. Control: `x₀` one ulp off in one
// component.
fn check_centre(moved: impl Fn(&mut Linearised)) {
    for (name, sim) in keys() {
        let sim = quad(&sim, 20);
        let mut p = patch(&name, &sim);
        moved(&mut p);
        let field = Marcher::new(&sim, [1, 1], false)
            .and_then(|m| m.decoded(0))
            .expect("a decode");
        let at = p.at([0.0, 0.0]);
        assert_eq!(
            components(&at.ic),
            components(&field.ic),
            "{name}: the centre is not the field's decode"
        );
        assert_eq!(at.degenerate, field.degenerate, "{name}: the tag");
        assert_eq!(at.descriptor, field.descriptor, "{name}: the descriptor");
    }
}

#[test]
fn patch_centre_is_the_field_decode() {
    check_centre(|_| {});
}

validation::negative_control!(
    patch_centre_is_the_field_decode,
    "a centre one ulp off must fail",
    expected = "the centre is not the field's decode",
    check_centre(|p| p.centre.ic.r[2][0] = p.centre.ic.r[2][0].next_up())
);

// Pass criterion: on every chart, each of the 30 slopes agrees with a central difference of the field's own decode at
// `h = ε^{1/3}·max(1, |x|)`, divided by the step taken, within `1e-7·max(1, the column's largest slope)`. The
// difference's own error is of order `ε^{2/3}·(|f'''|/6 + |f|) ≈ 4e-11·(…)`, so the bound leaves a factor of a thousand
// for steep warps. Control: one column's sign flipped.
// A gap that stays as the step shrinks is a slope of another map.
fn check_slopes(sign: f64) {
    for (name, sim) in keys() {
        let sim = quad(&sim, 20);
        let p = patch(&name, &sim);
        let c = sim.chart.window.centre;
        for k in 0..2 {
            let h = f64::EPSILON.cbrt() * c[k].abs().max(1.0);
            let (mut up, mut down) = (c, c);
            up[k] += h;
            down[k] -= h;
            let (a, b) = (exact(&sim, up), exact(&sim, down));
            let top = p.slopes[k].iter().fold(1.0f64, |m, s| m.max(s.abs()));
            for n in 0..15 {
                let difference = (a[n] - b[n]) / (up[k] - down[k]);
                let slope = sign * p.slopes[k][n];
                assert!(
                    (slope - difference).abs() <= 1e-7 * top,
                    "{name}: slope {n} along axis {k} is {slope:e}, the difference {difference:e}"
                );
            }
        }
    }
}

#[test]
fn patch_slopes_are_the_decodes() {
    check_slopes(1.0);
}

validation::negative_control!(
    patch_slopes_are_the_decodes,
    "slopes of the wrong sign must fail",
    expected = "the difference",
    check_slopes(-1.0)
);

// Pass criterion: in a level-12 quad of 8 × 4 samples, every patched sample is within 1% of the quad's own spread
// (the largest patched offset from `x₀` in any component) of the field's decode of the same sample index: the layout,
// orientation and scale of the offset are the field's. Control: the rows upside down.
fn check_layout(row: fn(usize) -> usize) {
    for (name, sim) in keys() {
        let sim = quad(&sim, 12);
        let p = patch(&name, &sim);
        let size = [8, 4];
        let field = Marcher::new(&sim, size, false).expect("a field");
        let x0 = components(&p.centre.ic);
        let patched: Vec<Components> = (0..32)
            .map(|i| components(&p.at(delta(p.half, size, row(i / 8) * 8 + i % 8)).ic))
            .collect();
        let gap = |a: &Components, b: &Components| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
        };
        let spread = patched.iter().map(|x| gap(x, &x0)).fold(0.0, f64::max);
        for (i, x) in patched.iter().enumerate() {
            let e = components(&field.decoded(i).expect("a decode").ic);
            assert!(
                gap(x, &e) <= 0.01 * spread,
                "{name}: sample {i} is {:e} from the field's, the quad spans {spread:e}",
                gap(x, &e)
            );
        }
    }
}

#[test]
fn patch_samples_sit_where_the_field_puts_them() {
    check_layout(|y| y);
}

validation::negative_control!(
    patch_samples_sit_where_the_field_puts_them,
    "a patch upside down must fail",
    expected = "from the field's",
    check_layout(|y| 3 - y)
);

/// `a + b` exactly, as a sum and its rounding.
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let s = a + b;
    let t = s - a;
    (s, (a - (s - t)) + (b - t))
}

/// `x₀ + u·s + v·t` as a value and its remainder, each rounding of the plain sum carried along.
fn reference(x0: f64, u: f64, s: f64, v: f64, t: f64) -> (f64, f64) {
    let (a, b) = (u * s, v * t);
    let lost = u.mul_add(s, -a) + v.mul_add(t, -b);
    let (y, e1) = two_sum(a, b);
    let (x, e2) = two_sum(x0, y);
    (x, e1 + e2 + lost)
}

// Pass criterion: in a level-22 quad of 16 × 16 on every chart, every component of every record is within half an f32
// ulp of the exact `x₀ + J_D·δ` (one narrowing), to one part in 2²⁰ of that ulp for the f64 sum's own rounding; and the
// records on three threads are the ones on one. Control: the same sum taken in f32.
fn check_narrowed(records: fn(&Linearised, [usize; 2], NonZeroUsize) -> Vec<u32>) {
    let size = [16, 16];
    let one = NonZeroUsize::MIN;
    for (name, sim) in keys() {
        let p = patch(&name, &quad(&sim, 22));
        let got = records(&p, size, one);
        assert_eq!(
            got,
            records(&p, size, one.saturating_add(2)),
            "{name}: the threads changed a record"
        );
        let x0 = components(&p.centre.ic);
        for i in 0..256 {
            let [s, t] = delta(p.half, size, i);
            for k in 0..15 {
                let (x, rest) = reference(x0[k], p.slopes[0][k], s, p.slopes[1][k], t);
                let r = f32::from_bits(got[i * ic_words() + k]);
                let ulp = f64::from(r.abs().next_up()) - f64::from(r.abs());
                let miss = ((f64::from(r) - x) - rest).abs();
                assert!(
                    miss <= ulp * (0.5 + 2f64.powi(-20)),
                    "{name}: sample {i} component {k} is {:.3} ulp from its sum",
                    miss / ulp
                );
            }
        }
    }
}

/// The records with the sum taken in f32, as a GPU would take it.
#[cfg(feature = "controls")]
fn summed_in_f32(p: &Linearised, size: [usize; 2], _: NonZeroUsize) -> Vec<u32> {
    let x0 = components(&p.centre.ic);
    (0..size[0] * size[1])
        .flat_map(|i| {
            let d = delta(p.half, size, i).map(|x| x as f32);
            core::array::from_fn::<u32, 15, _>(|k| {
                let [u, v] = [0, 1].map(|c| p.slopes[c][k] as f32);
                (x0[k] as f32 + (u * d[0] + v * d[1])).to_bits()
            })
        })
        .collect()
}

#[test]
fn patch_records_are_narrowed_once() {
    check_narrowed(|p, size, threads| table(p, size, threads).ic);
}

validation::negative_control!(
    patch_records_are_narrowed_once,
    "a sum taken in f32 must fail",
    expected = "ulp from its sum",
    check_narrowed(summed_in_f32)
);

// Pass criterion: a patched quad's table has one tag and one descriptor a sample, each the ones the field stores for
// the sample at the quad's centre. Control: the descriptor of another quad.
fn check_words(centre_of: fn(&SimConfig) -> SimConfig) {
    use kernel::stage::decode::{descriptor_words, tag, write_descriptor};
    for (name, sim) in keys() {
        let at = quad(&sim, 20);
        let words = table(&patch(&name, &at), [4, 4], NonZeroUsize::MIN);
        let field = Marcher::new(&centre_of(&at), [1, 1], false)
            .and_then(|m| m.decoded(0))
            .expect("a decode");
        let mut want = vec![0; descriptor_words()];
        write_descriptor(
            &mut want,
            0,
            &crate::field::record::narrow_descriptor(&field.descriptor),
        );
        assert_eq!(
            words.tags,
            vec![tag(field.degenerate); 16],
            "{name}: the tags"
        );
        assert_eq!(
            words.descriptors,
            want.repeat(16),
            "{name}: a descriptor is not the centre's"
        );
    }
}

#[test]
fn patch_words_are_the_centres() {
    check_words(SimConfig::clone);
}

validation::negative_control!(
    patch_words_are_the_centres,
    "another point's descriptor must fail",
    expected = "a descriptor is not the centre's",
    check_words(|sim| {
        let mut sim = sim.clone();
        sim.chart.window.centre[0] += 0.125;
        sim.chart.window.centre[1] += 0.125;
        sim
    })
);

/// A quad of the latent plane under the stick-breaking mass link, its centre a system: the inner pair's mass falls below
/// its floor at one corner alone.
fn one_corner_tiny() -> SimConfig {
    let mut sim = latent();
    sim.plane.z0 = [0.1, -0.2, 0.3, -0.1, 0.2, 0.4, 0.0, 0.0];
    sim.plane.q1 = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 8.0, 0.0];
    sim.plane.q2 = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 8.0];
    let to = <StickBreaking as kernel::generated::links::Link<2, 3>>::NAME;
    *Block::Mass.of_mut(&mut sim.links) = switched(Block::Mass.of(&sim.links), to);
    let half = 2f64.powi(-10);
    sim.chart.window.half = [half; 2];
    let tiny = |sim: &SimConfig, at| {
        let out = Held::of(sim).expect("a chart").decode(at, sim);
        out.expect("a decode").degenerate == Some(Degenerate::M01Tiny)
    };
    for k in 0..1024 {
        let c = [
            (f64::from(k % 32) + 0.5) / 32.0,
            (f64::from(k / 32) + 0.5) / 32.0,
        ];
        for step in 0..32 {
            let c = [c[0], c[1] + f64::from(step) * half];
            let corners = [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]]
                .map(|s: [f64; 2]| tiny(&sim, [c[0] + s[0] * half, c[1] + s[1] * half]));
            if !tiny(&sim, c) && corners.iter().filter(|t| **t).count() == 1 {
                sim.chart.window.centre = c;
                return sim;
            }
        }
    }
    panic!("no quad has one such corner");
}

/// A declaration of the latent chart at `tier`.
fn latent_at(tier: Tier) -> Declaration {
    Declaration {
        tier: Some(tier),
        ..*declaration("Latent").expect("declared")
    }
}

/// Whether the latent chart is admitted when it declares `tier`.
fn tiered(tier: Tier) -> Result<(), Refusal> {
    let chart = kernel::chart::Latent {
        z0: [0.1; 8],
        q1: [0.5; 8],
        q2: [0.25; 8],
    };
    admitted::<Defaults, _>(&chart, &latent_at(tier), [0.4, 0.6], [1e-6; 2])
}

/// The (L_z, E) preset's key over a window of half-width `half` about `centre`.
fn window(p: Preset, centre: [f64; 2], half: f64) -> SimConfig {
    let mut sim = p.sim();
    sim.chart.window.centre = centre;
    sim.chart.window.half = [half; 2];
    sim
}

// Pass criterion: each case is refused for its own reason: a chart with no slope; a footprint across the infeasible
// edge of (L_z, E); a footprint on the shape sphere's centre; a tilt, a linear mapping, other links on
// a curved chart, and with a held L_z; a kernel variant the field does not decode; a degenerate centre; one degenerate
// corner; a slope that is not finite.
// Control: a quad clear of every kink, which is not refused.
type Case = (&'static str, Result<(), Refusal>, fn(&Refusal) -> bool);

fn refusals() -> Vec<Case> {
    let of = |sim: &SimConfig| linearise(sim).map(|_| ());
    let small = 2f64.powi(-20);
    let clear = || quad(&Preset::LzEnergy.sim(), 20);
    let mut tilted = clear();
    tilted.chart.id = tilted
        .chart
        .id
        .with_tilt(Some(ChartTilt {
            tau1: 5.0,
            tau2: 0.0,
            map: TiltMap::Sheet,
            x: 0,
            y: 0,
            pivot: [0.5, 0.5],
        }))
        .expect("a curved chart");
    let mut linear = clear();
    linear.chart.mapping[1] = Mapping::Linear;
    let mut linked = clear();
    linked.links = keys()[2].1.links.clone();
    let mut held = quad(&latent(), 20);
    held.chart.lz_star = Some(0.1);
    held.links = linked.links.clone();
    let mut variant = clear();
    variant.kernel_variant = KernelVariant::BringUp;
    let good = patch("clear", &clear());
    let mut no_system = good.centre;
    no_system.degenerate = Some(Degenerate::M01Tiny);
    let mut steep = good.slopes;
    steep[1][4] = f64::INFINITY;
    vec![
        ("no slope", tiered(Tier::None), |r| *r == Refusal::NoSlope),
        (
            "the edge of the feasible set",
            of(&window(Preset::LzEnergy, [0.4, small / 2.0], small)),
            |r| matches!(r, Refusal::Kink(_) | Refusal::Degenerate(_)),
        ),
        (
            "the sphere's centre",
            of(&window(Preset::ShapeSphere, [0.5, 0.5], small)),
            |r| matches!(r, Refusal::Kink(h) if h.cause == Cause::Site),
        ),
        ("a tilt", of(&tilted), |r| *r == Refusal::Keyed),
        ("a linear mapping", of(&linear), |r| *r == Refusal::Keyed),
        ("a held L_z", of(&held), |r| *r == Refusal::Keyed),
        ("other links", of(&linked), |r| *r == Refusal::Keyed),
        ("a variant", of(&variant), |r| {
            matches!(r, Refusal::Decode(_))
        }),
        (
            "a degenerate centre",
            assemble(no_system, good.slopes, good.half).map(|_| ()),
            |r| *r == Refusal::Degenerate(Degenerate::M01Tiny),
        ),
        ("a degenerate corner", of(&one_corner_tiny()), |r| {
            *r == Refusal::Degenerate(Degenerate::M01Tiny)
        }),
        (
            "an infinite slope",
            assemble(good.centre, steep, good.half).map(|_| ()),
            |r| *r == Refusal::NotFinite,
        ),
    ]
}

fn check_refused(cases: Vec<Case>) {
    for (name, got, right) in cases {
        match got {
            Ok(()) => panic!("{name}: patched, not refused"),
            Err(r) => assert!(right(&r), "{name}: refused as {r:?}"),
        }
    }
}

#[test]
fn quads_with_no_patch_are_refused() {
    check_refused(refusals());
}

validation::negative_control!(
    quads_with_no_patch_are_refused,
    "a clear quad is patched, so requiring its refusal must fail",
    expected = "patched, not refused",
    check_refused(vec![("clear", tiered(Tier::Exact), |_| true)])
);

// Pass criterion: the area factor of orthogonal columns of lengths 3 and 4 is 12; of a unit column and the same plus
// `2⁻³⁰` along another axis, `2⁻³⁰` to one part in 10⁶, where `|a|²|b|² − (a·b)²` rounds to 0; of parallel columns, 0.
// Each to `1e-12` relative otherwise. Control: that difference formula.
fn check_area(area: fn(&[Components; 2]) -> f64) {
    let e = |k: usize, x: f64| {
        let mut c = [0.0; 15];
        c[k] = x;
        c
    };
    assert!((area(&[e(2, 3.0), e(9, 4.0)]) - 12.0).abs() <= 1.2e-11);
    let tiny = 2f64.powi(-30);
    let mut near = e(0, 1.0);
    near[7] = tiny;
    let got = area(&[e(0, 1.0), near]);
    assert!(
        (got - tiny).abs() <= 1e-6 * tiny,
        "the near-parallel area is {got:e}, not {tiny:e}"
    );
    assert_eq!(area(&[e(0, 1.0), e(0, 2.0)]), 0.0);
    assert_eq!(area(&[e(0, 0.0), e(0, 2.0)]), 0.0);
}

#[test]
fn patch_area_is_the_gram_factor() {
    check_area(area);
}

validation::negative_control!(
    patch_area_is_the_gram_factor,
    "the difference of squares must fail near parallel columns",
    expected = "the near-parallel area is",
    check_area(|[a, b]| {
        let dot = |x: &Components, y: &Components| x.iter().zip(y).map(|(x, y)| x * y).sum::<f64>();
        (dot(a, a) * dot(b, b) - dot(a, b) * dot(a, b))
            .max(0.0)
            .sqrt()
    })
);

/// The latent leaves with end A at `x` more in one momentum below and left of `corner`.
struct CornerMoved {
    corner: [f64; 2],
    x: f64,
}

impl Leaves for CornerMoved {
    fn decode(&self, view: &View, p: [f64; 2]) -> Result<Decoded<f64>, PathError> {
        let mut d = LatentLeaves::<Defaults>::new().decode(view, p)?;
        if view.sim.plane.z0 == latent().plane.z0 && p[0] < self.corner[0] && p[1] < self.corner[1]
        {
            d.ic.p[0][0] += self.x;
        }
        Ok(d)
    }
}

/// A morph between two latent planes.
fn morph() -> Blend {
    let mut b = latent();
    b.plane.z0 = [-0.6, 0.45, -0.3, 0.25, 0.4, -0.15, -0.8, 0.6];
    let (a, b) = (View::latent(latent()), View::latent(b));
    Blend::new(a, b, BlendPath::BlockLine, 0.37).expect("a share")
}

// Pass criterion: a morph's quad with one corner that decodes to a NaN or an infinity is refused when it is probed.
// Control: the corner moved by nothing.
fn check_probed(x: f64) {
    let (centre, half) = ([0.3; 2], [2f64.powi(-15); 2]);
    let leaves = CornerMoved { corner: centre, x };
    let got = Probe::of(&morph(), &leaves, centre, half).map(|_| ());
    let refused = matches!(got, Err(Refusal::NotFinite | Refusal::Blank(_)));
    assert!(refused, "the corner is let through: {got:?}");
}

#[test]
fn a_morph_with_a_nan_corner_is_refused() {
    for x in [f64::NAN, f64::INFINITY] {
        check_probed(x);
    }
}

validation::negative_control!(
    a_morph_with_a_nan_corner_is_refused,
    "a sound corner must fail",
    expected = "the corner is let through",
    check_probed(0.0)
);

// Pass criterion: the check of a morph's patch refuses a NaN in any one corner, whichever it is folded after. Control:
// the corner moved by nothing.
fn check_admitted(x: f64) {
    let (centre, half, size) = ([0.3; 2], [2f64.powi(-15); 2], [16; 2]);
    let leaves = LatentLeaves::<Defaults>::new();
    let clean = Probe::of(&morph(), &leaves, centre, half).expect("a probe");
    assert!(clean.admit(clean.slopes(), size).is_ok());
    for k in 4..8 {
        let mut probe = clean.clone();
        probe.outer[k].1[9] += x;
        let got = probe.admit(probe.slopes(), size);
        assert!(got.is_err(), "corner {k} passes the check");
    }
}

#[test]
fn a_morphs_check_refuses_a_nan() {
    check_admitted(f64::NAN);
}

validation::negative_control!(
    a_morphs_check_refuses_a_nan,
    "a sound corner must fail",
    expected = "passes the check",
    check_admitted(0.0)
);

// Pass criterion: at level 22 of a latent plane whose centre holds a zero of either sign, every patched component that
// no slope moves has the centre's own bits at every sample. Control: the plain sum.
fn check_zeros(at: fn(&Linearised, [f64; 2]) -> Components) {
    let mut p = patch("latent", &quad(&latent(), 22));
    for k in [9, 10] {
        p.slopes[0][k] = 0.0;
        p.slopes[1][k] = 0.0;
    }
    p.centre.ic.p[0] = [0.0, -0.0];
    for i in 0..256 {
        let x = at(&p, delta(p.half, [16; 2], i));
        assert_eq!(
            [x[9], x[10]].map(f64::to_bits),
            [0.0f64, -0.0].map(f64::to_bits),
            "sample {i}: a zero changed sign"
        );
    }
}

#[test]
fn a_component_nothing_moves_keeps_its_bits() {
    check_zeros(|p, d| components(&p.at(d).ic));
}

validation::negative_control!(
    a_component_nothing_moves_keeps_its_bits,
    "the plain sum must fail",
    expected = "a zero changed sign",
    check_zeros(|p, d| {
        let x0 = components(&p.centre.ic);
        core::array::from_fn(|k| x0[k] + (p.slopes[0][k] * d[0] + p.slopes[1][k] * d[1]))
    })
);
