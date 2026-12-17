//! The field's decode of the key's curved charts, mappings, tilts and links. Each test's pass criterion is written
//! above it, before it was run.

use kernel::chart::{ChartDecode, Mapping as KMapping};
use kernel::decode::degenerate::Degenerate;
use kernel::generated::links::{
    Defaults, LinkParams, PeriodicBeta, Select, SigmoidAlpha, SoftmaxTanh, TanhQ,
};
use kernel::stage::decode::DecodeOut;

use super::*;
use crate::contract::links::{switched, Block};
use crate::contract::sim_config::{ChartTilt, Links, Mapping, SimConfig, TiltMap, Window};
use crate::outcome_presets::Preset;
use crate::quadtree::{Quad, QuadAddress};

/// A decode's words: the IC's every f64 bit pattern, then the tag.
type Words = (Vec<u64>, Option<Degenerate>);

/// The words of a decode.
fn words(o: &DecodeOut<f64>) -> Words {
    let ic = &o.ic;
    let mut w: Vec<u64> = ic.m.iter().map(|x| x.to_bits()).collect();
    for v in ic.r.iter().chain(&ic.p) {
        w.extend(v.iter().map(|x| x.to_bits()));
    }
    (w, o.degenerate)
}

/// The chart points of a `16 × 16` grid of `window`'s texel centres.
fn grid(window: &Window) -> Vec<[f64; 2]> {
    let n = 16;
    (0..n * n)
        .map(|i| {
            let s = ((i % n) as f64 + 0.5) / n as f64;
            let t = ((i / n) as f64 + 0.5) / n as f64;
            window.at(s, t)
        })
        .collect()
}

/// Every curved chart's preset.
const CURVED: [Preset; 6] = [
    Preset::LzEnergy,
    Preset::RotatingSimplex,
    Preset::BurrauThetaK,
    Preset::BurrauThetaLz,
    Preset::BurrauThetaDeltaM,
    Preset::ShapeSphere,
];

/// `sim`'s pixel at `uv` through the kernel wrapper under the default links, never the bare chart's decode.
fn wrapped(held: &Held, uv: [f64; 2], sim: &SimConfig) -> DecodeOut<f64> {
    fn run<C: Curve>(c: &Curved<C>, uv: [f64; 2], sim: &SimConfig) -> DecodeOut<f64> {
        let pixel = Pixel {
            curved: c,
            uv,
            params: LinkParams::DEFAULT,
            lz_star: sim.chart.lz_star.map(narrowed),
        };
        select(&Links::defaults(), pixel)
            .expect("the default links")
            .expect("a decode")
    }
    match held {
        Held::InvariantLe(c) => run(c, uv, sim),
        Held::MassSimplex(c) => run(c, uv, sim),
        Held::BurrauThetaK(c) => run(c, uv, sim),
        Held::BurrauThetaLz(c) => run(c, uv, sim),
        Held::BurrauThetaDeltaM(c) => run(c, uv, sim),
        Held::ShapeSphere(c) => run(c, uv, sim),
        _ => panic!("not a curved chart"),
    }
}

/// `sim` with its chart's tilt `t`.
fn tilted(sim: &SimConfig, t: Option<ChartTilt>) -> SimConfig {
    let mut s = sim.clone();
    s.chart.id = s.chart.id.with_tilt(t).expect("a curved chart");
    s
}

/// A tilt of `tau1` degrees into `x` about the centre of the chart's square.
fn tilt(tau1: f64, x: u32) -> ChartTilt {
    ChartTilt {
        tau1,
        tau2: 0.0,
        map: TiltMap::Sheet,
        x,
        y: x,
        pivot: [0.5, 0.5],
    }
}

/// A hidden coordinate of each curved chart, the target a tilt in these tests takes.
fn target(p: Preset) -> u32 {
    use kernel::chart::construction::{HELD_K, HELD_LZ, NU0};
    match p {
        Preset::LzEnergy => 0,
        Preset::RotatingSimplex | Preset::BurrauThetaDeltaM => 3,
        Preset::BurrauThetaK => HELD_LZ,
        Preset::BurrauThetaLz => HELD_K,
        Preset::ShapeSphere => 6,
        _ => NU0,
    }
}

// Pass criterion, written before the run: on every curved chart's preset, the kernel wrapper that holds the chart's
// hidden coordinates decodes each of 256 pixels, untilted under the default links, to the bare chart's decode bit for
// bit, IC and tag; so a key's first tilt step or link change starts from today's field. Control: the same comparison
// with a 1° tilt fails.
fn check_wrapped_is_bare(tau1: f64) {
    for p in CURVED {
        let base = p.sim();
        let sim = match tau1 {
            0.0 => base.clone(),
            _ => tilted(&base, Some(tilt(tau1, target(p)))),
        };
        let held = Held::of(&sim).expect("a chart");
        let bare = Held::of(&base).expect("a chart");
        for uv in grid(&sim.chart.window) {
            let want = Decode::decode(&bare, uv, &base).expect("a decode");
            assert_eq!(
                words(&wrapped(&held, uv, &sim)),
                words(&want),
                "{p:?} at {uv:?}: the wrapper's decode is not the bare chart's"
            );
        }
    }
}

#[test]
fn wrapped_untilted_is_the_bare_chart() {
    check_wrapped_is_bare(0.0);
}

validation::negative_control!(
    wrapped_untilted_is_the_bare_chart,
    "a 1° tilt compared with the untilted bare chart",
    expected = "the wrapper's decode is not the bare chart's",
    check_wrapped_is_bare(1.0)
);

// Pass criterion, written before the run: a 20° tilt of the shape sphere into the mass logit `z_μ₁` (index 6) about
// the square's centre decodes the pixel `(s, t)` as the untilted sphere at the placed point `c + R·(s − c, t − c)`, its
// `z_μ₁` moved by the slider span times `R`'s offset row, each IC component within 1e-12; at the pivot the decode is
// the untilted one bit for bit; and off the pivot the masses differ from the untilted pixel's by more than 1e-3.
// Control: the offset applied to the other mass logit (index 7) fails the 1e-12 comparison.
fn check_sphere_tilt(offset_into: usize) {
    let base = Preset::ShapeSphere.sim();
    let t = tilt(20.0, 6);
    let sim = tilted(&base, Some(t));
    let held = Held::of(&sim).expect("a chart");
    let Held::ShapeSphere(c) = held else {
        panic!("the shape sphere")
    };
    let [c1, c2] = t.spec().columns();
    let span = crate::path::LATENT_SPAN;
    let mut moved = false;
    for uv in grid(&sim.chart.window) {
        let got = Decode::decode(&held, uv, &sim).expect("a decode");
        let du = uv[0] - 0.5;
        let dv = uv[1] - 0.5;
        let point = [
            0.5 + (c1[0] * du + c2[0] * dv),
            0.5 + (c1[1] * du + c2[1] * dv),
        ];
        // The sphere's own decode with the offset on the one logit: its `π` is the chart's f32 one widened, as the
        // field's is, so the comparison is not of two `π`s.
        let offset = span * (c1[2] * du + c2[2] * dv) + -0.0;
        let shift = Shift::one(offset_into as u32, offset);
        let want = c.chart.decode_shifted::<Defaults, f64>(
            point[0],
            point[1],
            &shift,
            &LinkParams::DEFAULT,
        );
        let pairs = got.ic.m.iter().zip(&want.ic.m).chain(
            got.ic
                .r
                .iter()
                .chain(&got.ic.p)
                .flatten()
                .zip(want.ic.r.iter().chain(&want.ic.p).flatten()),
        );
        for (g, w) in pairs {
            assert!(
                (g - w).abs() <= 1e-12,
                "at {uv:?} the tilted decode is {g}, the sphere at the placed point {w}"
            );
        }
        let flat = Decode::decode(&Held::of(&base).expect("a chart"), uv, &base).expect("a decode");
        moved |= (got.ic.m[0] - flat.ic.m[0]).abs() > 1e-3;
    }
    let centre = Decode::decode(&held, [0.5, 0.5], &sim).expect("a decode");
    let flat =
        Decode::decode(&Held::of(&base).expect("a chart"), [0.5, 0.5], &base).expect("a decode");
    assert_eq!(words(&centre), words(&flat), "the pivot moved");
    assert!(moved, "the tilt moved no pixel's masses");
}

#[test]
fn shape_sphere_tilt_into_a_mass_logit() {
    check_sphere_tilt(6);
}

validation::negative_control!(
    shape_sphere_tilt_into_a_mass_logit,
    "the tilt's offset applied to the other mass logit",
    expected = "the tilted decode is",
    check_sphere_tilt(7)
);

// Pass criterion, written before the run: a tilted chart's pixel at one chart point decodes the same, bit for bit,
// under the sim keys of two quads that both hold the point (the root and its lower-left child, each with its own
// rectangle as the window), on every curved chart: the pivot is the key's, not a window's. Control: a pivot taken from
// each quad's window centre differs at some point.
fn check_quad_independent(pivot_from_window: bool) {
    for p in CURVED {
        let anchor = tilted(&p.sim(), Some(tilt(25.0, target(p))));
        let quads = [
            Quad {
                address: QuadAddress::root(),
                n: 8,
            },
            Quad {
                address: QuadAddress {
                    level: 1,
                    i: 0,
                    j: 0,
                },
                n: 8,
            },
        ];
        let keys = quads.map(|q| {
            let s = q.sim(&anchor);
            match pivot_from_window {
                false => s,
                true => {
                    let mut t = tilt(25.0, target(p));
                    t.pivot = s.chart.window.centre;
                    tilted(&s, Some(t))
                }
            }
        });
        let child = quads[1].sim(&anchor).chart.window;
        for uv in grid(&child) {
            let [a, b] = [&keys[0], &keys[1]].map(|k| {
                words(&Decode::decode(&Held::of(k).expect("a chart"), uv, k).expect("a decode"))
            });
            assert_eq!(
                a, b,
                "{p:?} at {uv:?}: two quads decode one point differently"
            );
        }
    }
}

#[test]
fn tilt_is_the_same_in_every_quad() {
    check_quad_independent(false);
}

validation::negative_control!(
    tilt_is_the_same_in_every_quad,
    "each quad's pivot at its own window's centre",
    expected = "two quads decode one point differently",
    check_quad_independent(true)
);

/// The pixels of `sim`'s `16 × 16` grid that the decode tags infeasible.
fn infeasible(sim: &SimConfig) -> usize {
    let held = Held::of(sim).expect("a chart");
    grid(&sim.chart.window)
        .into_iter()
        .filter(|uv| {
            Decode::decode(&held, *uv, sim)
                .expect("a decode")
                .degenerate
                == Some(Degenerate::InvariantInfeasible)
        })
        .count()
}

// Pass criterion, written before the run: on (L_z, E) every pixel of the warped chart is a system (no pixel tagged
// infeasible). Written after a probe, which found that the preset's `γ_K = 1` makes the energy warp
// `K = K_max·t^γ_K` linear: with the energy axis (vertical) linear every pixel decodes bit for bit as warped, and with
// the `L_z` axis (horizontal) linear, over `±L_max(K_max)` at every row, 88 of 256 pixels fall outside the parabola.
// Control: the infeasible-pixel check on the warped key fails. `vertical_mapping_reaches_the_decode` covers `γ_K ≠ 1`.
fn tags(mapping: [Mapping; 2]) -> (usize, Vec<Words>) {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.mapping = mapping;
    let held = Held::of(&sim).expect("a chart");
    let all: Vec<_> = grid(&sim.chart.window)
        .into_iter()
        .map(|uv| words(&Decode::decode(&held, uv, &sim).expect("a decode")))
        .collect();
    (infeasible(&sim), all)
}

#[test]
fn linear_axes_on_lz_energy() {
    let (warped, w) = tags([Mapping::Warped; 2]);
    let (e_linear, e) = tags([Mapping::Warped, Mapping::Linear]);
    let (lz_linear, _) = tags([Mapping::Linear, Mapping::Warped]);
    println!(
        "(L_z, E) 16×16 infeasible: warped {warped}, E linear {e_linear}, L_z linear {lz_linear}"
    );
    assert_eq!(warped, 0, "the warped chart has infeasible pixels");
    assert!(w == e, "E linear at γ_K = 1 is not the warped field");
    assert!(lz_linear > 0, "the linear L_z axis has no infeasible pixel");
    assert_eq!(lz_linear, 88, "the linear L_z axis's infeasible pixels");
}

validation::negative_control!(
    linear_axes_on_lz_energy,
    "the linear check run on the warped key",
    expected = "has no infeasible pixel",
    assert!(
        tags([Mapping::Warped; 2]).0 > 0,
        "the linear L_z axis has no infeasible pixel"
    )
);

/// (L_z, E) at `γ_K = 2` with the energy axis linear, decoded by the field, against the kernel's `Mapped` under
/// `expected`; whether any pixel differs from the same key warped.
fn check_vertical_mapping(expected: [KMapping; 2]) -> bool {
    use crate::contract::sim_config::ChartId;
    let mut warped = Preset::LzEnergy.sim();
    if let ChartId::InvariantLe { gamma_k, .. } = &mut warped.chart.id {
        *gamma_k = 2.0;
    }
    let mut linear = warped.clone();
    linear.chart.mapping = [Mapping::Warped, Mapping::Linear];
    let (hw, hl) = (
        Held::of(&warped).expect("a chart"),
        Held::of(&linear).expect("a chart"),
    );
    let Held::InvariantLe(c) = &hl else {
        panic!("not (L_z, E)")
    };
    let kernel = kernel::chart::Mapped::<_, Defaults>::new(c.chart, expected);
    let mut differs = false;
    for uv in grid(&linear.chart.window) {
        let got = Decode::decode(&hl, uv, &linear).expect("a decode");
        let want = kernel.decode_at_params::<Defaults, f64>(uv[0], uv[1], &LinkParams::DEFAULT);
        let want = DecodeOut {
            ic: want.ic,
            descriptor: want.descriptor,
            degenerate: want.degenerate,
        };
        assert_eq!(
            words(&got),
            words(&want),
            "at {uv:?} the field is not the kernel's mapping"
        );
        differs |= words(&got) != words(&Decode::decode(&hw, uv, &warped).expect("a decode"));
    }
    differs
}

// Pass criterion, written before the run: on (L_z, E) at `γ_K = 2`, where the energy warp is not linear, the field
// with the energy axis linear decodes every pixel bit for bit as the kernel's `Mapped` with `[Warped, Linear]`, and
// some pixel differs from the same key warped. Control: the kernel's `Mapped` with both axes warped, which the field's
// linear axis must not match.
#[test]
fn vertical_mapping_reaches_the_decode() {
    assert!(
        check_vertical_mapping([KMapping::Warped, KMapping::Linear]),
        "the linear energy axis changed no pixel at γ_K = 2"
    );
}

validation::negative_control!(
    vertical_mapping_reaches_the_decode,
    "the field's linear energy axis compared with the kernel's warped one",
    expected = "the field is not the kernel's mapping",
    {
        check_vertical_mapping([KMapping::Warped; 2]);
    }
);

/// The Momenta row switched to `tanh_q` and the mass link's `mu_max` moved.
fn other_links() -> Links {
    let mut l = Links::defaults();
    *Block::Momenta.of_mut(&mut l) = switched(Block::Momenta.of(&l), "tanh_q");
    if let Some(mu) = l.mass.params.values_mut().next() {
        *mu *= 0.5;
    }
    l
}

/// `sim` with its held mass and momentum controls off zero, where every link of a block agrees (softmax of equal logits
/// is equal masses, and every momentum link maps 0 to the box's centre).
fn off_zero(mut sim: SimConfig) -> SimConfig {
    use crate::contract::sim_config::ChartId;
    match &mut sim.chart.id {
        ChartId::InvariantLe { z_mass, .. } => *z_mass = [0.4, -0.3],
        ChartId::ShapeSphere { z_mass, z_mom, .. } => {
            *z_mass = [0.4, -0.3];
            *z_mom = [0.3, -0.2, 0.5, 0.1];
        }
        _ => {}
    }
    sim
}

/// A latent key whose plane crosses mass logits and momentum controls off zero, where the links disagree: the presets'
/// plane is all zeros, a point every link maps alike.
fn latent_off_zero() -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.id = crate::contract::sim_config::ChartId::Latent;
    sim.plane.z0 = [0.1, -0.2, 0.3, -0.1, 0.2, 0.4, 0.4, -0.3];
    sim.plane.q1 = [0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5, 0.0];
    sim.plane.q2 = [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
    sim
}

/// The selection `other_links` names.
type Other = Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;

// Pass criterion, written before the run: under other links (tanh momenta, half the mass link's `μ_max`) the field's
// decode on the latent chart, on (L_z, E) and on the shape sphere is, pixel by pixel and bit for bit, the kernel's decode under that
// selection at those parameters, and it differs from the default links' decode at some pixel. Control: the default
// selection compared with it fails.
fn check_links<S: Selection>() {
    let links = other_links();
    let params = links.link_params();
    assert_ne!(params, LinkParams::DEFAULT, "the parameters did not move");
    let mut differs = false;
    for (p, base) in [
        ("latent", latent_off_zero()),
        ("(L_z, E)", off_zero(Preset::LzEnergy.sim())),
        ("shape sphere", off_zero(Preset::ShapeSphere.sim())),
    ] {
        let mut sim = base.clone();
        sim.links = links.clone();
        let held = Held::of(&sim).expect("a chart");
        for uv in grid(&sim.chart.window) {
            let got = Decode::decode(&held, uv, &sim).expect("a decode");
            let want = match &held {
                Held::InvariantLe(c) => {
                    let m = kernel::chart::Mapped::<_, S>::new(c.chart, [KMapping::Warped; 2]);
                    m.decode_at_params::<S, f64>(uv[0], uv[1], &params)
                }
                Held::ShapeSphere(c) => c.chart.decode_at_params::<S, f64>(uv[0], uv[1], &params),
                Held::Latent(c) => c.decode_at_params::<S, f64>(uv[0], uv[1], &params),
                _ => unreachable!(),
            };
            assert_eq!(
                words(&got).0,
                words(&DecodeOut {
                    ic: want.ic,
                    descriptor: want.descriptor,
                    degenerate: want.degenerate
                })
                .0,
                "{p} at {uv:?}: the field's decode is not the key's links'"
            );
            let default =
                Decode::decode(&Held::of(&base).expect("a chart"), uv, &base).expect("a decode");
            differs |= words(&got) != words(&default);
        }
    }
    assert!(differs, "the links changed no pixel");
}

#[test]
fn the_key_links_reach_the_decode() {
    check_links::<Other>();
}

validation::negative_control!(
    the_key_links_reach_the_decode,
    "the default selection compared with the key's other links",
    expected = "the field's decode is not the key's links'",
    check_links::<Defaults>()
);

// Pass criterion, written before the run: a tilt is part of the quad cache's identity: two keys differing only in
// their chart's tilt (or only in its angle) make different quad keys, and the same tilt makes the same key. Control:
// the comparison made with the tilt stripped from both keys finds them equal.
fn check_tilt_keyed(strip: bool) {
    use crate::quadtree::cache::{QuadKey, Source};
    let base = Preset::ShapeSphere.sim();
    let quad = Quad::root(8);
    let a = tilted(&base, Some(tilt(10.0, 6)));
    let b = tilted(&base, Some(tilt(11.0, 6)));
    let [a, b] = [a, b].map(|s| match strip {
        false => s,
        true => tilted(&s, None),
    });
    let ka = QuadKey::from(&a, &quad, Source::cpu());
    let kb = QuadKey::from(&b, &quad, Source::cpu());
    assert!(ka != kb, "two tilts make one quad key");
    assert!(
        ka == QuadKey::from(&a, &quad, Source::cpu()),
        "one tilt, two keys"
    );
}

#[test]
fn the_tilt_is_in_the_quad_key() {
    check_tilt_keyed(false);
}

validation::negative_control!(
    the_tilt_is_in_the_quad_key,
    "the tilt stripped from both keys",
    expected = "two tilts make one quad key",
    check_tilt_keyed(true)
);

// Pass criterion, written before the run: the chart group serialises its tilt and the held `K`'s warp and reads them
// back equal; a record with the tilt's pivot stripped is refused, never read under a default. Control: the stripped
// record accepted fails the refusal check.
fn check_tilt_serialised(strip: bool) {
    let sim = tilted(
        &Preset::BurrauThetaLz.sim(),
        Some(tilt(15.0, target(Preset::BurrauThetaLz))),
    );
    let text = serde_json::to_string(&sim.chart).expect("a text");
    assert!(
        text.contains("\"held_k\"") && text.contains("\"pivot\""),
        "{text}"
    );
    let back: crate::contract::sim_config::Chart = serde_json::from_str(&text).expect("read back");
    assert_eq!(back, sim.chart, "the chart group did not round-trip");
    let stripped = match strip {
        false => text.replace(",\"pivot\":[0.5,0.5]", ""),
        true => text.clone(),
    };
    assert!(
        serde_json::from_str::<crate::contract::sim_config::Chart>(&stripped).is_err(),
        "a record without the pivot was read"
    );
}

#[test]
fn the_tilt_round_trips_and_is_required() {
    check_tilt_serialised(false);
}

validation::negative_control!(
    the_tilt_round_trips_and_is_required,
    "the record with its pivot kept, read as the stripped one",
    expected = "a record without the pivot was read",
    check_tilt_serialised(true)
);

// Pass criterion, written before the run: the shape sphere's tilt targets are its four momentum controls and its two
// mass logits, `[2, 3, 4, 5, 6, 7]`, and (L_z, E)'s its frozen shape and mass controls, `[0, 1, 6, 7]`; the latent
// chart, whose tilt is its basis, offers none. Control: a list that also offers a coordinate the chart's axes write
// (the shape sphere's `z_α`, 0) fails.
fn check_targets(extra: Option<u32>) {
    let mut sphere = targets(&Preset::ShapeSphere.sim());
    sphere.extend(extra);
    for p in CURVED {
        println!("{p:?}: {:?}", targets(&p.sim()));
    }
    assert_eq!(sphere, vec![2, 3, 4, 5, 6, 7], "the shape sphere's targets");
    assert_eq!(
        targets(&Preset::LzEnergy.sim()),
        vec![0, 1, 6, 7],
        "(L_z, E)'s targets"
    );
    let mut latent = Preset::LzEnergy.sim();
    latent.chart.id = crate::contract::sim_config::ChartId::Latent;
    assert!(
        targets(&latent).is_empty(),
        "the latent chart offers targets"
    );
}

#[test]
fn each_chart_offers_its_hidden_coordinates() {
    check_targets(None);
}

validation::negative_control!(
    each_chart_offers_its_hidden_coordinates,
    "the shape sphere offering z_α too",
    expected = "the shape sphere's targets",
    check_targets(Some(0))
);

/// A field decode at `uv` under `sim`: the field's own, or a stand-in for the control.
type FieldDecode = fn(&Held, [f64; 2], &SimConfig) -> DecodeOut<f64>;

/// The rotating simplex's tilted decode with no check of the placed cell: the decode a field that skipped the check
/// would march.
fn unchecked(held: &Held, uv: [f64; 2], sim: &SimConfig) -> DecodeOut<f64> {
    let Held::MassSimplex(c) = held else {
        panic!("not the rotating simplex")
    };
    let tilt = c.tilt.as_ref().expect("a tilt");
    let at = tilt.place(uv[0], uv[1]);
    let ([x, y], two) = tilt.targets();
    let shift = Shift::pair(x, at.offsets[0], y, at.offsets[1], two);
    let chart = c.chart.wrap::<Defaults>(c.mapping);
    let decoded = chart.decode_shifted::<Defaults, f64>(
        at.point[0],
        at.point[1],
        &shift,
        &LinkParams::DEFAULT,
    );
    let (d, _) = kernel::decode::hold::apply_shared(
        decoded,
        None,
        chart.forbids_energy_normalisation(),
        sim.chart.lz_star.map(narrowed),
        chart.lz_hold(),
    );
    DecodeOut {
        ic: d.ic,
        descriptor: d.descriptor,
        degenerate: d.degenerate,
    }
}

// Pass criterion, written before the run: on the rotating simplex leaned τ₁ = τ₂ = 60° into ν₀ about the window's
// centre, every pixel of a 16 × 16 grid whose `ν₀ + d` lies outside (0, 1) decodes tagged as no system (the chart's
// layer 2 refuses it), at least one pixel does, and every pixel the kernel's own check accepts decodes bit for bit as
// the chart's shifted decode at its placement. Control: the shifted decode with no check, which leaves the pixels
// outside the family untagged.
fn check_refused_outside(decode: FieldDecode) {
    use kernel::chart::construction::NU0;
    use kernel::chart::ValidationResult;
    let base = Preset::RotatingSimplex.sim();
    let nu0 = match base.chart.id {
        crate::contract::sim_config::ChartId::MassSimplex { nu0, .. } => nu0,
        _ => panic!("not the rotating simplex"),
    };
    let lean = ChartTilt {
        tau1: 60.0,
        tau2: 60.0,
        map: TiltMap::Lean,
        x: NU0,
        y: NU0,
        pivot: [0.5, 0.5],
    };
    let sim = tilted(&base, Some(lean));
    let held = Held::of(&sim).expect("a chart");
    let Held::MassSimplex(c) = &held else {
        panic!("not the rotating simplex")
    };
    let tilt = c.tilt.as_ref().expect("a tilt");
    let (mut outside, mut inside) = (0, 0);
    for uv in grid(&sim.chart.window) {
        let got = decode(&held, uv, &sim);
        let at = tilt.place(uv[0], uv[1]);
        let nu = nu0 + at.offsets[0];
        if !(nu > 0.0 && nu < 1.0) {
            outside += 1;
            assert_eq!(
                got.degenerate,
                Some(Degenerate::InvariantInfeasible),
                "ν = {nu} at {uv:?} is marched as a system"
            );
        }
        let ([x, y], two) = tilt.targets();
        let shift = Shift::pair(x, at.offsets[0], y, at.offsets[1], two);
        let check = c.chart.wrap::<Defaults>(c.mapping).validate_shifted(
            at.point[0],
            at.point[1],
            &shift,
            &LinkParams::DEFAULT,
        );
        if check == ValidationResult::Valid {
            inside += 1;
            assert_eq!(
                words(&got),
                words(&unchecked(&held, uv, &sim)),
                "an accepted pixel at {uv:?} is not the shifted decode"
            );
        }
    }
    assert!(
        outside > 0,
        "no pixel leaves (0, 1): the fixture tests nothing"
    );
    assert!(inside > 0, "no pixel is accepted");
}

#[test]
fn tilted_cells_outside_the_family_are_no_system() {
    check_refused_outside(|held, uv, sim| Decode::decode(held, uv, sim).expect("a decode"));
}

validation::negative_control!(
    tilted_cells_outside_the_family_are_no_system,
    "the shifted decode marched with no check of the placed cell",
    expected = "is marched as a system",
    check_refused_outside(unchecked)
);
