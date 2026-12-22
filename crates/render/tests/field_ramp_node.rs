//! A field ramp is one shipped node per slot (`map/field_ramp`, `brightness/field_ramp`, `post/field_ramp`) with the
//! field, curve, range, polarity and ramp as its parameters. Pass criteria, written before the runs:
//!
//! - For every readable scalar field and each slot (colour, brightness, and the brightness ramp's post), the shipped
//!   node made as the field's default ramp is, as code, comments, blank lines and trailing white space aside, the text
//!   the field's own generated ramp was (`tests/data/field_ramps_before.txt`, written by the generator as it was):
//!   equal as text, so the kept code of any stain holding it, in either view, is the code it was. Code equal is
//!   picture equal: nothing else about the occupant differs.
//! - Its declared uniforms (name, type, default, range) and its inputs are the generated ramp's
//!   (`tests/data/field_ramp_uniforms.txt`), the block bound to the shader and the values it starts at. The baked
//!   parameters are in no block.
//! - Every generated-ramp code digest in `tests/data/declared_code.txt` stays as it was: that file is not touched by
//!   this change, and `declared_code.rs` builds those rows through the node.
//! - Every row's scene builds on the CPU, and the rows whose field no setter writes are the ones `UNWRITTEN` lists:
//!   those are drawn on the states and the fresh sample only.
//! - On a GPU (where there is an adapter): for every row, the picture of the shipped node made as the field's default
//!   ramp equals, bit for bit in all four channels of every pixel, the picture of the generated text it replaces,
//!   over a row of samples holding the field's NaN, both infinities, the −1 sentinel, zero, a tiny and a huge value,
//!   a decode_failed, a sim_failed and two reserved states, a pixel the chart forbids, and the fresh sample's unset
//!   d_min. Zero pixels differ. Control: the node of the next field differs in some pixel.
//! - The ramps the golden scenes and the checked-in runtime copies draw, which are not the defaults (`d_min` and
//!   `length` by their own constructors, every other field on `lin` over [0, 1] on viridis), are the node as the
//!   generator wrote them (`tests/data/field_ramp_specs_before.txt`, 42 fields): code and bound uniforms equal.
//! - Every setting of the node assembles through the one assembler on the CPU: each curve, each end of a `lin` range as
//!   a value, measured or the horizon, symmetric or not, each ramp and the node's gradient, either polarity, as a colour
//!   and as a lightness with its post, on the FTLE, a field with a drift's band, and `d_min`. A gradient's
//!   default is the ramp's own stops. Control: a ramp calling a function that does not exist does not assemble.
//! - Controls: the node taken as another field, another curve, the other polarity or another ramp is another code, and
//!   the comparison says so.

use std::collections::BTreeMap;

use ledger::gen::numeric::End;
use render::assemble::{self, Kind, Occupant, PortType, Shape};
use render::codegen::Slot;
use render::colour::defaults::{self, Resolve};
use render::colour::field_ramp::{Compaction, FieldRamp, Lut, Map, Polarity, Ramp};
use render::registry::ZERO_SOURCE;
use validation::golden_scene::{render_stain, row_scene, Colouring};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The generated ramps' code, one block a row, with the `// @uniform` lines they declared (`code` leaves them out).
const CODE: &str = include_str!("data/field_ramps_before.txt");
const UNIFORMS: &str = include_str!("data/field_ramp_uniforms.txt");

fn sim_key(name: &str) -> Option<f64> {
    matches!(name, "eps_E" | "eps_L").then_some(1.0 / 1_048_576.0)
}

/// `source` with every `//` comment, trailing white space and blank line dropped.
fn code(source: &str) -> String {
    source
        .lines()
        .map(|l| l.split_once("//").map_or(l, |(c, _)| c).trim_end())
        .filter(|l| !l.trim().is_empty())
        .map(|l| format!("{l}\n"))
        .collect()
}

/// The fixture's code, by `<field> <colour | brightness | post>`.
fn before() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut name = String::new();
    for line in CODE.lines() {
        if let Some(n) = line.strip_prefix("=== ") {
            name = n.to_owned();
        } else {
            let text: &mut String = out.entry(name.clone()).or_default();
            text.push_str(line);
            text.push('\n');
        }
    }
    out
}

/// The fixture's declared uniforms and input count, by the same names.
fn uniforms_before() -> BTreeMap<String, String> {
    UNIFORMS
        .lines()
        .filter_map(|l| l.split_once(": inputs "))
        .map(|(n, rest)| (n.to_owned(), rest.to_owned()))
        .collect()
}

/// The fixture's name for `slot`.
fn slot_name(slot: Slot) -> &'static str {
    match slot {
        Slot::Colour => "colour",
        Slot::Brightness => "brightness",
    }
}

/// A map node's declared uniforms and input count, written as the fixture writes them: the bound ones, in order.
fn declared(text: &str) -> String {
    let d = assemble::declaration(Kind::Map, &Occupant::Custom(text.to_owned()))
        .unwrap_or_else(|e| panic!("{e}"));
    let u: Vec<String> = d
        .uniforms
        .iter()
        .filter(|u| !u.is_baked())
        .map(|u| {
            format!(
                "{}:{}={:?}{}",
                u.name,
                u.ty.wgsl(),
                u.default,
                u.range.map(|r| format!(" {r:?}")).unwrap_or_default()
            )
        })
        .collect();
    format!("{}; {}", d.inputs.len(), u.join("; "))
}

/// Every scalar field's default ramp in `slot`, by field.
fn ramps(slot: Slot) -> Vec<(String, FieldRamp)> {
    let l = ledger::payload::ledger();
    let resolve = Resolve { sim_key: &sim_key };
    ledger::gen::validate(&l)
        .unwrap_or_else(|e| panic!("{e}"))
        .iter()
        .filter_map(|e| {
            defaults::field_ramp(e, slot, &resolve)
                .ok()
                .map(|r| (e.name.to_owned(), r))
        })
        .collect()
}

/// Every field's rows (its colour ramp, its brightness ramp and its post), made by `how` from the field's default
/// ramp, each held to the fixture.
fn check(how: &dyn Fn(&FieldRamp) -> FieldRamp) {
    let (code_before, uniforms) = (before(), uniforms_before());
    let mut rows = 0;
    for slot in [Slot::Colour, Slot::Brightness] {
        for (field, ramp) in ramps(slot) {
            let ramp = how(&ramp);
            let mut made = vec![(slot_name(slot), slot.shape())];
            if slot == Slot::Brightness {
                made.push(("post", Shape::Recolour));
            }
            for (name, shape) in made {
                let row = format!("{field} {name}");
                let text = ramp
                    .node_text(shape)
                    .unwrap_or_else(|e| panic!("{row}: {e}"));
                assert_eq!(
                    code(&text),
                    code(&code_before[&row]),
                    "{row}: the node's code is not the generated ramp's"
                );
                assert_eq!(
                    declared(&text),
                    uniforms[&row],
                    "{row}: the node's declared uniforms are not the generated ramp's"
                );
                rows += 1;
            }
        }
    }
    assert_eq!(rows, code_before.len(), "every generated ramp is checked");
    println!("rows checked against the generated ramps: {rows}");
}

#[test]
fn every_default_ramp_is_the_node_as_it_was() {
    check(&|r| r.clone());
}

/// `ramp` with its field read as the next scalar field.
fn next_field(ramp: &FieldRamp) -> FieldRamp {
    let fields: Vec<String> = ramps(Slot::Colour).into_iter().map(|(f, _)| f).collect();
    let at = fields
        .iter()
        .position(|f| f == ramp.field.field)
        .unwrap_or(0);
    let next = &fields[(at + 1) % fields.len()];
    let mut out = ramp.clone();
    out.field =
        render::colour::field_ramp::ScalarField::payload(next).unwrap_or_else(|e| panic!("{e}"));
    out
}

negative_control!(
    every_default_ramp_is_the_node_as_it_was,
    "the node made as the next field",
    expected = "is not the generated ramp's",
    check(&next_field)
);

/// Whether `how` changes the code of every ramp's node in each slot it makes: a parameter that is not in the code
/// would draw the picture it did before.
fn check_changes(what: &str, how: &dyn Fn(&FieldRamp) -> FieldRamp) {
    let mut checked = 0;
    for slot in [Slot::Colour, Slot::Brightness] {
        for (field, ramp) in ramps(slot) {
            let shape = slot.shape();
            let (was, now) = (ramp.node_text(shape), how(&ramp).node_text(shape));
            let (was, now) = (
                was.unwrap_or_else(|e| panic!("{field}: {e}")),
                now.unwrap_or_else(|e| panic!("{field}: {e}")),
            );
            assert_ne!(
                code(&was),
                code(&now),
                "{field} {}: {what} did not change the code",
                shape.function()
            );
            checked += 1;
        }
    }
    println!("ramps checked: {checked}");
}

/// The curve every ramp is not on, as far as the code can tell: flag compacts to a different form from every other.
fn flag(r: &FieldRamp) -> FieldRamp {
    FieldRamp {
        compaction: Compaction::Flag,
        ..r.clone()
    }
}

fn other_polarity(r: &FieldRamp) -> FieldRamp {
    let flipped = match r.polarity {
        Polarity::High => Polarity::Low,
        Polarity::Low => Polarity::High,
    };
    r.clone().with_polarity(flipped)
}

/// A colour ramp on a lookup table it is not on; a lightness has no ramp, so it is left as it is.
fn other_ramp(r: &FieldRamp) -> FieldRamp {
    let table = match &r.map {
        Map::Ramp(m) if **m == Ramp::Lut(Lut::Magma) => Lut::Viridis,
        _ => Lut::Magma,
    };
    FieldRamp {
        map: match &r.map {
            Map::Ramp(_) => Map::ramp(Ramp::Lut(table)),
            Map::Lightness => Map::Lightness,
        },
        ..r.clone()
    }
}

#[test]
fn the_field_is_in_the_code() {
    check_changes("the next field", &next_field);
}

negative_control!(
    the_field_is_in_the_code,
    "a change that leaves the field as it is",
    expected = "did not change the code",
    check_changes("the same field", &|r| r.clone())
);

#[test]
fn the_curve_is_in_the_code() {
    check_changes("the flag curve", &|r| match r.compaction {
        Compaction::Flag => FieldRamp {
            compaction: Compaction::Log { eps: 1.0 },
            ..r.clone()
        },
        _ => flag(r),
    });
}

negative_control!(
    the_curve_is_in_the_code,
    "a change that leaves the curve as it is",
    expected = "did not change the code",
    check_changes("the same curve", &|r| r.clone())
);

#[test]
fn the_polarity_is_in_the_code() {
    check_changes("the other polarity", &other_polarity);
}

negative_control!(
    the_polarity_is_in_the_code,
    "a change that leaves the polarity as it is",
    expected = "did not change the code",
    check_changes("the same polarity", &|r| r.clone())
);

/// Whether `how` changes the code of every colour ramp's node: a lightness has no ramp, so only the colour slot.
fn check_ramp_changes(how: &dyn Fn(&FieldRamp) -> FieldRamp) {
    let mut checked = 0;
    for (field, ramp) in ramps(Slot::Colour) {
        let (was, now) = (
            ramp.node_text(Shape::Colour)
                .unwrap_or_else(|e| panic!("{e}")),
            how(&ramp)
                .node_text(Shape::Colour)
                .unwrap_or_else(|e| panic!("{e}")),
        );
        assert_ne!(
            code(&was),
            code(&now),
            "{field}: the ramp did not change the code"
        );
        checked += 1;
    }
    println!("colour ramps checked: {checked}");
}

#[test]
fn the_ramp_is_in_the_code() {
    check_ramp_changes(&other_ramp);
}

negative_control!(
    the_ramp_is_in_the_code,
    "a change that leaves the ramp as it is",
    expected = "did not change the code",
    check_ramp_changes(&|r| r.clone())
);

// ── Pictures ──────────────────────────────────────────────────────────────────────────────────────────────────

/// The samples a row holds: each value, then the states a pixel can be in whatever its value.
const VALUES: [f32; 8] = [
    f32::NAN,
    f32::INFINITY,
    f32::NEG_INFINITY,
    -1.0,
    0.0,
    1e-30,
    0.5,
    1e30,
];
const SAMPLES: u32 = 14;

/// A node of `kind` and `occupant`: each field in-port fed by the zero source, the colour in-port by `colour`.
fn fed(kind: Kind, occupant: Occupant, colour: Option<usize>) -> render::assemble::Node {
    let d = assemble::declaration(kind, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let shape = assemble::occupant_shape(kind, &occupant).unwrap_or_else(|e| panic!("{e}"));
    let inputs = assemble::in_ports(kind, shape, &d, 2)
        .iter()
        .map(|p| match p {
            PortType::Vec3 => colour,
            _ => Some(0),
        })
        .collect();
    render::assemble::Node {
        kind,
        occupant,
        inputs,
    }
}

/// The stain of the zero source into a colour map and a value map through Replace-L, with the recolour before `OUT`.
fn drawn(shape: Shape, ramp: &str, post: Option<&str>) -> render::assemble::Stain {
    let (colour, value) = match shape {
        Shape::Colour => (Occupant::Custom(ramp.to_owned()), Occupant::None),
        _ => (Occupant::None, Occupant::Custom(ramp.to_owned())),
    };
    let node = |kind, occupant, inputs: Vec<Option<usize>>| render::assemble::Node {
        kind,
        occupant,
        inputs,
    };
    let mut nodes = vec![
        node(
            Kind::Source,
            Occupant::Custom(ZERO_SOURCE.to_owned()),
            vec![],
        ),
        node(Kind::Map, colour, vec![Some(0)]),
        node(Kind::Map, value, vec![Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("replace_l".into()),
            vec![Some(1), Some(2)],
        ),
    ];
    let last = match post {
        Some(p) => {
            nodes.push(fed(Kind::Map, Occupant::Custom(p.to_owned()), Some(3)));
            4
        }
        None => 3,
    };
    nodes.push(node(Kind::Out, Occupant::None, vec![Some(last)]));
    render::assemble::Stain::new(nodes).unwrap_or_else(|e| panic!("{e}"))
}

/// The row of samples for `field`: [`VALUES`] written to it where a setter of the sample's record writes it, then a
/// `decode_failed`, a `sim_failed` and the two reserved states, a pixel the chart forbids, and a fresh sample (its
/// `d_min` unset). The flag says whether the field's own values were written: a field no setter writes is drawn on the
/// states and the fresh sample only.
fn scene_for(field: &str) -> (validation::golden_scene::Scene, bool) {
    use render::colour::outcome::code;
    let mut scene = row_scene("field_ramp_node", SAMPLES, Colouring::View("state"))
        .unwrap_or_else(|e| panic!("{e}"));
    let mut written = true;
    for (i, v) in (0u32..).zip(VALUES) {
        let bits = v as u32; // saturating: NaN is 0, +∞ is the greatest, a negative is 0
                             // `d_min` is stored as an f16, and its setter refuses NaN and a negative value: those are the f16's own bits.
        if field == "d_min" && (v.is_nan() || v < 0.0) {
            let raw: u32 = if v.is_nan() {
                0x7e00
            } else if v == f32::NEG_INFINITY {
                0xfc00
            } else {
                0xbc00
            };
            let w = scene.set.simstate(i).packed_a;
            scene.set.sample(i).packed_a((w & 0xffff) | (raw << 16));
            continue;
        }
        match field {
            "m0" => scene.set.ic(i).m0 = v,
            "m1" => scene.set.ic(i).m1 = v,
            "m2" => scene.set.ic(i).m2 = v,
            "q_mass" => scene.set.ic(i).q_mass = v,
            "rho_mag" => scene.set.ic(i).rho_mag = v,
            "lambda_mag" => scene.set.ic(i).lambda_mag = v,
            "rho_ratio" => scene.set.ic(i).rho_ratio = v,
            "rho_angle" => scene.set.ic(i).rho_angle = v,
            "K_0" => scene.set.ic(i).K_0 = v,
            "V_0" => scene.set.ic(i).V_0 = v,
            "virial_ratio" => scene.set.ic(i).virial_ratio = v,
            "r_min_pair_0" => scene.set.ic(i).r_min_pair_0 = v,
            _ => {
                let mut sample = scene.set.sample(i);
                match field {
                    "S" => {
                        sample.S(v);
                    }
                    "theta" => {
                        sample.theta(v);
                    }
                    "mean_y" => {
                        sample.mean_y(v);
                    }
                    "C_ty" => {
                        sample.C_ty(v);
                    }
                    "E_0" => {
                        sample.E_0(v);
                    }
                    "Lz_0" => {
                        sample.Lz_0(v);
                    }
                    "closure_min" => {
                        sample.closure_min(v);
                    }
                    "d_min" => {
                        sample.d_min(v);
                    }
                    "dE_max" => {
                        sample.drift_max(v, 0.0);
                    }
                    "dLz_max" => {
                        sample.drift_max(0.0, v);
                    }
                    "dE_reg_max" => {
                        sample.reg_drift(0.0, v);
                    }
                    "dE_reg_final" => {
                        sample.reg_drift(v, 0.0);
                    }
                    "total_substeps" => {
                        sample.total_substeps(bits);
                    }
                    "closure_step" => {
                        sample.closure_step(bits.min(u32::from(u16::MAX)) as u16);
                    }
                    "coll_floor" => {
                        sample.coll_floor(bits);
                    }
                    "dmin_pair" => {
                        sample.dmin_pair(bits);
                    }
                    "detail" => {
                        sample.detail(bits);
                    }
                    "t_end_step" => {
                        sample.times(bits, 0);
                    }
                    "t_dmin_step" => {
                        sample.times(0, bits);
                    }
                    "floor_hits" => {
                        sample.budget(false, bits, 0);
                    }
                    "cap_hits" => {
                        sample.budget(false, 0, bits);
                    }
                    "length" => {
                        sample.word([0; 4], bits.min(127));
                    }
                    "payload" => {
                        sample.word([bits, 0, 0, 0], 1);
                    }
                    _ => written = false,
                }
            }
        }
    }
    for (i, state) in [
        (8u32, code("decode_failed")),
        (9, code("sim_failed")),
        (10, 6),
        (11, 7),
    ] {
        scene.set.sample(i).state(state);
    }
    scene.set.set_forbidden(12, true);
    (scene, written)
}

/// The picture of `ramp` (and `post`) over [`scene_for`] `field`, as every pixel's four channels.
fn picture(
    h: &GpuHarness,
    field: &str,
    shape: Shape,
    ramp: &str,
    post: Option<&str>,
) -> Vec<[u32; 4]> {
    let (scene, _) = scene_for(field);
    let image = render_stain(
        h.device(),
        h.queue(),
        &drawn(shape, ramp, post),
        &scene.set,
        &scene.context,
        &|_, name| (name == "u_range").then(|| vec![-1.0, 1.0]),
    )
    .unwrap_or_else(|e| panic!("{e}"));
    image.iter().map(|p| p.map(f32::to_bits)).collect()
}

/// Every row's scene builds, here, and the fields no setter writes are the ones listed: those rows are drawn on the
/// states and the fresh sample only.
fn check_scenes(listed: &[&str]) {
    let mut unwritten: Vec<String> = ramps(Slot::Colour)
        .into_iter()
        .map(|(f, _)| f)
        .filter(|f| !scene_for(f).1)
        .collect();
    unwritten.sort();
    let mut want: Vec<String> = listed.iter().map(|s| (*s).to_owned()).collect();
    want.sort();
    assert_eq!(unwritten, want, "the fields drawn without their values");
}

/// The fields derived from other members when read (the FTLE from `S` and the step count, a drift from the energies, the
/// diffusion from its accumulators) or packed in a shared word (`I_max`): no setter writes them.
const UNWRITTEN: [&str; 5] = ["I_max", "Lz_drift", "diffusion", "energy_drift", "ftle"];

#[test]
fn every_scene_writes_the_values_of_its_field() {
    check_scenes(&UNWRITTEN);
}

negative_control!(
    every_scene_writes_the_values_of_its_field,
    "a field listed as unwritten that is written",
    expected = "the fields drawn without their values",
    check_scenes(&[
        "I_max",
        "Lz_drift",
        "diffusion",
        "energy_drift",
        "ftle",
        "S"
    ])
);

/// The parts the rows are drawn in, a test each: every row is a pipeline or two to compile, and in one test they take
/// half of what a balanced CI shard does.
const PARTS: usize = 4;

/// The rows part `part` draws: one in [`PARTS`] of them all.
fn part_rows(part: usize) -> Vec<(Slot, String, FieldRamp)> {
    [Slot::Colour, Slot::Brightness]
        .into_iter()
        .flat_map(|slot| ramps(slot).into_iter().map(move |(f, r)| (slot, f, r)))
        .skip(part)
        .step_by(PARTS)
        .collect()
}

/// Whether, for every row of part `part`, the node's picture is the generated text's, bit for bit; `how` makes the ramp
/// the node is.
fn check_pictures(part: usize, how: &dyn Fn(&FieldRamp) -> FieldRamp) {
    let h = GpuHarness::new().expect("a GPU device");
    let old = before();
    let mut rows = 0;
    for (slot, field, ramp) in part_rows(part) {
        let shape = slot.shape();
        let node = how(&ramp);
        let was = &old[&format!("{field} {}", slot_name(slot))];
        let now = node.node_text(shape).unwrap_or_else(|e| panic!("{e}"));
        let post = (slot == Slot::Brightness).then(|| {
            (
                old[&format!("{field} post")].clone(),
                node.node_text(Shape::Recolour)
                    .unwrap_or_else(|e| panic!("{e}")),
            )
        });
        let a = picture(&h, &field, shape, was, post.as_ref().map(|p| p.0.as_str()));
        let b = picture(&h, &field, shape, &now, post.as_ref().map(|p| p.1.as_str()));
        let n = a.iter().zip(&b).filter(|(x, y)| x != y).count();
        assert_eq!(
            n,
            0,
            "{field} {}: {n} pixel(s) differ from the generated ramp's",
            shape.function()
        );
        rows += 1;
    }
    println!("rows drawn, none with a differing pixel: {rows}");
}

/// `parts`, drawn, are every ramp of both slots, once.
fn check_parts(parts: &[usize]) {
    let mut drawn: Vec<String> = parts
        .iter()
        .flat_map(|&p| part_rows(p))
        .map(|(slot, field, _)| format!("{field} {}", slot_name(slot)))
        .collect();
    drawn.sort();
    let mut all: Vec<String> = [Slot::Colour, Slot::Brightness]
        .into_iter()
        .flat_map(|slot| {
            ramps(slot)
                .into_iter()
                .map(move |(f, _)| format!("{f} {}", slot_name(slot)))
        })
        .collect();
    all.sort();
    assert_eq!(drawn, all, "the parts aren't every ramp once");
}

/// The parts' tests, and the check that they are all of them.
macro_rules! parts {
    ($($name:ident = $part:literal),+) => {
        $(
            #[test]
            fn $name() {
                check_pictures($part, &|r| r.clone());
            }

            negative_control!(
                $name,
                "the node made as the next field",
                expected = "pixel(s) differ from the generated ramp's",
                check_pictures($part, &next_field)
            );
        )+

        #[test]
        fn the_parts_draw_every_ramp_once() {
            check_parts(&[$($part),+]);
        }

        negative_control!(
            the_parts_draw_every_ramp_once,
            "a part no test draws",
            expected = "the parts aren't every ramp once",
            check_parts(&[$($part),+][1..])
        );
    };
}

parts!(
    every_ramp_draws_the_picture_it_drew_0 = 0,
    every_ramp_draws_the_picture_it_drew_1 = 1,
    every_ramp_draws_the_picture_it_drew_2 = 2,
    every_ramp_draws_the_picture_it_drew_3 = 3
);

// ── The specs the golden scenes and the runtime copies use ────────────────────────────────────────────────────────

const SPECS: &str = include_str!("data/field_ramp_specs_before.txt");

/// The ramp of `field` as the runtime copies and the golden scenes have it: `d_min`'s and `length`'s by their own
/// constructors, every other `lin` over [0, 1] on viridis.
fn spec(field: &str) -> FieldRamp {
    match field {
        "d_min" => FieldRamp::d_min(),
        "length" => FieldRamp::length(),
        _ => render::colour::field_ramp::ScalarField::payload(field).map(|f| {
            FieldRamp::new(
                f,
                Compaction::Lin { lo: 0.0, hi: 1.0 },
                Map::ramp(Ramp::Lut(Lut::Viridis)),
            )
        }),
    }
    .unwrap_or_else(|e| panic!("{field}: {e}"))
}

fn check_specs(how: &dyn Fn(&FieldRamp) -> FieldRamp) {
    let mut rows = 0;
    let mut name = String::new();
    let mut blocks: BTreeMap<String, String> = BTreeMap::new();
    for line in SPECS.lines() {
        match line.strip_prefix("=== ") {
            Some(n) => name = n.to_owned(),
            None => {
                let t = blocks.entry(name.clone()).or_default();
                t.push_str(line);
                t.push('\n');
            }
        }
    }
    for (field, old) in &blocks {
        let text = how(&spec(field))
            .node_text(Shape::Colour)
            .unwrap_or_else(|e| panic!("{field}: {e}"));
        assert_eq!(
            code(&text),
            code(old),
            "{field}: the node's code is not the generated ramp's"
        );
        assert_eq!(
            declared(&text),
            declared(old),
            "{field}: the node's declared uniforms are not the generated ramp's"
        );
        rows += 1;
    }
    assert_eq!(rows, 42, "every field a ramp reads is checked");
    println!("specs checked against the generated ramps: {rows}");
}

#[test]
fn the_other_specs_are_the_node_as_they_were() {
    check_specs(&|r| r.clone());
}

negative_control!(
    the_other_specs_are_the_node_as_they_were,
    "every ramp made on the low polarity",
    expected = "is not the generated ramp's",
    check_specs(&other_polarity)
);

// ── Every setting of the node assembles ───────────────────────────────────────────────────────────────────────

/// The node made as every curve (each end of a `lin` range read as a value, measured or the horizon, symmetric or not),
/// every ramp (each lookup table, and `lerp` and `diverging` as the node's gradient) and either polarity, in the colour
/// slot, and as a lightness with its post, on a field with no band or unset value, one with a drift's band and `d_min`,
/// whose unset value draws "not yet": each assembles through the one assembler, its text first changed by `edit`.
/// A gradient's default is the ramp's own stops.
fn check_every_setting(edit: &dyn Fn(String) -> String) {
    use render::assemble::{self, Declaration, Tier};
    use render::colour::field_ramp::ScalarField;
    let measured = End::Measured;
    let curves = [
        Compaction::Lin { lo: 0.0, hi: 1.0 },
        Compaction::LinRead {
            lo: measured,
            hi: measured,
            symmetric: false,
        },
        Compaction::LinRead {
            lo: measured,
            hi: End::Fixed(2.0),
            symmetric: false,
        },
        Compaction::LinRead {
            lo: End::Fixed(0.0),
            hi: measured,
            symmetric: false,
        },
        Compaction::LinRead {
            lo: End::Fixed(0.0),
            hi: End::Horizon,
            symmetric: false,
        },
        Compaction::LinRead {
            lo: End::Fixed(-3.0),
            hi: End::Fixed(5.0),
            symmetric: true,
        },
        Compaction::LinRead {
            lo: measured,
            hi: measured,
            symmetric: true,
        },
        Compaction::Log { eps: 0.5 },
        Compaction::Cyclic { period: 2.0 },
        Compaction::Diverging { x0: 0.25 },
        Compaction::Flag,
    ];
    let (c0, c1, c2) = ([0.9, 0.1, 0.0], [0.0, 0.2, 0.8], [0.5, 0.5, 0.5]);
    let ramps = [
        Ramp::Lut(Lut::Viridis),
        Ramp::Lut(Lut::Magma),
        Ramp::Lut(Lut::Twilight),
        Ramp::Lut(Lut::Coolwarm),
        Ramp::Lut(Lut::Grey),
        Ramp::Lerp { c0, c1 },
        Ramp::Diverging {
            lo: c0,
            mid: c2,
            hi: c1,
        },
    ];
    let mut made = 0;
    // Every curve on the FTLE; the curves that meet a drift's band and `d_min`'s unset value on those fields.
    let (lin, log, diverging, flag) = (curves[0], curves[7], curves[9], curves[10]);
    let on: [(&str, Vec<Compaction>); 3] = [
        ("ftle", curves.to_vec()),
        ("energy_drift", vec![lin, diverging]),
        ("d_min", vec![lin, log, flag]),
    ];
    for (field, curves) in on {
        let f = ScalarField::payload(field).unwrap_or_else(|e| panic!("{e}"));
        for c in curves {
            for p in [Polarity::High, Polarity::Low] {
                let mut maps: Vec<Map> = ramps.iter().map(|r| Map::ramp(*r)).collect();
                maps.push(Map::Lightness);
                for map in maps {
                    let ramp = FieldRamp::new(f.clone(), c, map.clone()).with_polarity(p);
                    let shape = ramp.slot().shape();
                    let text = ramp.node_text(shape).unwrap_or_else(|e| panic!("{e}"));
                    if let Map::Ramp(r) = &map {
                        if let Some(stops) = r.as_gradient() {
                            let d = Declaration::parse(&text).unwrap_or_else(|e| panic!("{e}"));
                            let u = d.uniforms.iter().find(|u| u.name == "colours");
                            let held: Vec<f32> =
                                u.map_or(vec![], |u| u.default.iter().map(|&x| x as f32).collect());
                            let want: Vec<f32> = stops.iter().map(|&x| x as f32).collect();
                            assert_eq!(
                                held,
                                want,
                                "{field} {}: the gradient's default is not the ramp's stops",
                                c.name()
                            );
                        }
                    }
                    let post = (shape == Shape::Value).then(|| {
                        ramp.node_text(Shape::Recolour)
                            .unwrap_or_else(|e| panic!("{e}"))
                    });
                    let stain = drawn(shape, &edit(text), post.as_deref());
                    assemble::assemble(&stain, Tier::FULL).unwrap_or_else(|e| {
                        panic!(
                            "{field} · {} · {p:?} · {map:?} did not assemble: {e}",
                            c.name()
                        )
                    });
                    made += 1;
                }
            }
        }
    }
    println!("settings assembled: {made}");
}

#[test]
fn every_setting_of_the_node_assembles() {
    check_every_setting(&|t| t);
}

negative_control!(
    every_setting_of_the_node_assembles,
    "a ramp calling a library function that does not exist does not assemble",
    expected = "did not assemble",
    check_every_setting(&|t| t.replace("ramp_", "ramp__"))
);

mod field_ramp_node_views {
    use std::path::{Path, PathBuf};

    use render::assemble::Shape;
    use render::debug_bake::DebugViews;
    use render::ftle_provisional::{entry_legend_line_with, statement, CONFIRMED_BY, STATEMENT};
    use render::registry::{self, Catalogue, Category, Entry};
    use validation::negative_control;

    /// The FTLE views, which the requirement names: the generated `ftle` and `S` views, the derived finalised
    /// `ftle` view and the running `S/t` accumulator view.
    const BUILT: [&str; 4] = [
        "debug/generated/ftle",
        "debug/generated/S",
        "debug/derived/ftle",
        "debug/accumulators/ftle_running",
    ];

    /// Whether `wgsl`, its `//` comments dropped, reads `ctx.sample.<field>` as a whole identifier.
    fn reads(wgsl: &str, field: &str) -> bool {
        let needle = format!("ctx.sample.{field}");
        wgsl.lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .any(|code| {
                code.match_indices(&needle).any(|(at, _)| {
                    code[at + needle.len()..]
                        .chars()
                        .next()
                        .is_none_or(|c| !(c.is_alphanumeric() || c == '_'))
                })
            })
    }

    /// Whether a view's WGSL shows the FTLE: it reads the finalised `ftle` or the Benettin sum `S`.
    fn shows_the_ftle(wgsl: &str) -> bool {
        reads(wgsl, "ftle") || reads(wgsl, "S")
    }

    /// The registry's debug field views.
    fn field_views() -> Vec<Entry> {
        registry::registry()
            .unwrap_or_else(|e| panic!("{e}"))
            .into_iter()
            .filter(|e| e.category == Category::Debug && e.slot == Shape::Colour)
            .collect()
    }

    /// Unconfirmed, `line` gives every field view whose WGSL shows the FTLE exactly the statement, and every other none.
    fn check_every_view(line: &dyn Fn(&Entry) -> Option<&'static str>) {
        let views = field_views();
        for id in BUILT {
            let e = views
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("`{id}` is not a debug field view"));
            assert!(
                shows_the_ftle(&e.source),
                "`{id}`'s WGSL reads neither `ctx.sample.ftle` nor `ctx.sample.S`"
            );
        }
        for e in &views {
            let got = line(e);
            if shows_the_ftle(&e.source) {
                assert_eq!(
                    got,
                    Some(STATEMENT),
                    "`{}` shows the FTLE and carries no statement while unconfirmed",
                    e.id
                );
            } else {
                assert_eq!(
                    got, None,
                    "`{}` does not show the FTLE and carries a statement",
                    e.id
                );
            }
        }
    }

    fn unconfirmed(e: &Entry) -> Option<&'static str> {
        entry_legend_line_with(e, None).unwrap_or_else(|err| panic!("`{}`: {err}", e.id))
    }

    #[test]
    fn every_view_reading_the_ftle_states_it() {
        // The oracle itself: it sees a read, and not a near name or a comment.
        assert!(reads("let v = ctx.sample.S / 2.0;", "S"));
        assert!(!reads("let v = ctx.sample.S_final;", "S"));
        assert!(!reads("let v = ctx.sample.ftle_valid;", "ftle"));
        assert!(!reads("// ctx.sample.ftle", "ftle"));
        check_every_view(&unconfirmed);
    }

    negative_control!(
        every_view_reading_the_ftle_states_it,
        "the generated `S` view without the statement fails",
        expected = "shows the FTLE and carries no statement while unconfirmed",
        check_every_view(&|e| if e.id == "debug/generated/S" {
            None
        } else {
            unconfirmed(e)
        })
    );

    /// Every catalogue field's baked legend line, given by `line`, is the recorded switch's statement where its view
    /// shows the FTLE, and none elsewhere.
    fn check_baked(line: &mut dyn FnMut(&str) -> Option<&'static str>) {
        let reg = registry::registry().unwrap_or_else(|e| panic!("{e}"));
        let cat = Catalogue::new(&reg);
        let fields: Vec<String> = cat.fields().into_iter().map(str::to_owned).collect();
        assert!(
            fields.iter().any(|f| f == "ftle") && fields.iter().any(|f| f == "S"),
            "the catalogue has no `ftle` or `S` view: {fields:?}"
        );
        for f in &fields {
            let id = format!("debug/generated/{f}");
            let e = reg
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("no entry `{id}`"));
            let want = if shows_the_ftle(&e.source) {
                statement(CONFIRMED_BY)
            } else {
                None
            };
            assert_eq!(line(f), want, "the baked `{f}` view's legend line");
        }
    }

    #[test]
    fn every_baked_catalogue_view_states_it() {
        let reg = registry::registry().unwrap_or_else(|e| panic!("{e}"));
        let mut baked = DebugViews::new(Catalogue::new(&reg));
        check_baked(&mut |f| {
            baked
                .legend_line(f)
                .unwrap_or_else(|e| panic!("`{f}`: {e}"))
        });
        // Today the requirement's values are unconfirmed (the M3 gate has not confirmed them), so the recorded switch
        // shows the statement on the baked `ftle` view.
        if CONFIRMED_BY.is_none() {
            assert_eq!(
                baked.legend_line("ftle").unwrap_or_else(|e| panic!("{e}")),
                Some(STATEMENT)
            );
        }
    }

    negative_control!(
        every_baked_catalogue_view_states_it,
        "the baked `ftle` view without the statement fails",
        expected = "the baked `ftle` view's legend line",
        {
            let reg = registry::registry().unwrap_or_else(|e| panic!("{e}"));
            let mut baked = DebugViews::new(Catalogue::new(&reg));
            check_baked(&mut |f| {
                if f == "ftle" {
                    None
                } else {
                    baked
                        .legend_line(f)
                        .unwrap_or_else(|e| panic!("`{f}`: {e}"))
                }
            })
        }
    );

    /// `text` says what the requirements require the statement to say.
    fn check_statement(text: &str) {
        for part in [
            "‖δ₀‖",
            "n_renorm",
            "(3e-3, 1, 0.2)",
            "landings",
            "provisional",
            "unsupported",
            "close-encounter chaotic orbits",
        ] {
            assert!(
                text.contains(part),
                "the statement lacks {part:?}: {text:?}"
            );
        }
    }

    #[test]
    fn statement_says_what_requires() {
        check_statement(STATEMENT);
        assert_eq!(statement(None), Some(STATEMENT));
    }

    negative_control!(
        statement_says_what_requires,
        "a statement that drops the unsupported region fails",
        expected = "the statement lacks \"unsupported\"",
        check_statement(&STATEMENT.replace("unsupported", "untested"))
    );

    /// Rulings that might record the requirement's confirmation, in any wording.
    const CONFIRMING: [&str; 3] = [
        "R-1000 — REQ-INT-076 confirmed at the M3 gate",
        "R-2 — the FTLE shadow's calibration",
        "x",
    ];

    /// Under each confirming ruling, `line` gives no field view that shows the FTLE a statement.
    fn check_silent(line: &dyn Fn(&Entry, Option<&str>) -> Option<&'static str>) {
        // The views that show the FTLE, the ones the switch governs (every other view is silent either way, which
        // `every_view_reading_the_ftle_states_it` checks).
        let views: Vec<Entry> = field_views()
            .into_iter()
            .filter(|e| shows_the_ftle(&e.source))
            .collect();
        assert!(
            views.len() >= BUILT.len(),
            "too few FTLE views: {}",
            views.len()
        );
        for h in CONFIRMING {
            assert_eq!(statement(Some(h)), None, "the switch under {h:?}");
            for e in &views {
                assert_eq!(
                    line(e, Some(h)),
                    None,
                    "`{}` still carries the statement once {h:?} records the confirmation",
                    e.id
                );
            }
        }
    }

    fn under(e: &Entry, c: Option<&str>) -> Option<&'static str> {
        entry_legend_line_with(e, c).unwrap_or_else(|err| panic!("`{}`: {err}", e.id))
    }

    #[test]
    fn silent_once_any_confirming_ruling_is_named() {
        check_silent(&under);
    }

    negative_control!(
        silent_once_any_confirming_ruling_is_named,
        "a line that ignores the switch fails",
        expected = "still carries the statement once",
        check_silent(&|e, _| under(e, None))
    );

    /// The statement's own words, beyond the requirement's quotation, which other code may cite.
    const OWN_WORDS: &str = "unconfirmed and unsupported on close-encounter chaotic orbits";

    /// Source files (`.rs`, `.wgsl`, `.js`, `.ts`, `.html`) under `dir`, recursively.
    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for d in rd.flatten() {
            let p = d.path();
            if p.is_dir() {
                sources(&p, out);
            } else if p
                .extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| ["rs", "wgsl", "js", "ts", "html"].contains(&x))
            {
                out.push(p);
            }
        }
    }

    /// Of `files`, only the one source holds the statement's own words, and it does.
    fn check_one_copy(files: &[(PathBuf, String)]) {
        assert!(OWN_WORDS.len() > 20 && STATEMENT.contains(OWN_WORDS));
        let holders: Vec<&PathBuf> = files
            .iter()
            .filter(|(_, text)| text.contains(OWN_WORDS))
            .map(|(p, _)| p)
            .collect();
        assert!(
            holders.len() == 1 && holders[0].ends_with("crates/render/src/ftle_provisional.rs"),
            "the statement's text is held by {holders:?}, not by the one source alone"
        );
    }

    /// Every non-test source file of the workspace's crates and xtask.
    fn workspace_sources() -> Vec<(PathBuf, String)> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut dirs = vec![root.join("xtask/src")];
        for c in std::fs::read_dir(root.join("crates"))
            .unwrap_or_else(|e| panic!("{e}"))
            .flatten()
        {
            for sub in ["src", "shaders", "frag", "web", "www"] {
                dirs.push(c.path().join(sub));
            }
        }
        let mut paths = Vec::new();
        for d in dirs {
            sources(&d, &mut paths);
        }
        assert!(
            paths.len() > 50,
            "too few source files found: {}",
            paths.len()
        );
        paths
            .into_iter()
            .filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t)))
            .collect()
    }

    #[test]
    fn one_copy_of_the_statement_in_the_workspace() {
        check_one_copy(&workspace_sources());
    }

    negative_control!(
        one_copy_of_the_statement_in_the_workspace,
        "a second copy of the statement in another file is found",
        expected = "not by the one source alone",
        {
            let mut files = workspace_sources();
            files.push((
                PathBuf::from("crates/gui/src/legend.rs"),
                format!("const LINE: &str = {STATEMENT:?};"),
            ));
            check_one_copy(&files)
        }
    );
}
