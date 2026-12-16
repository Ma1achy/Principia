//! The shared prelude's generation (render_gui_spec §10.1; lowering Part 3a; R-145), `ledger::gen::prelude`:
//! - REQ-RENDER-014: the prelude bakes `has_ftle` and `has_word` as consts whose values are the variant's tier bits,
//!   and reads `has_ensemble` from a uniform; toggling E between 0 and 3 leaves the fragment variant unchanged, one
//!   compiled pipeline serving both, and E = 0 reads `ensemble_spread` as the canonical quiet NaN
//!   (`prelude_has_consts_*`).
//! - The checked-in prelude is the emitters' output, and the published tables it embeds parse whole
//!   (`prelude_checked_in_*`, `prelude_luts_*`).
//!
//! The GPU check draws the assembled fragment variant (the unpack layer, the read side, the prelude) once and reads it
//! at each E; its control runs the same check with one change and shows it fails (pitfalls §9).

use std::path::Path;

use ledger::constants::{HUE_WHEEL_C, HUE_WHEEL_L};
use ledger::gen::prelude::{self, Lut};
use ledger::gen::read::{self, Tier};
use ledger::gen::{self, wgsl};
use naga::{AddressSpace, Expression, Literal, Module, TypeInner};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

/// Lowering Part 3a's canonical quiet NaN (R-72; REQ-RENDER-077).
const QNAN: u32 = 0x7fc0_0000;

fn root() -> &'static Path {
    crate::repo_root()
}

fn parse(source: &str) -> Module {
    let module = naga::front::wgsl::parse_str(source)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    module
}

/// The value of the bool constant `name` in `module`, or `None` if it declares none.
fn bool_const(module: &Module, name: &str) -> Option<bool> {
    let (_, c) = module
        .constants
        .iter()
        .find(|(_, c)| c.name.as_deref() == Some(name))?;
    match module.global_expressions[c.init] {
        Expression::Literal(Literal::Bool(b)) => Some(b),
        ref other => panic!("`{name}` is not a bool literal: {other:?}"),
    }
}

/// The element type's name of the storage global `name`, or `None` if `module` declares none.
fn buffer_element(module: &Module, name: &str) -> Option<String> {
    let (_, g) = module
        .global_variables
        .iter()
        .find(|(_, g)| g.name.as_deref() == Some(name))?;
    match module.types[g.ty].inner {
        TypeInner::Array { base, .. } => Some(module.types[base].name.clone().unwrap_or_default()),
        ref other => panic!("`{name}` is not an array: {other:?}"),
    }
}

// ── prelude_has_consts (REQ-RENDER-014) ───────────────────────────────────────────────────────────────────────────

/// At every tier, the prelude `prelude_at(tier)` bakes `has_ftle` and `has_word` with the tier's bits, and they agree
/// with the variant the unpack layer binds at that tier: `SimStateFTLE` exactly when `has_ftle`, the word buffer
/// exactly when `has_word` (lowering Part 3a).
fn check_tier_consts(prelude_at: fn(Tier) -> String) {
    let words = &ledger::layout().words;
    let entries = gen::validate(&ledger::layout()).expect("the layout validates");
    for tier in Tier::ALL {
        let p = parse(&prelude_at(tier));
        assert_eq!(
            (bool_const(&p, "has_ftle"), bool_const(&p, "has_word")),
            (Some(tier.has_ftle), Some(tier.has_word)),
            "the prelude's has_ftle and has_word at {tier:?}"
        );
        let layer = parse(&wgsl::layer(words, &entries, tier));
        let variant = buffer_element(&layer, "simstate_buffer");
        assert_eq!(
            variant.as_deref() == Some("SimStateFTLE"),
            tier.has_ftle,
            "the variant bound at {tier:?} is {variant:?}"
        );
        assert_eq!(
            buffer_element(&layer, "word_buffer").is_some(),
            tier.has_word,
            "the word buffer's binding at {tier:?}"
        );
    }
}

#[test]
fn prelude_has_consts_match_the_tier_bits() {
    check_tier_consts(prelude::wgsl);
}

negative_control!(
    prelude_has_consts_match_the_tier_bits,
    "a prelude baking has_ftle true at every tier must fail",
    expected = "the prelude's has_ftle and has_word",
    check_tier_consts(|tier| prelude::wgsl(tier).replace(
        "const has_ftle: bool = false;",
        "const has_ftle: bool = true;"
    ))
);

/// The prelude `text` declares no `has_ensemble` constant, binds `PreludeUniforms` as a uniform at
/// [`prelude::uniforms_binding`], its first member `has_ensemble`, and declares `fn has_ensemble() -> bool` (R-145).
fn check_ensemble_uniform(text: &str) {
    let p = parse(text);
    assert_eq!(
        bool_const(&p, "has_ensemble"),
        None,
        "has_ensemble is baked as a constant"
    );
    let (_, g) = p
        .global_variables
        .iter()
        .find(|(_, g)| g.name.as_deref() == Some("prelude_uniforms"))
        .expect("the prelude declares prelude_uniforms");
    assert_eq!(
        g.space,
        AddressSpace::Uniform,
        "prelude_uniforms is not a uniform"
    );
    let b = prelude::uniforms_binding();
    let at = g.binding.as_ref().expect("prelude_uniforms has a binding");
    assert_eq!(
        (at.group, at.binding),
        (b.group, b.binding),
        "prelude_uniforms' binding"
    );
    match &p.types[g.ty].inner {
        TypeInner::Struct { members, span } => {
            assert_eq!(
                members[0].name.as_deref(),
                Some("has_ensemble"),
                "the uniform's first member"
            );
            assert_eq!(*span, 16, "the uniform block's size");
        }
        other => panic!("prelude_uniforms is not a struct: {other:?}"),
    }
    let f = p
        .functions
        .iter()
        .find(|(_, f)| f.name.as_deref() == Some("has_ensemble"))
        .map(|(_, f)| f)
        .expect("the prelude declares fn has_ensemble");
    let returns = f.result.as_ref().map(|r| &p.types[r.ty].inner);
    assert!(
        matches!(returns, Some(TypeInner::Scalar(s)) if s.kind == naga::ScalarKind::Bool),
        "has_ensemble() does not return bool"
    );
    assert_eq!(
        b.group, 0,
        "the prelude's uniforms are not in group 0, the per-frame uniforms (R-343)"
    );
}

#[test]
fn prelude_has_consts_ensemble_is_a_uniform() {
    for tier in Tier::ALL {
        check_ensemble_uniform(&prelude::wgsl(tier));
    }
}

negative_control!(
    prelude_has_consts_ensemble_is_a_uniform,
    "a prelude holding has_ensemble in private memory must fail",
    expected = "prelude_uniforms is not a uniform",
    check_ensemble_uniform(&prelude::wgsl(Tier::FULL).replace(
        "@group(0) @binding(0) var<uniform> prelude_uniforms",
        "var<private> prelude_uniforms"
    ))
);

/// The test entry: one pixel, the read side's `ensemble_spread` filled from `spread_in[0]` with the prelude's
/// `has_ensemble()`, then its bits, `has_ensemble()`, `has_ftle` and `has_word`.
const ENSEMBLE_ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> spread_in: array<f32>;

@fragment
fn t_ensemble(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let params = ReadParams(0.01, 1e-6, 16u, 1000u, 0.125);
    let s = sample_read(0u, spread_in[0], has_ensemble(), vec3<f32>(1.0, 1.0, 1.0), params);
    return vec4<u32>(bitcast<u32>(s.ensemble_spread), u32(has_ensemble()), u32(has_ftle), u32(has_word));
}
";

/// At every tier: the fragment variant, the unpack layer, the read side filling `ensemble_spread` and the prelude, is
/// assembled and compiled once, then drawn at E = 0, 1 and 3 with the uniform words `words(E)`: at E = 0
/// `ensemble_spread` reads the canonical quiet NaN's bits and `has_ensemble()` is false; at E ≥ 1 it reads the spread
/// given and `has_ensemble()` is true; `has_ftle` and `has_word` are the tier's throughout. Nothing is re-baked:
/// one pipeline serves every E.
fn check_e_toggle(gpu: &GpuHarness, words: fn(u32) -> [u32; 4]) {
    let layout = ledger::layout();
    let entries = gen::validate(&layout).expect("the layout validates");
    let spread = 0.25f32;
    for tier in Tier::ALL {
        let variant = format!(
            "{}{}{}",
            read::assemble(&layout.words, &entries, tier, &["ensemble_spread"]).expect("assembles"),
            prelude::wgsl(tier),
            ENSEMBLE_ENTRY
        );
        parse(&variant);
        let kernel = gpu
            .fragment(
                &variant,
                "t_ensemble",
                &[&[BindingKind::Uniform], &[], &[BindingKind::Storage]],
                1,
                1,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        for e in [0u32, 1, 3] {
            let uniform = words(e);
            let input = [spread.to_bits()];
            let got = kernel
                .draw(&[&[&uniform], &[], &[&input]])
                .unwrap_or_else(|e| panic!("{e}"))[0];
            let want_spread = if e == 0 { QNAN } else { spread.to_bits() };
            assert_eq!(
                got[0], want_spread,
                "at {tier:?}, E = {e} reads ensemble_spread as {:#010x}, not {want_spread:#010x}",
                got[0]
            );
            assert_eq!(
                [got[1], got[2], got[3]],
                [
                    u32::from(e >= 1),
                    u32::from(tier.has_ftle),
                    u32::from(tier.has_word)
                ],
                "at {tier:?}, E = {e}: has_ensemble(), has_ftle and has_word"
            );
        }
    }
}

#[test]
fn prelude_has_consts_toggling_e_never_rebakes() {
    check_e_toggle(
        &GpuHarness::new().expect("a GPU device"),
        prelude::uniform_words,
    );
}

negative_control!(
    prelude_has_consts_toggling_e_never_rebakes,
    "uniform words that keep the ensemble on at E = 0 must not read NaN",
    expected = "E = 0 reads ensemble_spread as",
    check_e_toggle(&GpuHarness::new().expect("a GPU device"), |_| [1, 0, 0, 0])
);

/// The uniform words `words(E)`: `has_ensemble` 1 exactly when E ≥ 1, then three words of padding.
fn check_uniform_words(words: fn(u32) -> [u32; 4]) {
    for (e, want) in [
        (0, [0, 0, 0, 0]),
        (1, [1, 0, 0, 0]),
        (3, [1, 0, 0, 0]),
        (u32::MAX, [1, 0, 0, 0]),
    ] {
        assert_eq!(words(e), want, "the prelude's uniform words at E = {e}");
    }
}

#[test]
fn prelude_has_consts_uniform_words_follow_e() {
    check_uniform_words(prelude::uniform_words);
}

negative_control!(
    prelude_has_consts_uniform_words_follow_e,
    "an ensemble on only above E = 1 must fail",
    expected = "the prelude's uniform words at E = 1",
    check_uniform_words(|e| [u32::from(e > 1), 0, 0, 0])
);

/// The uniform words `words(E, background)` (R-467 D2; REQ-COL-108): `has_ensemble` 1 exactly when E ≥ 1, then the
/// canvas background's red, green and blue as f32 bits, in that order; and `uniform_words(E)` the same with the
/// background unset, `(0, 0, 0)`.
fn check_background_words(words: fn(u32, [f32; 3]) -> [u32; 4]) {
    let bg = [0.25, 0.5, 0.75];
    for (e, on) in [(0, 0), (1, 1), (7, 1)] {
        assert_eq!(
            words(e, bg),
            [on, 0.25f32.to_bits(), 0.5f32.to_bits(), 0.75f32.to_bits()],
            "the prelude's uniform words at E = {e} with a background"
        );
        assert_eq!(
            prelude::uniform_words(e),
            words(e, [0.0; 3]),
            "uniform_words at E = {e} is the unset background's"
        );
    }
}

#[test]
fn prelude_has_consts_background_words_follow_the_background() {
    check_background_words(prelude::uniform_words_with);
}

negative_control!(
    prelude_has_consts_background_words_follow_the_background,
    "words with the background's channels swapped must fail",
    expected = "with a background",
    check_background_words(|e, [r, g, b]| prelude::uniform_words_with(e, [b, g, r]))
);

// ── the checked-in prelude and its tables ─────────────────────────────────────────────────────────────────────────

/// `on_disk` is the emitters' prelude, at `prelude::PATH`, the full tier's.
fn check_checked_in(on_disk: &str) {
    let files = gen::generate(&ledger::layout(), gen::EMITTERS).expect("the layout generates");
    let emitted = files
        .iter()
        .find(|g| g.path.ends_with(prelude::PATH))
        .expect("the emitters write the prelude");
    assert!(
        emitted.contents == on_disk && on_disk == prelude::wgsl(Tier::FULL),
        "the checked-in prelude is not the emitters' full-tier output: run `cargo xtask codegen`"
    );
}

fn checked_in() -> String {
    let path = root().join(prelude::PATH);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn prelude_checked_in_is_the_emitters_output() {
    check_checked_in(&checked_in());
}

negative_control!(
    prelude_checked_in_is_the_emitters_output,
    "a prelude edited by hand must fail",
    expected = "is not the emitters' full-tier output",
    check_checked_in(&checked_in().replace("0.12", "0.13"))
);

/// The prelude parses with naga at every tier, and the hatch and hue wheel it writes are the ledger's.
fn check_parses_with_values(prelude_at: fn(Tier) -> String) {
    let h = prelude::hatch();
    let (l, c) = (HUE_WHEEL_L.number(), HUE_WHEEL_C.number());
    for tier in Tier::ALL {
        let text = prelude_at(tier);
        parse(&text);
        for (k, colour) in h.colours.iter().enumerate() {
            let rgb = format!(
                "vec3<f32>({}.0, {}.0, {}.0) / 255.0",
                colour[0], colour[1], colour[2]
            );
            assert!(
                text.contains(&rgb),
                "the prelude does not write hatch colour {k}, {rgb}"
            );
        }
        let shift = format!(">> {}u)", h.half_period.trailing_zeros());
        assert!(
            text.contains(&shift),
            "the prelude's stripe width is not {} px",
            h.half_period
        );
        let wheel = format!("oklch_to_linear({l}, {c}, t)");
        assert!(
            text.contains(&wheel),
            "the prelude's hue wheel is not {wheel}"
        );
    }
}

#[test]
fn prelude_checked_in_parses_and_writes_the_ledgers_values() {
    check_parses_with_values(prelude::wgsl);
}

negative_control!(
    prelude_checked_in_parses_and_writes_the_ledgers_values,
    "a prelude with another stripe width must fail",
    expected = "the prelude's stripe width",
    check_parses_with_values(|tier| prelude::wgsl(tier).replace(">> 2u)", ">> 3u)"))
);

/// The published tables (R-122): `luts` gives viridis, twilight and magma, 256, 510 and 256 stops, with matplotlib's
/// first and last stops, and cool-warm, Moreland's 33 (R-400), each parsed whole; the WGSL constant holds each stop's
/// literal as the source writes it.
fn check_tables(luts: [Lut; 4]) {
    let [viridis, twilight, magma, coolwarm] = luts;
    assert_eq!(
        (viridis.name, twilight.name, magma.name, coolwarm.name),
        ("viridis", "twilight", "magma", "coolwarm"),
        "the tables"
    );
    let want = [
        (
            viridis,
            256,
            [0.267004, 0.004874, 0.329415],
            [0.993248, 0.906157, 0.143936],
        ),
        (
            twilight,
            510,
            [0.8857501584075443, 0.8500092494306783, 0.8879736506427196],
            [0.8857115512284565, 0.8500218611585632, 0.8857253899008712],
        ),
        (
            magma,
            256,
            [0.001462, 0.000466, 0.013866],
            [0.987053, 0.991438, 0.749504],
        ),
        (
            coolwarm,
            33,
            [0.2298057, 0.298717966, 0.753683153],
            [0.705673158, 0.01555616, 0.150232812],
        ),
    ];
    let text = prelude::wgsl(Tier::FULL);
    for (lut, len, first, last) in want {
        let stops = lut.stops();
        assert_eq!(stops.len(), len, "{}: the stop count", lut.name);
        assert_eq!(
            (stops[0], stops[len - 1]),
            (first, last),
            "{}: the first and last stops",
            lut.name
        );
        assert!(
            stops.iter().flatten().all(|x| (0.0..=1.0).contains(x)),
            "{}: a stop outside [0, 1]",
            lut.name
        );
        for s in lut.literals() {
            let line = format!("    vec3<f32>({}, {}, {}),", s[0], s[1], s[2]);
            assert!(
                text.contains(&line),
                "{}: the prelude lacks the stop {line}",
                lut.name
            );
        }
    }
}

#[test]
fn prelude_luts_parse_every_published_stop() {
    check_tables(prelude::luts());
}

negative_control!(
    prelude_luts_parse_every_published_stop,
    "a table missing its last stop must fail",
    expected = "viridis: the stop count",
    check_tables({
        let [mut v, t, m, c] = prelude::luts();
        let data = v.data;
        let cut = data.trim_end().rfind('\n').expect("a line");
        v.data = Box::leak(data[..cut].to_owned().into_boxed_str());
        [v, t, m, c]
    })
);

/// A data file's comment lines and blank lines are not stops, and a literal that is not a number reads as NaN, so
/// no stop is dropped silently.
fn check_parse_rules(parse_stops: fn(&Lut) -> Vec<[f64; 3]>) {
    let lut = |data: &'static str| Lut {
        name: "test",
        constant: "LUT_TEST",
        ramp: "ramp_test",
        data,
    };
    let stops = parse_stops(&lut("# source\n\n0.1 0.2 0.3\n  \n0.4 0.5 0.6\n"));
    assert_eq!(
        stops,
        vec![[0.1, 0.2, 0.3], [0.4, 0.5, 0.6]],
        "the stops of a commented file"
    );
    let bad = parse_stops(&lut("0.1 x 0.3\n0.4 0.5\n"));
    assert!(
        bad.len() == 2 && bad[0][1].is_nan() && bad[1][2].is_nan() && bad[1][0] == 0.4,
        "a stop that does not parse is not NaN: {bad:?}"
    );
}

#[test]
fn prelude_luts_parse_rules() {
    check_parse_rules(Lut::stops);
}

negative_control!(
    prelude_luts_parse_rules,
    "a parser that drops bad stops must fail",
    expected = "a stop that does not parse is not NaN",
    check_parse_rules(|l| l
        .stops()
        .into_iter()
        .filter(|s| s.iter().all(|x| !x.is_nan()))
        .collect())
);

fn validates(source: &str) -> Result<(), String> {
    let m = naga::front::wgsl::parse_str(source).map_err(|e| e.emit_to_string(source))?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&m)
    .map_err(|e| e.emit_to_string(source))?;
    Ok(())
}

/// At every tier, `bits(tier)` are the values `const_assert` accepts for `has_ftle` and `has_word` in the prelude, and
/// their negations are refused; `has_ensemble` is no constant (a `const` initialised from it is refused).
fn check_baked(bits: fn(Tier) -> (bool, bool)) {
    for tier in Tier::ALL {
        let p = prelude::wgsl(tier);
        let (ftle, word) = bits(tier);
        let holds =
            format!("{p}\nconst_assert has_ftle == {ftle};\nconst_assert has_word == {word};\n");
        validates(&holds).unwrap_or_else(|e| {
            panic!("at {tier:?}, has_ftle == {ftle} and has_word == {word} do not hold at compile time: {e}")
        });
        for wrong in [
            format!("{p}\nconst_assert has_ftle == {};\n", !ftle),
            format!("{p}\nconst_assert has_word == {};\n", !word),
        ] {
            assert!(
                validates(&wrong).is_err(),
                "at {tier:?}, a compile-time assertion of the wrong tier bit passes"
            );
        }
        assert!(
            validates(&format!("{p}\nconst e_baked: bool = has_ensemble();\n")).is_err(),
            "at {tier:?}, has_ensemble is a compile-time constant (it is read from a uniform)"
        );
    }
}

#[test]
fn prelude_has_consts_baked_at_compile_time() {
    check_baked(|t| (t.has_ftle, t.has_word));
}

negative_control!(
    prelude_has_consts_baked_at_compile_time,
    "tier bits read the other way round must fail",
    expected = "do not hold at compile time",
    check_baked(|t| (t.has_word, t.has_ftle))
);

const ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> spread_in: array<f32>;

@fragment
fn e_toggle(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let s = sample_read(0u, spread_in[0], has_ensemble(), vec3<f32>(1.0, 1.0, 1.0), ReadParams(0.01, 1e-6, 16u, 1000u, 0.125));
    return vec4<u32>(bitcast<u32>(s.ensemble_spread), select(0u, 1u, has_ensemble()), 7u, 0u);
}
";

/// The uniform block the host writes at E (render_gui_spec §10.1): `has_ensemble` 1 when E ≥ 1, padded to
/// 16 bytes.
fn uniform_at(e: u32) -> [u32; 4] {
    [u32::from(e >= 1), 0, 0, 0]
}

/// At every tier, the fragment variant (unpack layer, read side filling `ensemble_spread`, prelude) is compiled once
/// and drawn at E = 0, 3, 0, 3 with `words(E)` as the prelude's uniform, for spreads 0.0 and 0.5: E = 0 reads the
/// canonical quiet NaN's bits whatever the spread, E = 3 the spread itself.
fn check_toggle(gpu: &GpuHarness, words: fn(u32) -> [u32; 4]) {
    assert_eq!(
        words(0),
        uniform_at(0),
        "the host's uniform at E = 0 is not has_ensemble = 0"
    );
    assert_eq!(
        words(3),
        uniform_at(3),
        "the host's uniform at E = 3 is not has_ensemble = 1"
    );
    let layout = ledger::layout();
    let entries = ledger::gen::validate(&layout).expect("the layout validates");
    for tier in Tier::ALL {
        let source = format!(
            "{}\n{}\n{ENTRY}",
            read::assemble(&layout.words, &entries, tier, &["ensemble_spread"])
                .expect("the variant assembles"),
            prelude::wgsl(tier)
        );
        validates(&source).unwrap_or_else(|e| panic!("{e}"));
        let kernel = gpu
            .fragment(
                &source,
                "e_toggle",
                &[&[BindingKind::Uniform], &[], &[BindingKind::Storage]],
                1,
                1,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        for e in [0u32, 3, 0, 3] {
            for spread in [0.0f32, 0.5] {
                let u = words(e);
                let input = [spread.to_bits()];
                let p = kernel
                    .draw(&[&[&u], &[], &[&input]])
                    .unwrap_or_else(|e| panic!("{e}"))[0];
                assert_eq!(p[2], 7, "the variant did not draw");
                let want = if e == 0 { QNAN } else { spread.to_bits() };
                assert_eq!(
                    p[0], want,
                    "at {tier:?}, E = {e}, spread {spread}: ensemble_spread reads {:#010x}, not {want:#010x}",
                    p[0]
                );
                assert_eq!(
                    p[1],
                    u32::from(e >= 1),
                    "at {tier:?}, E = {e}: has_ensemble() is {}",
                    p[1]
                );
            }
        }
    }
}

#[test]
fn prelude_has_consts_e_toggles_without_rebake() {
    check_toggle(
        &GpuHarness::new().expect("a GPU device"),
        prelude::uniform_words,
    );
}

negative_control!(
    prelude_has_consts_e_toggles_without_rebake,
    "a uniform that reads the ensemble on at E = 0 must fail",
    expected = "E = 0",
    check_toggle(&GpuHarness::new().expect("a GPU device"), |_| [1, 0, 0, 0])
);

/// The draw-level control: the host's words right, but checked against E = 0 reading the given spread, must fail on
/// the NaN.
#[cfg(feature = "controls")]
fn check_nan_is_drawn(gpu: &GpuHarness) {
    let layout = ledger::layout();
    let entries = ledger::gen::validate(&layout).expect("the layout validates");
    let source = format!(
        "{}\n{}\n{ENTRY}",
        read::assemble(&layout.words, &entries, Tier::FULL, &["ensemble_spread"]).unwrap(),
        prelude::wgsl(Tier::FULL)
    );
    let kernel = gpu
        .fragment(
            &source,
            "e_toggle",
            &[&[BindingKind::Uniform], &[], &[BindingKind::Storage]],
            1,
            1,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let p = kernel
        .draw(&[&[&uniform_at(0)], &[], &[&[0.0f32.to_bits()]]])
        .unwrap()[0];
    assert_eq!(
        p[0],
        0.0f32.to_bits(),
        "E = 0 reads the NaN, not the spread"
    );
}

negative_control!(
    prelude_has_consts_e0_draws_the_nan,
    "E = 0 must not read a computed zero spread",
    expected = "E = 0 reads the NaN",
    check_nan_is_drawn(&GpuHarness::new().expect("a GPU device"))
);
