//! dd_colouring §5's unit test 1 and the transcription check of §3.1 (R-51; REQ-COL-033, REQ-COL-049): the colour
//! spaces' coefficients against Ottosson's reference implementation, the anchors, the polar form, the round trip
//! across the gamut lattice, and the WGSL against the Rust on the GPU.
//!
//! **The reference** (R-184): Björn Ottosson, "A perceptual color space for image processing",
//! <https://bottosson.github.io/posts/oklab/>, at its source, `bottosson/bottosson.github.io`, file
//! `posts/oklab/index.html`, commit `7561fbab5c8b982020ed212aebb0b8620c44b228` (2025-05-26). [`Ottosson`]'s values
//! are transcribed from that revision: the code listing "Converting from linear sRGB to Oklab" (`linear_srgb_to_oklab`
//! and `oklab_to_linear_srgb`), the XYZ matrix `M₁` of "Converting from XYZ to Oklab", and its "Table of example XYZ
//! and Oklab pairs", computed by its author "by transforming the XYZ coordinates to Oklab and rounding to three
//! decimals". The sRGB transfer is not Ottosson's: its constants are checked against dd_colouring §3.1 alone.
//!
//! Three sources must each equal Ottosson's digits, string for string: dd_colouring §3.1 (the corpus R-51 checks),
//! `render::colour::space::OKLAB` (the Rust source) and the WGSL's literals (the prelude's `oklab_to_linear` and
//! `colour_space.wgsl`'s `linear_to_oklab`). On the GPU each WGSL map is compared with the f64 Rust on the same f32
//! input, within the bound WGSL's stated accuracies give (WGSL § "Floating Point Accuracy"), derived at each bound.
//!
//! The round trips use the gate's lattice and threshold (`fixtures/gates/oklab-roundtrip/`): REQ-COL-049's proposed
//! tolerance, provisional until the M7 gate confirms it (R-71, R-182). Each check takes its subject as an argument, so
//! its control runs it on a wrong one and shows it fails (R-176; pitfalls §9).

use std::f64::consts::{FRAC_PI_2, LN_2, PI};
use std::path::Path;

use ledger::gen::prelude;
use render::colour::space::{self, Coefficients, Mat3, OKLAB};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;
use validation::oklab;

/// Ottosson's published values, as the pinned revision prints them (`+` dropped, `−` written `-`).
struct Ottosson;

impl Ottosson {
    /// `linear_srgb_to_oklab`'s first matrix, linear sRGB → LMS.
    const M1: [[&'static str; 3]; 3] = [
        ["0.4122214708", "0.5363325363", "0.0514459929"],
        ["0.2119034982", "0.6806995451", "0.1073969566"],
        ["0.0883024619", "0.2817188376", "0.6299787005"],
    ];
    /// `linear_srgb_to_oklab`'s second matrix, `lms^{1/3}` → OKLab; also the post's `M₂`.
    const M2: [[&'static str; 3]; 3] = [
        ["0.2104542553", "0.7936177850", "-0.0040720468"],
        ["1.9779984951", "-2.4285922050", "0.4505937099"],
        ["0.0259040371", "0.7827717662", "-0.8086757660"],
    ];
    /// `oklab_to_linear_srgb`'s closed `M₂⁻¹`: the coefficients of `a` and `b` in `l'`, `m'` and `s'` (that of `L`
    /// is 1).
    const M2_INV: [[&'static str; 2]; 3] = [
        ["0.3963377774", "0.2158037573"],
        ["-0.1055613458", "-0.0638541728"],
        ["-0.0894841775", "-1.2914855480"],
    ];
    /// `oklab_to_linear_srgb`'s last matrix, LMS → linear sRGB.
    const M1_INV: [[&'static str; 3]; 3] = [
        ["4.0767416621", "-3.3077115913", "0.2309699292"],
        ["-1.2684380046", "2.6097574011", "-0.3413193965"],
        ["-0.0041960863", "-0.7034186147", "1.7076147010"],
    ];
    /// "Converting from XYZ to Oklab"'s `M₁`, XYZ (D65, white at Y = 1) → LMS.
    const M1_XYZ: [[&'static str; 3]; 3] = [
        ["0.8189330101", "0.3618667424", "-0.1288597137"],
        ["0.0329845436", "0.9293118715", "0.0361456387"],
        ["0.0482003018", "0.2643662691", "0.6338517070"],
    ];
    /// "Table of example XYZ and Oklab pairs": D65 white, then the X, Y and Z primaries; OKLab to three decimals.
    const TABLE: [([&'static str; 3], [&'static str; 3]); 4] = [
        (["0.950", "1.000", "1.089"], ["1.000", "0.000", "0.000"]),
        (["1.000", "0.000", "0.000"], ["0.450", "1.236", "-0.019"]),
        (["0.000", "1.000", "0.000"], ["0.922", "-0.671", "0.263"]),
        (["0.000", "0.000", "1.000"], ["0.153", "-1.415", "-0.449"]),
    ];
}

fn root() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn read(rel: &str) -> String {
    let path = root().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn num(s: &str) -> f64 {
    s.parse()
        .unwrap_or_else(|e| panic!("`{s}` is not a number: {e}"))
}

fn mat(m: &[[&str; 3]; 3]) -> Mat3 {
    m.map(|row| row.map(num))
}

fn mul(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
    m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
}

/// The f32 unit roundoff, `2⁻²⁴`.
const U: f64 = f32::EPSILON as f64 / 2.0;

// ── The coefficients (REQ-COL-033, R-51) ─────────────────────────────────────────────────────────────────────────

/// `M₂⁻¹` with its first column, 1, from Ottosson's closed coefficients.
fn ottosson_m2_inv() -> Mat3 {
    Ottosson::M2_INV.map(|[a, b]| [1.0, num(a), num(b)])
}

/// Every coefficient of `k` is Ottosson's, exactly: the decimal he prints, read as f64.
fn check_shared_source(k: &Coefficients) {
    for (name, got, want) in [
        ("M₁", k.m1, mat(&Ottosson::M1)),
        ("M₂", k.m2, mat(&Ottosson::M2)),
        ("M₂⁻¹", k.m2_inv, ottosson_m2_inv()),
        ("M₁⁻¹", k.m1_inv, mat(&Ottosson::M1_INV)),
    ] {
        for (i, (g, w)) in got.iter().zip(want).enumerate() {
            assert!(
                *g == w,
                "render::colour::space's {name} row {i} is {g:?}, not Ottosson's {w:?}"
            );
        }
    }
}

#[test]
fn oklab_transcription_shared_source() {
    check_shared_source(&OKLAB);
}

negative_control!(
    oklab_transcription_shared_source,
    "a tenth-decimal slip in M₁ must miss Ottosson's digits",
    expected = "not Ottosson's",
    check_shared_source(&Coefficients {
        m1: [
            [0.4122214709, 0.5363325363, 0.0514459929],
            OKLAB.m1[1],
            OKLAB.m1[2]
        ],
        ..OKLAB
    })
);

/// dd_colouring §3.1, the text between its heading and §3.2's.
fn section_3_1() -> String {
    let doc = read("docs/design/principia_dd_colouring.md");
    let start = doc
        .find("### 3.1 Colour spaces")
        .expect("dd_colouring has §3.1");
    let end = doc[start..].find("### 3.2").expect("dd_colouring has §3.2") + start;
    doc[start..end].to_owned()
}

/// `text` with the minus sign written `-` and `+` dropped, as [`Ottosson`] writes his digits.
fn plain(text: &str) -> String {
    text.replace('−', "-").replace('+', "")
}

/// The nine entries of the matrix `name = [ … ]` in `section`, row by row, as written.
fn doc_matrix(section: &str, name: &str) -> Vec<String> {
    let marker = format!("{name} = [");
    let at = section
        .find(&marker)
        .unwrap_or_else(|| panic!("§3.1 has no `{marker}`"))
        + marker.len();
    let end = section[at..].find(']').expect("the matrix closes") + at;
    plain(&section[at..end])
        .split_whitespace()
        .map(str::to_owned)
        .collect()
}

/// The closed coefficients of `a` and `b` in `§3.1`'s `<lms>' = L ± …a ± …b`, signed.
fn doc_closed(section: &str, lms: char) -> Vec<String> {
    let marker = format!("`{lms}' = L ");
    let at = section
        .find(&marker)
        .unwrap_or_else(|| panic!("§3.1 has no `{marker}`"))
        + marker.len();
    let end = section[at..].find('`').expect("the formula closes") + at;
    let text = section[at..end].replace('−', "-");
    let tokens: Vec<&str> = text.split_whitespace().collect();
    tokens
        .chunks(2)
        .map(|pair| {
            let digits = pair[1].trim_end_matches(['a', 'b']);
            if pair[0] == "-" {
                format!("-{digits}")
            } else {
                digits.to_owned()
            }
        })
        .collect()
}

fn flat<const N: usize>(m: &[[&str; N]; 3]) -> Vec<String> {
    m.iter().flatten().map(|s| (*s).to_owned()).collect()
}

/// Every coefficient of dd_colouring §3.1, `section`, is Ottosson's digit for digit (R-51).
fn check_dd_colouring(section: &str) {
    let mut closed = Vec::new();
    for lms in ['l', 'm', 's'] {
        closed.extend(doc_closed(section, lms));
    }
    for (name, got, want) in [
        ("M₁", doc_matrix(section, "M₁"), flat(&Ottosson::M1)),
        ("M₂", doc_matrix(section, "M₂"), flat(&Ottosson::M2)),
        ("M₁⁻¹", doc_matrix(section, "M₁⁻¹"), flat(&Ottosson::M1_INV)),
        ("the closed M₂⁻¹", closed, flat(&Ottosson::M2_INV)),
    ] {
        assert!(
            got == want,
            "dd_colouring §3.1's {name} is {got:?}, not Ottosson's {want:?}"
        );
    }
}

#[test]
fn oklab_transcription_dd_colouring() {
    check_dd_colouring(&section_3_1());
}

negative_control!(
    oklab_transcription_dd_colouring,
    "a transposed pair of digits in §3.1's M₁⁻¹ must miss Ottosson's",
    expected = "not Ottosson's",
    check_dd_colouring(&section_3_1().replace("2.6097574011", "2.6097574101"))
);

/// The sRGB transfer's constants in §3.1's sentence, in order: the slope, the decode's threshold, the offset, the
/// scale, the exponent and the encode's threshold.
fn doc_transfer(section: &str) -> Vec<f64> {
    let line = section
        .lines()
        .find(|l| l.starts_with("**sRGB transfer**"))
        .expect("§3.1 states the sRGB transfer");
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .filter(|t| t.contains('.') && t.chars().any(|c| c.is_ascii_digit()))
        .map(num)
        .collect()
}

/// `render::colour::space`'s transfer constants are §3.1's, `section`'s, and the f64 transfer at its thresholds is
/// the formula there: the linear segment at and below each, the power segment above.
fn check_transfer(section: &str) {
    let want = doc_transfer(section);
    let got = vec![
        space::SRGB_SLOPE,
        space::SRGB_DECODE_THRESHOLD,
        space::SRGB_OFFSET,
        space::SRGB_SCALE,
        space::SRGB_GAMMA,
        space::SRGB_ENCODE_THRESHOLD,
    ];
    assert!(
        got == want,
        "the transfer's constants are {got:?}, not dd_colouring §3.1's {want:?}"
    );
    let [slope, dec, off, scale, gamma, enc] =
        [want[0], want[1], want[2], want[3], want[4], want[5]];
    let above = 0.5;
    for (what, got, want) in [
        (
            "decode at its threshold",
            space::srgb_to_linear(dec),
            dec / slope,
        ),
        (
            "decode above it",
            space::srgb_to_linear(above),
            ((above + off) / scale).powf(gamma),
        ),
        (
            "encode at its threshold",
            space::linear_to_srgb(enc),
            slope * enc,
        ),
        (
            "encode above it",
            space::linear_to_srgb(above),
            scale * above.powf(1.0 / gamma) - off,
        ),
    ] {
        assert!(
            got == want,
            "the transfer's {what} is {got}, not §3.1's {want}"
        );
    }
}

#[test]
fn oklab_transcription_srgb_transfer() {
    check_transfer(&section_3_1());
}

negative_control!(
    oklab_transcription_srgb_transfer,
    "a §3.1 with the decode's threshold mistyped must miss the constants",
    expected = "not dd_colouring §3.1's",
    check_transfer(&section_3_1().replace("0.04045", "0.04054"))
);

/// The float literals of the WGSL function `name` in `source`, in order, each signed by the `-` before it.
fn wgsl_literals(source: &str, name: &str) -> Vec<String> {
    let marker = format!("fn {name}(");
    let at = source
        .find(&marker)
        .unwrap_or_else(|| panic!("the WGSL has no `{marker}`"));
    let end = source[at..].find("\n}\n").expect("the function closes") + at;
    let body = source[at..end].replace(['(', ')', ',', ';'], " ");
    let tokens: Vec<&str> = body.split_whitespace().collect();
    let mut out = Vec::new();
    for (i, t) in tokens.iter().enumerate() {
        let digits = t.trim_start_matches('-');
        let literal =
            digits.contains('.') && digits.chars().all(|c| c.is_ascii_digit() || c == '.');
        if literal {
            let negative = t.starts_with('-') || (i > 0 && tokens[i - 1] == "-");
            out.push(if negative {
                format!("-{digits}")
            } else {
                digits.to_owned()
            });
        }
    }
    out
}

/// The WGSL's coefficients are Ottosson's digit for digit: `colour_space`'s `linear_to_oklab` is `M₁` then `M₂`, and
/// `prelude`'s `oklab_to_linear` the closed `M₂⁻¹` then `M₁⁻¹`.
fn check_wgsl(colour_space: &str, prelude: &str) {
    let forward = [flat(&Ottosson::M1), flat(&Ottosson::M2)].concat();
    let inverse = [flat(&Ottosson::M2_INV), flat(&Ottosson::M1_INV)].concat();
    for (what, got, want) in [
        (
            "colour_space.wgsl's linear_to_oklab",
            wgsl_literals(colour_space, "linear_to_oklab"),
            forward,
        ),
        (
            "the prelude's oklab_to_linear",
            wgsl_literals(prelude, "oklab_to_linear"),
            inverse,
        ),
    ] {
        assert!(
            got == want,
            "{what}'s coefficients are {got:?}, not Ottosson's {want:?}"
        );
    }
}

const COLOUR_SPACE_WGSL: &str = "crates/render/shaders/wgsl/lib/colour_space.wgsl";

#[test]
fn oklab_transcription_wgsl() {
    check_wgsl(&read(COLOUR_SPACE_WGSL), &read(prelude::PATH));
}

negative_control!(
    oklab_transcription_wgsl,
    "a WGSL M₂ entry with its sign flipped must miss Ottosson's",
    expected = "not Ottosson's",
    check_wgsl(
        &read(COLOUR_SPACE_WGSL).replace("- 0.0040720468", "+ 0.0040720468"),
        &read(prelude::PATH)
    )
);

// ── The anchors (dd_colouring §5, unit test 1) ───────────────────────────────────────────────────────────────────

/// `x` to three decimals, as an integer number of thousandths: Ottosson's table's rounding.
fn thousandths(x: f64) -> i64 {
    (x * 1000.0).round() as i64
}

/// The anchors through `to_lab`, linear sRGB → OKLab: white, `(1, 1, 1)`, goes to `(1, 0, 0)` (dd_colouring §5), in
/// f64 through `to_lab` and in f32 through the shared source; and each of Ottosson's published pairs, its XYZ taken
/// to linear sRGB through his XYZ `M₁` and the shared `M₁⁻¹` (`rgb = M₁⁻¹ · M₁_XYZ · xyz`, Ottosson's two `M₁` both
/// mapping into one LMS), rounds to his OKLab at three decimals. The shared path is then `M₂ · (M₁ · M₁⁻¹ · lms)^{1/3}`,
/// so it checks `M₂`, the real cube root (Z's `l` is negative) and that `M₁` inverts `M₁⁻¹`.
fn check_anchors(to_lab: fn([f64; 3]) -> [f64; 3]) {
    let one = [1000, 0, 0];
    let white = to_lab([1.0; 3]);
    let white32 = space::linear_to_oklab([1.0f32; 3]).map(f64::from);
    for (what, lab) in [("f64", white), ("f32", white32)] {
        assert!(
            lab.map(thousandths) == one,
            "linear sRGB white goes to {lab:?} in {what}, not (1, 0, 0)"
        );
    }
    let m1_xyz = mat(&Ottosson::M1_XYZ);
    for (xyz, want) in Ottosson::TABLE {
        let rgb = mul(&OKLAB.m1_inv, mul(&m1_xyz, xyz.map(num)));
        let got = to_lab(rgb);
        assert!(
            got.map(thousandths) == want.map(|s| thousandths(num(s))),
            "XYZ {xyz:?} goes to OKLab {got:?}, not Ottosson's published {want:?}"
        );
    }
}

#[test]
fn oklab_transcription_anchors() {
    check_anchors(space::linear_to_oklab);
}

negative_control!(
    oklab_transcription_anchors,
    "M₂'s a-row with two third-decimal slips that cancel at white must miss a published pair",
    expected = "not Ottosson's published",
    check_anchors(|rgb| {
        let mut k = OKLAB;
        k.m2[1][0] += 5e-3;
        k.m2[1][1] -= 5e-3;
        space::linear_to_oklab_with(&k, rgb)
    })
);

// ── The polar form (dd_colouring §3.1) ───────────────────────────────────────────────────────────────────────────

/// OKLCH through `to_lch` and back through `to_lab`, in f64: `C = √(a² + b²)` and `h = atan2(b, a)` at the four
/// axis directions and at the 3–4–5 triangle, `h = 0` at the achromatic `C = 0`, signed zeros included (atan2 gives
/// −π at `(−0, −0)`); then `to_lab` inverts `to_lch` on the
/// lattice's colours within `8ε` of the larger of `|L|` and `C` (a handful of f64 roundings).
fn check_polar(to_lch: fn([f64; 3]) -> [f64; 3], to_lab: fn([f64; 3]) -> [f64; 3]) {
    let tight = 4.0 * f64::EPSILON;
    for (lab, want) in [
        ([0.7, 0.1, 0.0], [0.7, 0.1, 0.0]),
        ([0.7, 0.0, 0.1], [0.7, 0.1, FRAC_PI_2]),
        ([0.7, -0.1, 0.0], [0.7, 0.1, PI]),
        ([0.7, 0.0, -0.1], [0.7, 0.1, -FRAC_PI_2]),
        ([0.7, 0.0, 0.0], [0.7, 0.0, 0.0]),
        ([0.7, -0.0, -0.0], [0.7, 0.0, 0.0]),
        ([0.7, 0.03, 0.04], [0.7, 0.05, (4.0f64 / 3.0).atan()]),
    ] {
        let got = to_lch(lab);
        assert!(
            (0..3).all(|i| (got[i] - want[i]).abs() <= tight * want[i].abs().max(1.0)),
            "OKLab {lab:?} goes to OKLCH {got:?}, not {want:?}"
        );
    }
    for lab in lattice_labs() {
        let back = to_lab(to_lch(lab));
        let scale = lab[0].abs().max(lab[1].hypot(lab[2]));
        assert!(
            (0..3).all(|i| (back[i] - lab[i]).abs() <= 8.0 * f64::EPSILON * scale),
            "OKLCH does not invert at OKLab {lab:?}: back at {back:?}"
        );
    }
}

/// The lattice's colours (the gate's, `lattice.json`), in OKLab, f64.
fn lattice_labs() -> Vec<[f64; 3]> {
    lattice()
        .iter()
        .map(|&c| space::srgb_to_oklab(c.map(|x| f64::from(x) / 255.0)))
        .collect()
}

#[test]
fn oklab_transcription_polar() {
    check_polar(space::oklab_to_oklch, space::oklch_to_oklab);
}

negative_control!(
    oklab_transcription_polar,
    "atan2 with its arguments swapped must miss the hue",
    expected = "goes to OKLCH",
    check_polar(
        |[l, a, b]| space::oklab_to_oklch([l, b, a]),
        space::oklch_to_oklab
    )
);

/// The polar form in f32, as the CPU-side generators run it: `to_lch` at [`check_polar`]'s points within `4ε_f32` of
/// the f64 values (relative, or absolute below 1), and `to_lab` inverting it on the lattice's f32 colours within
/// `8ε_f32` of the larger of `|L|` and `C`.
fn check_polar_f32(to_lch: fn([f32; 3]) -> [f32; 3], to_lab: fn([f32; 3]) -> [f32; 3]) {
    let eps = f64::from(f32::EPSILON);
    for (lab, want) in [
        ([0.7f32, 0.1, 0.0], [0.7, 0.1, 0.0]),
        ([0.7, 0.0, 0.1], [0.7, 0.1, FRAC_PI_2]),
        ([0.7, -0.1, 0.0], [0.7, 0.1, PI]),
        ([0.7, 0.0, -0.1], [0.7, 0.1, -FRAC_PI_2]),
        ([0.7, -0.0, -0.0], [0.7, 0.0, 0.0]),
        ([0.7, 0.03, 0.04], [0.7, 0.05, (4.0f64 / 3.0).atan()]),
    ] {
        let got = wide(to_lch(lab));
        assert!(
            (0..3).all(|i| (got[i] - want[i]).abs() <= 4.0 * eps * want[i].abs().max(1.0)),
            "f32 OKLab {lab:?} goes to OKLCH {got:?}, not {want:?}"
        );
    }
    for code in lattice() {
        let lab = space::srgb_to_oklab(code.map(|x| f32::from(x) / 255.0));
        let back = to_lab(to_lch(lab));
        let scale = f64::from(lab[0].abs().max(lab[1].hypot(lab[2])));
        assert!(
            (0..3).all(|i| (f64::from(back[i]) - f64::from(lab[i])).abs() <= 8.0 * eps * scale),
            "f32 OKLCH does not invert at OKLab {lab:?}: back at {back:?}"
        );
    }
}

#[test]
fn oklab_transcription_polar_f32() {
    check_polar_f32(space::oklab_to_oklch, space::oklch_to_oklab);
}

negative_control!(
    oklab_transcription_polar_f32,
    "an f32 inverse taking the hue in turns must miss the colour",
    expected = "f32 OKLCH does not invert",
    check_polar_f32(space::oklab_to_oklch, |[l, c, h]| space::oklch_to_oklab([
        l,
        c,
        h / std::f32::consts::TAU
    ]))
);

/// The composite maps are their definitions, bit for bit, in f32 and f64 at every lattice colour: `srgb_to_oklab`
/// decodes then takes linear sRGB to OKLab, and `oklab_to_srgb` takes OKLab to linear sRGB then encodes.
fn check_compositions(
    srgb_to_oklab: fn([f32; 3]) -> [f32; 3],
    oklab_to_srgb: fn([f32; 3]) -> [f32; 3],
    srgb_to_oklab64: fn([f64; 3]) -> [f64; 3],
    oklab_to_srgb64: fn([f64; 3]) -> [f64; 3],
) {
    for code in lattice() {
        let c = code.map(|x| f32::from(x) / 255.0);
        let lab = space::linear_to_oklab(c.map(space::srgb_to_linear));
        let c64 = wide(c);
        let lab64 = space::linear_to_oklab(c64.map(space::srgb_to_linear));
        for (what, ok) in [
            ("f32 srgb_to_oklab", srgb_to_oklab(c) == lab),
            (
                "f32 oklab_to_srgb",
                oklab_to_srgb(lab) == space::oklab_to_linear(lab).map(space::linear_to_srgb),
            ),
            ("f64 srgb_to_oklab", srgb_to_oklab64(c64) == lab64),
            (
                "f64 oklab_to_srgb",
                oklab_to_srgb64(lab64) == space::oklab_to_linear(lab64).map(space::linear_to_srgb),
            ),
        ] {
            assert!(ok, "{what} is not its definition at sRGB code {code:?}");
        }
    }
}

#[test]
fn oklab_transcription_compositions() {
    check_compositions(
        space::srgb_to_oklab,
        space::oklab_to_srgb,
        space::srgb_to_oklab,
        space::oklab_to_srgb,
    );
}

negative_control!(
    oklab_transcription_compositions,
    "an srgb_to_oklab that skips the decode must miss its definition",
    expected = "f32 srgb_to_oklab is not its definition",
    check_compositions(
        space::linear_to_oklab,
        space::oklab_to_srgb,
        space::srgb_to_oklab,
        space::oklab_to_srgb,
    )
);

// ── The round trip across the gamut lattice (REQ-COL-049) ────────────────────────────────────────────────────────

/// The gate's lattice, `fixtures/gates/oklab-roundtrip/lattice.json`, as 8-bit sRGB codes, red slowest.
fn lattice() -> Vec<[u8; 3]> {
    let input = oklab::input(root(), "lattice.json").unwrap_or_else(|e| panic!("{e}"));
    let codes = oklab::codes(input.stride).unwrap_or_else(|e| panic!("{e}"));
    let mut out = Vec::new();
    for &r in &codes {
        for &g in &codes {
            for &b in &codes {
                out.push([r, g, b]);
            }
        }
    }
    out
}

/// The gate's threshold, REQ-COL-049's proposed tolerance (`fixtures/gates/oklab-roundtrip/gate.json`).
fn tolerance() -> f64 {
    validation::gate::config(root(), oklab::NAME)
        .unwrap_or_else(|e| panic!("{e}"))
        .threshold
        .value
}

/// The round trip through `k` across the lattice, in f32 (the gate's measurement) and in f64, within `tol` on every
/// channel, both linear sRGB ↔ OKLab and the whole chain, encoded.
fn check_round_trip_cpu(k: &Coefficients, tol: f64) {
    for code in lattice() {
        let (lin, enc) = oklab::round_trip(k, code);
        let c = code.map(|x| f64::from(x) / 255.0);
        let l64 = c.map(space::srgb_to_linear);
        let back = space::oklab_to_linear_with(k, space::linear_to_oklab_with(k, l64));
        let lin64 = (0..3).map(|i| (back[i] - l64[i]).abs()).fold(0.0, f64::max);
        let enc64 = (0..3)
            .map(|i| (space::linear_to_srgb(back[i]) - c[i]).abs())
            .fold(0.0, f64::max);
        for (what, e) in [
            ("f32 linear", lin),
            ("f32 encoded", enc),
            ("f64 linear", lin64),
            ("f64 encoded", enc64),
        ] {
            assert!(
                e <= tol,
                "the {what} round trip at sRGB code {code:?} is off by {e:e}, beyond the tolerance {tol:e}"
            );
        }
    }
}

#[test]
fn oklab_transcription_round_trip_cpu() {
    check_round_trip_cpu(&OKLAB, tolerance());
}

negative_control!(
    oklab_transcription_round_trip_cpu,
    "M₁⁻¹ with a fourth-decimal slip must break the round trip",
    expected = "beyond the tolerance",
    check_round_trip_cpu(
        &Coefficients {
            m1_inv: [
                [4.0768416621, -3.3077115913, 0.2309699292],
                OKLAB.m1_inv[1],
                OKLAB.m1_inv[2]
            ],
            ..OKLAB
        },
        tolerance()
    )
);

// ── The WGSL on the GPU (REQ-COL-033) ────────────────────────────────────────────────────────────────────────────

/// The test entry appended to the prelude and `colour_space.wgsl`: each pixel of a `CASE_WIDTH`-wide target applies
/// one operation to one colour, `cases[i]` for the pixel at index i (row-major; the padding pixels repeat the last
/// case), and returns the result's bits. Word 0 is the operation, words 1–3 the colour's bits. Operations 7 and 8 are
/// the round trips, returning the difference from the start: the encoded chain, and linear ↔ OKLab from the decoded
/// colour.
const ENTRY: &str = r"
@group(2) @binding(0) var<storage, read> cases: array<vec4<u32>>;

const CASE_WIDTH: u32 = 1024u;

@fragment
fn t_colour_space(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    let i = min(u32(pos.y) * CASE_WIDTH + u32(pos.x), arrayLength(&cases) - 1u);
    let c = cases[i];
    let x = bitcast<vec3<f32>>(c.yzw);
    var r = vec3<f32>(0.0);
    switch c.x {
        case 1u: { r = linear_to_oklab(x); }
        case 2u: { r = oklab_to_linear(x); }
        case 3u: { r = srgb_to_oklab(x); }
        case 4u: { r = oklab_to_srgb(x); }
        case 5u: { r = oklab_to_oklch(x); }
        case 6u: { r = oklch_to_oklab(x); }
        case 7u: { r = oklab_to_srgb(srgb_to_oklab(x)) - x; }
        case 8u: {
            let lin = srgb_to_linear(x);
            r = oklab_to_linear(linear_to_oklab(lin)) - lin;
        }
        default: {}
    }
    return vec4<u32>(bitcast<vec3<u32>>(r), 0u);
}
";

/// `ENTRY`'s target width.
const CASE_WIDTH: usize = 1024;

const LINEAR_TO_OKLAB: u32 = 1;
const OKLAB_TO_LINEAR: u32 = 2;
const SRGB_TO_OKLAB: u32 = 3;
const OKLAB_TO_SRGB: u32 = 4;
const OKLAB_TO_OKLCH: u32 = 5;
const OKLCH_TO_OKLAB: u32 = 6;
const ROUND_TRIP_SRGB: u32 = 7;
const ROUND_TRIP_LINEAR: u32 = 8;

/// The WGSL the GPU checks read, with at most one mutation, a control's: `from` replaced by `to`.
#[derive(Clone, Copy, Debug)]
struct Text {
    from: &'static str,
    to: &'static str,
}

const AS_IS: Text = Text { from: "", to: "" };

impl Text {
    fn apply(self, text: String) -> String {
        if self.from.is_empty() {
            return text;
        }
        assert!(
            text.contains(self.from),
            "the mutation's target `{}` is not in the WGSL",
            self.from
        );
        text.replace(self.from, self.to)
    }
}

/// Each `(op, colour)` evaluated on the GPU after the checked-in prelude and `colour_space.wgsl`, `text` applied:
/// one draw, a pixel per case, the result as f32.
fn run(text: Text, cases: &[(u32, [f32; 3])]) -> Vec<[f32; 3]> {
    let gpu = GpuHarness::new().expect("a GPU device");
    let module = text.apply(format!(
        "{}\n{}\n{ENTRY}",
        read(prelude::PATH),
        read(COLOUR_SPACE_WGSL)
    ));
    let words: Vec<u32> = cases
        .iter()
        .flat_map(|(op, x)| [*op, x[0].to_bits(), x[1].to_bits(), x[2].to_bits()])
        .collect();
    let rows = cases.len().div_ceil(CASE_WIDTH);
    let kernel = gpu
        .fragment(
            &module,
            "t_colour_space",
            &[&[], &[], &[BindingKind::Storage]],
            CASE_WIDTH as u32,
            rows as u32,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    let pixels = kernel
        .draw(&[&[], &[], &[&words]])
        .unwrap_or_else(|e| panic!("{e}"));
    pixels[..cases.len()]
        .iter()
        .map(|p| [p[0], p[1], p[2]].map(f32::from_bits))
        .collect()
}

/// WGSL's absolute error bound on `log2(v)`: `2⁻²¹` on [0.5, 2], else 3 ULP, at most `6U·|log2 v|`.
fn log2_err(v: f64) -> f64 {
    if (0.5..=2.0).contains(&v) {
        2f64.powi(-21)
    } else {
        6.0 * U * v.log2().abs()
    }
}

/// The relative error bound of WGSL's `pow(v, y)`, `v > 0`, for an exponent `y` that is f32 rounding of the exact
/// one: `pow` is inherited from `exp2(y · log2 v)`. The exponent `t = y·log2 v` is off by `|y|·log2_err(v)` plus its
/// product's rounding, `U·|t|`, which `exp2` turns into `ln 2` times as much relatively; `exp2` itself is within
/// `3 + 2|t|` ULP, at most `(6 + 4|t|)·U` relatively; and `y`'s own rounding, relative `U`, moves the result by
/// `|y·ln v|·U` relatively.
fn pow_rel(v: f64, y: f64) -> f64 {
    let t = y * v.log2();
    LN_2 * (y.abs() * log2_err(v) + U * t.abs())
        + (6.0 + 4.0 * t.abs()) * U
        + (y * v.ln()).abs() * U
}

/// The bound on a 3-term f32 dot product with f32-rounded coefficients `row` and exact `x`: four roundings per term
/// (the coefficient, the product, two sums), `4.01U` times the sum of the terms' magnitudes.
fn dot_bound(row: &[f64; 3], x: [f64; 3]) -> f64 {
    4.01 * U * (0..3).map(|j| (row[j] * x[j]).abs()).sum::<f64>()
}

/// The decoded value's relative error bound on the GPU, `srgb_to_linear(c)`: on the linear segment, `c / 12.92`, a
/// division (2.5 ULP, `5U`) and the constant's rounding (`U`); on the power segment, `x = (c + 0.055)/1.055` within
/// `8U` (the sum, both constants, the division), which `x^2.4` multiplies by 2.4, plus `pow`'s own ([`pow_rel`]).
fn decode_rel(c: f64) -> f64 {
    if c <= space::SRGB_DECODE_THRESHOLD {
        6.0 * U
    } else {
        let x = (c + space::SRGB_OFFSET) / space::SRGB_SCALE;
        space::SRGB_GAMMA * 8.0 * U + pow_rel(x, space::SRGB_GAMMA)
    }
}

/// Each OKLab channel's bound on the GPU's `linear_to_oklab(rgb)` against the f64 one, each `rgb` channel already off
/// by `rel_in` of itself. `lms` is off by its dot product's rounding ([`dot_bound`]) and the input's error through
/// `M₁`. The cube root of `v = |lms|` moves by at most `(v − e)^{−2/3}·e/3` for an input error `e < v/2`, else by
/// `2^{2/3}·e^{1/3}` (the cube root's modulus of continuity), and `pow` adds [`pow_rel`] of the root; a zero `lms` is
/// a zero root, exactly, both sides. `M₂` then sums the roots' errors with its absolute coefficients, plus its own
/// dot product's rounding. Second-order terms are below 1% here: the total is raised by 1%.
fn forward_bound(rgb: [f64; 3], rel_in: [f64; 3]) -> [f64; 3] {
    let roots: Vec<(f64, f64)> = OKLAB
        .m1
        .iter()
        .map(|row| {
            let lms = row[0] * rgb[0] + row[1] * rgb[1] + row[2] * rgb[2];
            let e = dot_bound(row, rgb)
                + (0..3)
                    .map(|j| (row[j] * rgb[j] * rel_in[j]).abs())
                    .sum::<f64>();
            let v = lms.abs();
            let q = v.cbrt();
            let moved = if e < v / 2.0 {
                (v - e).powf(-2.0 / 3.0) * e / 3.0
            } else {
                2f64.powf(2.0 / 3.0) * e.cbrt()
            };
            let own = if v > 0.0 {
                q * pow_rel(v, 1.0 / 3.0)
            } else {
                0.0
            };
            (q.copysign(lms), moved + own)
        })
        .collect();
    OKLAB.m2.map(|row| {
        let q = [roots[0].0, roots[1].0, roots[2].0];
        1.01 * ((0..3).map(|i| row[i].abs() * roots[i].1).sum::<f64>() + dot_bound(&row, q))
    })
}

/// Each linear channel's bound on the GPU's `oklab_to_linear(lab)` against the f64 one, `lab` exact: `p = M₂⁻¹·Lab`
/// within its dot product's rounding, `e_p`; the cube `p³` within `3p²·e_p` plus two products' rounding, `2.01U·|p|³`;
/// `M₁⁻¹` sums those with its absolute coefficients, plus its own dot product's rounding; raised by 1% for the
/// second-order terms.
fn inverse_bound(lab: [f64; 3]) -> [f64; 3] {
    let cubes: Vec<(f64, f64)> = OKLAB
        .m2_inv
        .iter()
        .map(|row| {
            let p = row[0] * lab[0] + row[1] * lab[1] + row[2] * lab[2];
            let e = dot_bound(row, lab);
            (p * p * p, 3.0 * p * p * e + 2.01 * U * (p * p * p).abs())
        })
        .collect();
    OKLAB.m1_inv.map(|row| {
        let lms = [cubes[0].0, cubes[1].0, cubes[2].0];
        1.01 * ((0..3).map(|i| row[i].abs() * cubes[i].1).sum::<f64>() + dot_bound(&row, lms))
    })
}

/// The gap between the transfer's two segments at a threshold: a value within an error of it may take either
/// branch, so the bound adds it there.
fn junction(decode: bool) -> f64 {
    if decode {
        let t = space::SRGB_DECODE_THRESHOLD;
        (t / space::SRGB_SLOPE
            - ((t + space::SRGB_OFFSET) / space::SRGB_SCALE).powf(space::SRGB_GAMMA))
        .abs()
    } else {
        let t = space::SRGB_ENCODE_THRESHOLD;
        (space::SRGB_SLOPE * t
            - (space::SRGB_SCALE * t.powf(1.0 / space::SRGB_GAMMA) - space::SRGB_OFFSET))
            .abs()
    }
}

/// The bound on the GPU's `linear_to_srgb` of a linear value `lin` already off by `e`: the encode's slope over
/// `[lin − e, lin + e]` times `e` (12.92 on the linear segment, and above the power segment's slope everywhere on it;
/// the power segment's falls with `lin`), plus the encode's own error: `12.92·c` within `2.01U`, relatively;
/// `1.055·c^{1/2.4} − 0.055` within [`pow_rel`] and two roundings of the power, then the difference's rounding and
/// the offset's; and the segments' gap where `lin` is within `e` of the threshold.
fn encode_bound(lin: f64, e: f64) -> f64 {
    let t = space::SRGB_ENCODE_THRESHOLD;
    let lo = lin - e;
    let slope = if lo <= t {
        space::SRGB_SLOPE
    } else {
        space::SRGB_SCALE / space::SRGB_GAMMA * lo.powf(1.0 / space::SRGB_GAMMA - 1.0)
    };
    let own = if lin <= t {
        2.01 * U * space::SRGB_SLOPE * lin.abs()
    } else {
        let v = space::SRGB_SCALE * lin.powf(1.0 / space::SRGB_GAMMA);
        v * (pow_rel(lin, 1.0 / space::SRGB_GAMMA) + 2.01 * U)
            + U * (v - space::SRGB_OFFSET).abs()
            + U * space::SRGB_OFFSET
    };
    let gap = if (lin - t).abs() <= e {
        junction(false)
    } else {
        0.0
    };
    slope * e + own + gap
}

/// The bound on the GPU's `oklab_to_oklch(lab)` against the f64 one: `L` is passed through exactly; `C`, a square
/// root (inherited from `1/inverseSqrt`: 2 ULP, then 2.5 ULP for the reciprocal, `9U`) of a sum within `3.01U`, within
/// `10.6U` of itself, written `11U`; `h` within atan2's 4096 ULP, at most `8192U·|h|`, where WGSL bounds it: both
/// arguments normal. Elsewhere `h` is unbounded (infinity), and `C = 0` gives `h = 0` exactly on both sides.
fn oklch_bound(lab: [f64; 3]) -> [f64; 3] {
    let [_, a, b] = lab;
    let c = a.hypot(b);
    let normal = |x: f64| x.abs() >= f64::from(f32::MIN_POSITIVE);
    let h = if c == 0.0 {
        0.0
    } else if normal(a) && normal(b) {
        8192.0 * U * b.atan2(a).abs()
    } else {
        f64::INFINITY
    };
    [0.0, 11.0 * U * c, h]
}

/// The bound on the GPU's `oklch_to_oklab(lch)`, `h` in [−π, π]: `L` exact; `a` and `b` within `C·2⁻¹¹`, WGSL's
/// `cos` and `sin` there, plus the product's rounding.
fn polar_bound(lch: [f64; 3]) -> [f64; 3] {
    let c = lch[1].abs();
    [
        0.0,
        c * (2f64.powi(-11) + 2.01 * U),
        c * (2f64.powi(-11) + 2.01 * U),
    ]
}

/// `lch`'s hue moved into [−π, π] if f32 rounding put it just outside (f32's nearest π is above π).
fn in_range(lch: [f32; 3]) -> [f32; 3] {
    let h = lch[2];
    let h = if f64::from(h).abs() > PI {
        f32::from_bits(h.to_bits() - 1)
    } else {
        h
    };
    [lch[0], lch[1], h]
}

fn wide(x: [f32; 3]) -> [f64; 3] {
    x.map(f64::from)
}

/// Every WGSL colour-space map, `text` applied, against the f64 Rust on the same f32 input, at every colour of the
/// lattice: `linear_to_oklab` and `srgb_to_oklab` on the colour (linear and encoded), `oklab_to_linear`,
/// `oklab_to_srgb` and `oklab_to_oklch` on its f32 OKLab, `oklch_to_oklab` on its f32 OKLCH; each channel within the
/// bound derived for it.
fn check_gpu_agrees(text: Text) {
    let mut cases = Vec::new();
    for code in lattice() {
        let c = code.map(|x| f32::from(x) / 255.0);
        let lin = c.map(space::srgb_to_linear);
        let lab = space::linear_to_oklab(lin);
        let lch = in_range(space::oklab_to_oklch(lab));
        cases.extend([
            (LINEAR_TO_OKLAB, lin),
            (SRGB_TO_OKLAB, c),
            (OKLAB_TO_LINEAR, lab),
            (OKLAB_TO_SRGB, lab),
            (OKLAB_TO_OKLCH, lab),
            (OKLCH_TO_OKLAB, lch),
        ]);
    }
    let got = run(text, &cases);
    for ((op, x), g) in cases.iter().zip(&got) {
        let x64 = wide(*x);
        let (name, want, bound) = match *op {
            LINEAR_TO_OKLAB => (
                "linear_to_oklab",
                space::linear_to_oklab(x64),
                forward_bound(x64, [0.0; 3]),
            ),
            SRGB_TO_OKLAB => {
                let lin = x64.map(space::srgb_to_linear);
                let rel = x64.map(|c| {
                    let gap = (c - space::SRGB_DECODE_THRESHOLD).abs() <= 8.0 * U * c;
                    decode_rel(c)
                        + if gap {
                            junction(true) / space::srgb_to_linear(c)
                        } else {
                            0.0
                        }
                });
                (
                    "srgb_to_oklab",
                    space::srgb_to_oklab(x64),
                    forward_bound(lin, rel),
                )
            }
            OKLAB_TO_LINEAR => (
                "oklab_to_linear",
                space::oklab_to_linear(x64),
                inverse_bound(x64),
            ),
            OKLAB_TO_SRGB => {
                let lin = space::oklab_to_linear(x64);
                let e = inverse_bound(x64);
                let bound = [0, 1, 2].map(|i| encode_bound(lin[i], e[i]));
                ("oklab_to_srgb", space::oklab_to_srgb(x64), bound)
            }
            OKLAB_TO_OKLCH => (
                "oklab_to_oklch",
                space::oklab_to_oklch(x64),
                oklch_bound(x64),
            ),
            _ => (
                "oklch_to_oklab",
                space::oklch_to_oklab(x64),
                polar_bound(x64),
            ),
        };
        let g64 = wide(*g);
        assert!(
            (0..3).all(|i| (g64[i] - want[i]).abs() <= bound[i]),
            "the WGSL {name}({x:?}) is {g:?}; the Rust's is {want:?}, beyond the bound {bound:?}"
        );
    }
}

#[test]
fn oklab_transcription_gpu_agrees() {
    check_gpu_agrees(AS_IS);
}

negative_control!(
    oklab_transcription_gpu_agrees,
    "the WGSL's M₂ with an entry's sign flipped must miss the Rust",
    expected = "the WGSL linear_to_oklab",
    check_gpu_agrees(Text {
        from: "0.7936177850 * q.y - 0.0040720468 * q.z",
        to: "0.7936177850 * q.y + 0.0040720468 * q.z",
    })
);

/// The round trip on the GPU across the lattice, `text` applied, within `tol` on every channel: the encoded chain,
/// `oklab_to_srgb(srgb_to_oklab(c))`, and linear sRGB ↔ OKLab from the decoded colour. Prints the largest of each.
fn check_gpu_round_trip(text: Text, tol: f64) {
    let mut cases = Vec::new();
    for code in lattice() {
        let c = code.map(|x| f32::from(x) / 255.0);
        cases.extend([(ROUND_TRIP_SRGB, c), (ROUND_TRIP_LINEAR, c)]);
    }
    let got = run(text, &cases);
    let mut worst = [(0.0, [0.0f32; 3]); 2];
    for ((op, c), g) in cases.iter().zip(&got) {
        let e = g.iter().map(|d| f64::from(d.abs())).fold(0.0, f64::max);
        let (what, k) = if *op == ROUND_TRIP_SRGB {
            ("encoded", 0)
        } else {
            ("linear", 1)
        };
        if e > worst[k].0 {
            worst[k] = (e, *c);
        }
        assert!(
            e <= tol,
            "the GPU's {what} round trip at sRGB {c:?} is off by {e:e}, beyond the tolerance {tol:e}"
        );
    }
    println!(
        "GPU round trip over {} colours: encoded max {:.3e} at sRGB {:?}; linear max {:.3e} at sRGB {:?}",
        cases.len() / 2,
        worst[0].0,
        worst[0].1,
        worst[1].0,
        worst[1].1
    );
}

#[test]
fn oklab_transcription_gpu_round_trip() {
    check_gpu_round_trip(AS_IS, tolerance());
}

negative_control!(
    oklab_transcription_gpu_round_trip,
    "a cube root taken as the 1/3.1 power must break the GPU's round trip",
    expected = "beyond the tolerance",
    check_gpu_round_trip(
        Text {
            from: "vec3<f32>(1.0 / 3.0)",
            to: "vec3<f32>(1.0 / 3.1)",
        },
        tolerance()
    )
);

mod oklab_terms {
    use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};
    use std::path::Path;

    use ledger::gen::prelude;
    use render::colour::space::{self, Coefficients, Mat3, OKLAB};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── Ottosson's values, transcribed by qa from the pinned revision ───────────────────────────────────────────────

    /// `linear_srgb_to_oklab`'s `l`, `m`, `s` rows: linear sRGB → LMS.
    const O_M1: Mat3 = [
        [0.4122214708, 0.5363325363, 0.0514459929],
        [0.2119034982, 0.6806995451, 0.1073969566],
        [0.0883024619, 0.2817188376, 0.6299787005],
    ];

    /// `linear_srgb_to_oklab`'s return rows: `lms^{1/3}` → OKLab.
    const O_M2: Mat3 = [
        [0.2104542553, 0.7936177850, -0.0040720468],
        [1.9779984951, -2.4285922050, 0.4505937099],
        [0.0259040371, 0.7827717662, -0.8086757660],
    ];

    /// `oklab_to_linear_srgb`'s `l_`, `m_`, `s_` rows: OKLab → `lms'`, `L`'s coefficient 1.
    const O_M2_INV: Mat3 = [
        [1.0, 0.3963377774, 0.2158037573],
        [1.0, -0.1055613458, -0.0638541728],
        [1.0, -0.0894841775, -1.2914855480],
    ];

    /// `oklab_to_linear_srgb`'s return rows: LMS → linear sRGB.
    const O_M1_INV: Mat3 = [
        [4.0767416621, -3.3077115913, 0.2309699292],
        [-1.2684380046, 2.6097574011, -0.3413193965],
        [-0.0041960863, -0.7034186147, 1.7076147010],
    ];

    /// The XYZ → LMS matrix of "Converting from XYZ to Oklab" (its `M₁`), used only to place the table's XYZ inputs in
    /// linear sRGB.
    const O_XYZ_TO_LMS: Mat3 = [
        [0.8189330101, 0.3618667424, -0.1288597137],
        [0.0329845436, 0.9293118715, 0.0361456387],
        [0.0482003018, 0.2643662691, 0.6338517070],
    ];

    /// "Table of example XYZ and Oklab pairs": XYZ, then (L, a, b), rounded by its author to three decimals.
    const O_TABLE: [([f64; 3], [f64; 3]); 4] = [
        ([0.950, 1.000, 1.089], [1.000, 0.000, 0.000]),
        ([1.000, 0.000, 0.000], [0.450, 1.236, -0.019]),
        ([0.000, 1.000, 0.000], [0.922, -0.671, 0.263]),
        ([0.000, 0.000, 1.000], [0.153, -1.415, -0.449]),
    ];

    /// Half a unit of the table's third decimal: the most a value rounded to three decimals can differ from the exact one.
    const TABLE_HALF_UNIT: f64 = 0.0005;

    /// Ottosson's 33 written coefficients in the order his listing gives them: `M₁`, `M₂`, the six closed inverse
    /// coefficients (not `L`'s 1), `M₁⁻¹`, each signed, ten decimals.
    fn ottosson_sequence() -> Vec<String> {
        let mut out = Vec::new();
        let mut push = |m: &Mat3, skip_first_column: bool| {
            for row in m {
                for (j, x) in row.iter().enumerate() {
                    if !(skip_first_column && j == 0) {
                        out.push(format!("{x:.10}"));
                    }
                }
            }
        };
        push(&O_M1, false);
        push(&O_M2, false);
        push(&O_M2_INV, true);
        push(&O_M1_INV, false);
        out
    }

    fn root() -> &'static Path {
        Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
    }

    fn read(rel: &str) -> String {
        let path = root().join(rel);
        std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }

    fn mul(m: &Mat3, v: [f64; 3]) -> [f64; 3] {
        m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2])
    }

    fn max_abs_diff(a: [f64; 3], b: [f64; 3]) -> f64 {
        (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max)
    }

    /// the requirement's round-trip tolerance, read from the gate's configuration, with its requirement checked.
    fn tolerance() -> f64 {
        let config = validation::gate::config(root(), "oklab-roundtrip")
            .expect("the oklab-roundtrip gate config");
        assert_eq!(
            config.threshold.requirement, "REQ-COL-049",
            "the round-trip tolerance must be the requirement's"
        );
        config.threshold.value
    }

    // ── 1. The coefficients, string for string ─────────────────────────────────────────────────

    /// Every ten-decimal number in `text`, in order, signed: a `-` or `−` before it, spaces allowed between (a matrix
    /// entry's sign, or the operator of a closed form `L − 0.1055613458a`).
    fn ten_decimal_numbers(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        let mut i = 0;
        while i < chars.len() {
            let starts = chars[i].is_ascii_digit()
                && (i == 0 || !(chars[i - 1].is_ascii_digit() || chars[i - 1] == '.'));
            if !starts {
                i += 1;
                continue;
            }
            let mut j = i;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            let mut k = j;
            if k < chars.len() && chars[k] == '.' {
                k += 1;
                while k < chars.len() && chars[k].is_ascii_digit() {
                    k += 1;
                }
            }
            if k - j == 11 {
                let mut b = i;
                while b > 0 && chars[b - 1] == ' ' {
                    b -= 1;
                }
                let negative = b > 0 && (chars[b - 1] == '-' || chars[b - 1] == '−');
                let digits: String = chars[i..k].iter().collect();
                out.push(if negative {
                    format!("-{digits}")
                } else {
                    digits
                });
            }
            i = k.max(i + 1);
        }
        out
    }

    /// `text`'s ten-decimal numbers are Ottosson's 33, in his order, sign and digit.
    fn check_sequence(what: &str, text: &str) {
        let got = ten_decimal_numbers(text);
        let want = ottosson_sequence();
        assert!(
            got == want,
            "{what}: its coefficients differ from Ottosson's\n got  {got:?}\n want {want:?}"
        );
    }

    /// The text of dd_colouring §3.1, up to §3.2.
    fn section_3_1(doc: &str) -> String {
        let start = doc
            .find("### 3.1 Colour spaces")
            .expect("dd_colouring §3.1");
        let end = doc[start..].find("### 3.2").expect("dd_colouring §3.2") + start;
        doc[start..end].to_owned()
    }

    /// The body of the WGSL function `name`, from its `fn` line to the first line that is `}`.
    fn wgsl_fn(source: &str, name: &str) -> String {
        let start = source
            .find(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("no WGSL fn {name}"));
        let end = source[start..].find("\n}").expect("the fn's end") + start;
        source[start..end].to_owned()
    }

    /// The WGSL's coefficients: `linear_to_oklab`'s (M₁, M₂) then the prelude's `oklab_to_linear`'s (closed, M₁⁻¹).
    fn wgsl_text(colour_space: &str, prelude: &str) -> String {
        format!(
            "{}\n{}",
            wgsl_fn(colour_space, "linear_to_oklab"),
            wgsl_fn(prelude, "oklab_to_linear")
        )
    }

    /// `k`'s four matrices are Ottosson's, entry for entry.
    fn check_rust_coefficients(k: &Coefficients) {
        for (name, got, want) in [
            ("M₁", k.m1, O_M1),
            ("M₂", k.m2, O_M2),
            ("M₂⁻¹", k.m2_inv, O_M2_INV),
            ("M₁⁻¹", k.m1_inv, O_M1_INV),
        ] {
            assert!(
                got == want,
                "Rust {name} {got:?} is not Ottosson's {want:?}"
            );
        }
    }

    #[test]
    fn rust_coefficients() {
        assert_eq!(
            ottosson_sequence().len(),
            33,
            "qa's transcription has 33 written coefficients"
        );
        check_rust_coefficients(&OKLAB);
    }

    negative_control!(
        rust_coefficients,
        "a one-digit slip in the Rust M₁ must fail",
        expected = "is not Ottosson's",
        check_rust_coefficients(&Coefficients {
            m1: [
                [0.4122214708, 0.5363325363, 0.0514459929],
                [0.2119034982, 0.6806995451, 0.1073969566],
                [0.0883024619, 0.2817188376, 0.6299787006],
            ],
            ..OKLAB
        })
    );

    fn doc_section() -> String {
        section_3_1(&read("docs/design/principia_dd_colouring.md"))
    }

    #[test]
    fn doc_coefficients() {
        check_sequence("dd_colouring §3.1", &doc_section());
    }

    negative_control!(
        doc_coefficients,
        "dd_colouring with one sign of M₁⁻¹ dropped must fail",
        expected = "its coefficients differ from Ottosson's",
        check_sequence(
            "dd_colouring §3.1, a sign dropped",
            &doc_section().replacen("−0.7034186147", " 0.7034186147", 1)
        )
    );

    fn wgsl_sources(colour_space_from: &str, colour_space_to: &str) -> String {
        let colour_space = read("crates/render/shaders/wgsl/lib/colour_space.wgsl");
        if !colour_space_from.is_empty() {
            assert!(
                colour_space.contains(colour_space_from),
                "`{colour_space_from}` is not in colour_space.wgsl"
            );
        }
        wgsl_text(
            &colour_space.replace(colour_space_from, colour_space_to),
            &read(prelude::PATH),
        )
    }

    #[test]
    fn wgsl_coefficients() {
        check_sequence("the WGSL", &wgsl_sources("", ""));
    }

    negative_control!(
        wgsl_coefficients,
        "a tenth-decimal slip in the WGSL's M₂ must fail the comparison",
        expected = "its coefficients differ from Ottosson's",
        check_sequence("the WGSL", &wgsl_sources("0.7827717662", "0.7827717663"))
    );

    // ── 2. The transforms against a reference written from Ottosson's listing (PIT-3) ─────────────────

    /// Ottosson's `linear_srgb_to_oklab`, in f64.
    fn ref_forward(rgb: [f64; 3]) -> [f64; 3] {
        mul(&O_M2, mul(&O_M1, rgb).map(f64::cbrt))
    }

    /// Ottosson's `oklab_to_linear_srgb`, in f64.
    fn ref_inverse(lab: [f64; 3]) -> [f64; 3] {
        mul(&O_M1_INV, mul(&O_M2_INV, lab).map(|x| x * x * x))
    }

    /// The linear-sRGB lattice `{0, 1/15, …, 1}³`.
    fn rgb_lattice() -> Vec<[f64; 3]> {
        let v: Vec<f64> = (0..=15).map(|i| f64::from(i) / 15.0).collect();
        let mut out = Vec::new();
        for &r in &v {
            for &g in &v {
                for &b in &v {
                    out.push([r, g, b]);
                }
            }
        }
        out
    }

    /// The f64 agreement bound with the reference: `4096·ε ≈ 9.1e-13`. Both sides run the same operations in f64 on
    /// values below 8 in magnitude (M₁⁻¹'s largest absolute row sum is 7.6), so any reordering differs by a few ulps of 8,
    /// ~1e-14; a one-unit slip in a coefficient's tenth decimal moves some output on the lattice by more than 2.6e-11
    /// (shown for each of the 36 below), thirty times this bound.
    const F64_BOUND: f64 = 4096.0 * f64::EPSILON;

    /// The largest difference between `forward` and the reference over the lattice, and `inverse`'s over the lattice's
    /// OKLab images.
    fn deviation(
        forward: &dyn Fn([f64; 3]) -> [f64; 3],
        inverse: &dyn Fn([f64; 3]) -> [f64; 3],
    ) -> (f64, f64) {
        let mut f = 0.0f64;
        let mut i = 0.0f64;
        for rgb in rgb_lattice() {
            f = f.max(max_abs_diff(forward(rgb), ref_forward(rgb)));
            let lab = ref_forward(rgb);
            i = i.max(max_abs_diff(inverse(lab), ref_inverse(lab)));
        }
        (f, i)
    }

    fn check_against_reference(k: &Coefficients) {
        let (f, i) = deviation(&|x| space::linear_to_oklab_with(k, x), &|x| {
            space::oklab_to_linear_with(k, x)
        });
        assert!(
            f <= F64_BOUND && i <= F64_BOUND,
            "the f64 transforms differ from Ottosson's listing: forward by {f:e}, inverse by {i:e} (bound {F64_BOUND:e})"
        );
    }

    #[test]
    fn f64_matches_ottossons_listing() {
        check_against_reference(&OKLAB);
        // The public maps are the same transforms through OKLAB.
        let (f, i) = deviation(
            &space::linear_to_oklab::<f64>,
            &space::oklab_to_linear::<f64>,
        );
        assert!(
            f <= F64_BOUND && i <= F64_BOUND,
            "linear_to_oklab / oklab_to_linear: {f:e}, {i:e}"
        );
        // PIT-3: the check can fire on a slip in the last written decimal of any of the 36 entries.
        for which in 0..4 {
            for r in 0..3 {
                for c in 0..3 {
                    for by in [1e-10, -1e-10] {
                        let mut k = OKLAB;
                        let m = match which {
                            0 => &mut k.m1,
                            1 => &mut k.m2,
                            2 => &mut k.m2_inv,
                            _ => &mut k.m1_inv,
                        };
                        m[r][c] += by;
                        let (f, i) = deviation(&|x| space::linear_to_oklab_with(&k, x), &|x| {
                            space::oklab_to_linear_with(&k, x)
                        });
                        assert!(
                            f.max(i) > 10.0 * F64_BOUND,
                            "a slip of {by:e} in matrix {which} [{r}][{c}] moves the output by only {:e}",
                            f.max(i)
                        );
                    }
                }
            }
        }
    }

    negative_control!(
        f64_matches_ottossons_listing,
        "a tenth-decimal slip in M₁⁻¹ must fail",
        expected = "differ from Ottosson's listing",
        check_against_reference(&Coefficients {
            m1_inv: [
                [4.0767416621, -3.3077115913, 0.2309699292],
                [-1.2684380046, 2.6097574011, -0.3413193965],
                [-0.0041960863, -0.7034186148, 1.7076147010],
            ],
            ..OKLAB
        })
    );

    // ── 3. Ottosson's published example pairs, white and black (dd_colouring §5 unit test 1) ───────────────────────

    /// The table's XYZ in linear sRGB: `M₁⁻¹ · (XYZ → LMS)`, both Ottosson's.
    fn table_rgb(xyz: [f64; 3]) -> [f64; 3] {
        mul(&O_M1_INV, mul(&O_XYZ_TO_LMS, xyz))
    }

    /// `to_lab` gives each of Ottosson's example pairs to the table's three decimals.
    fn check_table(what: &str, to_lab: &dyn Fn([f64; 3]) -> [f64; 3]) {
        for (xyz, want) in O_TABLE {
            let got = to_lab(table_rgb(xyz));
            let d = max_abs_diff(got, want);
            assert!(
                d <= TABLE_HALF_UNIT,
                "{what}: XYZ {xyz:?} gives {got:?}, not Ottosson's {want:?} to three decimals (off by {d:e})"
            );
        }
    }

    /// White and black: sRGB white → (1, 0, 0) to the table's three decimals (its white, D65, is (1.000, 0.000, 0.000))
    /// and back; black → (0, 0, 0) exactly, both ways.
    fn check_white_black(
        what: &str,
        to_lab: &dyn Fn([f64; 3]) -> [f64; 3],
        to_rgb: &dyn Fn([f64; 3]) -> [f64; 3],
    ) {
        let w = to_lab([1.0; 3]);
        assert!(
            max_abs_diff(w, [1.0, 0.0, 0.0]) <= TABLE_HALF_UNIT,
            "{what}: white → {w:?}, not (1, 0, 0)"
        );
        let back = to_rgb([1.0, 0.0, 0.0]);
        assert!(
            max_abs_diff(back, [1.0; 3]) <= TABLE_HALF_UNIT,
            "{what}: (1, 0, 0) → {back:?}, not white"
        );
        assert!(
            to_lab([0.0; 3]) == [0.0; 3],
            "{what}: black → {:?}, not (0, 0, 0)",
            to_lab([0.0; 3])
        );
        assert!(
            to_rgb([0.0; 3]) == [0.0; 3],
            "{what}: (0, 0, 0) → {:?}, not black",
            to_rgb([0.0; 3])
        );
    }

    fn f32_map(f: fn([f32; 3]) -> [f32; 3]) -> impl Fn([f64; 3]) -> [f64; 3] {
        move |x| f(x.map(|v| v as f32)).map(f64::from)
    }

    #[test]
    fn published_pairs_white_black() {
        check_table("f64", &space::linear_to_oklab::<f64>);
        check_table("f32", &f32_map(space::linear_to_oklab::<f32>));
        check_white_black(
            "f64",
            &space::linear_to_oklab::<f64>,
            &space::oklab_to_linear::<f64>,
        );
        check_white_black(
            "f32",
            &f32_map(space::linear_to_oklab::<f32>),
            &f32_map(space::oklab_to_linear::<f32>),
        );
        // Encoded white is linear white: the sRGB transfer's 1 is 1.
        let w = space::srgb_to_oklab([1.0f64; 3]);
        assert!(
            max_abs_diff(w, [1.0, 0.0, 0.0]) <= TABLE_HALF_UNIT,
            "encoded white → {w:?}"
        );
    }

    negative_control!(
        published_pairs_white_black,
        "a second-decimal slip in M₂'s a row must miss Ottosson's table",
        expected = "not Ottosson's",
        check_table("slipped", &|x| space::linear_to_oklab_with(
            &Coefficients {
                m2: [
                    [0.2104542553, 0.7936177850, -0.0040720468],
                    [1.9879984951, -2.4285922050, 0.4505937099],
                    [0.0259040371, 0.7827717662, -0.8086757660],
                ],
                ..OKLAB
            },
            x
        ))
    );

    // ── 4. The sRGB transfer (dd_colouring §3.1) ───────────────────────────────────────────────────────────────────

    /// `decode` is §3.1's: `c/12.92` at and below 0.04045, `((c+0.055)/1.055)^2.4` above; `encode` its inverse, `12.92c`
    /// at and below 0.0031308. At each threshold the two branches differ (by 2.3e-9 and 2.9e-8), so which one the
    /// threshold value takes is seen exactly.
    fn check_transfer(decode: fn(f64) -> f64, encode: fn(f64) -> f64) {
        let lin = |c: f64| c / 12.92;
        let pow = |c: f64| ((c + 0.055) / 1.055).powf(2.4);
        let enc_lin = |c: f64| 12.92 * c;
        let enc_pow = |c: f64| 1.055 * c.powf(1.0 / 2.4) - 0.055;
        let close =
            |a: f64, b: f64| (a - b).abs() <= 8.0 * f64::EPSILON * b.abs().max(f64::MIN_POSITIVE);
        for c in [0.0, 0.01, 0.04045] {
            assert!(
                decode(c) == lin(c),
                "decode({c}) = {}, not c/12.92 = {}",
                decode(c),
                lin(c)
            );
        }
        for c in [0.04045 + 1e-12, 0.5, 0.9, 1.0] {
            assert!(
                close(decode(c), pow(c)),
                "decode({c}) = {}, not the power segment's {}",
                decode(c),
                pow(c)
            );
        }
        for c in [0.0, 0.001, 0.0031308] {
            assert!(
                encode(c) == enc_lin(c),
                "encode({c}) = {}, not 12.92c = {}",
                encode(c),
                enc_lin(c)
            );
        }
        for c in [0.0031308 + 1e-12, 0.2, 0.7, 1.0] {
            assert!(
                close(encode(c), enc_pow(c)),
                "encode({c}) = {}, not the power segment's {}",
                encode(c),
                enc_pow(c)
            );
        }
        assert!(
            close(decode(1.0), 1.0) && close(encode(1.0), 1.0),
            "the transfer does not fix 1"
        );
        for code in 0..=255u8 {
            let c = f64::from(code) / 255.0;
            let back = encode(decode(c));
            assert!(
                (back - c).abs() <= 64.0 * f64::EPSILON,
                "code {code}: the transfer's round trip gives {back}"
            );
        }
    }

    #[test]
    fn srgb_transfer() {
        check_transfer(space::srgb_to_linear::<f64>, space::linear_to_srgb::<f64>);
        // f32: the threshold value itself is on the linear segment.
        assert!(
            space::srgb_to_linear(0.04045f32) == 0.04045f32 / 12.92f32,
            "f32 decode at 0.04045"
        );
        assert!(
            space::linear_to_srgb(0.0031308f32) == 12.92f32 * 0.0031308f32,
            "f32 encode at 0.0031308"
        );
    }

    negative_control!(
        srgb_transfer,
        "a decode whose threshold is strict must fail at 0.04045",
        expected = "not c/12.92",
        check_transfer(
            |c| if c < 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            },
            space::linear_to_srgb::<f64>
        )
    );

    // ── 5. OKLCH (dd_colouring §3.1: C = √(a²+b²), h = atan2(b, a)) ────────────────────────────────────────────────

    fn check_oklch(to_lch: fn([f64; 3]) -> [f64; 3], to_lab: fn([f64; 3]) -> [f64; 3]) {
        let near = |a: f64, b: f64| (a - b).abs() <= 4.0 * f64::EPSILON * b.abs().max(1.0);
        for (lab, c, h) in [
            ([0.5, 3.0, 4.0], 5.0, 4f64.atan2(3.0)),
            ([0.7, -0.1, 0.0], 0.1, PI),
            ([0.7, 0.0, -0.2], 0.2, -FRAC_PI_2),
            ([0.3, 0.1, 0.1], 0.1 * 2f64.sqrt(), FRAC_PI_4),
            ([0.9, 0.0, 0.25], 0.25, FRAC_PI_2),
        ] {
            let got = to_lch(lab);
            assert!(
                got[0].to_bits() == lab[0].to_bits() && near(got[1], c) && near(got[2], h),
                "OKLCH of {lab:?} is {got:?}, not (L, {c}, {h})"
            );
            let back = to_lab([lab[0], c, h]);
            assert!(
                back[0].to_bits() == lab[0].to_bits()
                    && (0..3).all(|i| (back[i] - lab[i]).abs() <= 4.0 * f64::EPSILON),
                "OKLab of (L, {c}, {h}) is {back:?}, not {lab:?}"
            );
        }
        for rgb in rgb_lattice() {
            let lab = ref_forward(rgb);
            let lch = to_lch(lab);
            assert!(
                (-PI..=PI).contains(&lch[2]),
                "h {} of {lab:?} is outside [−π, π]",
                lch[2]
            );
            let back = to_lab(lch);
            assert!(
                max_abs_diff(back, lab) <= 16.0 * f64::EPSILON,
                "OKLCH round trip of {lab:?} gives {back:?}"
            );
        }
    }

    #[test]
    fn oklch() {
        check_oklch(space::oklab_to_oklch::<f64>, space::oklch_to_oklab::<f64>);
        let lch = space::oklab_to_oklch([0.5f32, 3.0, 4.0]);
        assert!(
            lch[1] == 5.0 && (lch[2] - 4f32.atan2(3.0)).abs() <= f32::EPSILON,
            "f32 OKLCH {lch:?}"
        );
    }

    negative_control!(
        oklch,
        "atan2 with its arguments swapped must fail",
        expected = "not (L,",
        check_oklch(
            |[l, a, b]| [l, (a * a + b * b).sqrt(), a.atan2(b)],
            space::oklch_to_oklab::<f64>
        )
    );

    // ── 6. The f32 round trip across the cube's edges and greys, within the requirement (dd_colouring §5 test 1) ───────

    /// Every 8-bit code on the sRGB cube's twelve edges, and its grey diagonal.
    fn edge_codes() -> Vec<[u8; 3]> {
        let mut out = Vec::new();
        for t in 0..=255u8 {
            for a in [0u8, 255] {
                for b in [0u8, 255] {
                    out.push([t, a, b]);
                    out.push([a, t, b]);
                    out.push([a, b, t]);
                }
            }
            out.push([t, t, t]);
        }
        out
    }

    /// The round trip `c → lin → OKLab → lin' → c'` in f32 through `k` on every edge code: the largest `|lin' − lin|` and
    /// the largest `|c' − c|`.
    fn round_trip_errors(k: &Coefficients) -> (f64, f64) {
        let mut el = 0.0f64;
        let mut es = 0.0f64;
        for code in edge_codes() {
            let c = code.map(|x| f32::from(x) / 255.0);
            let lin = c.map(space::srgb_to_linear::<f32>);
            let back = space::oklab_to_linear_with(k, space::linear_to_oklab_with(k, lin));
            let enc = back.map(space::linear_to_srgb::<f32>);
            for i in 0..3 {
                el = el.max((f64::from(back[i]) - f64::from(lin[i])).abs());
                es = es.max((f64::from(enc[i]) - f64::from(c[i])).abs());
            }
        }
        (el, es)
    }

    fn check_round_trip(k: &Coefficients, tol: f64) {
        let (el, es) = round_trip_errors(k);
        println!("CPU f32 round trip over the cube's edges and greys: linear {el:e}, encoded {es:e}, tolerance {tol:e}");
        assert!(
            el <= tol && es <= tol,
            "the f32 round trip exceeds the requirement's {tol:e}: linear {el:e}, encoded {es:e}"
        );
    }

    #[test]
    fn round_trip_edges_cpu() {
        check_round_trip(&OKLAB, tolerance());
        // The public encoded chain is the same round trip.
        let tol = tolerance();
        for code in edge_codes() {
            let c = code.map(|x| f32::from(x) / 255.0);
            let back = space::oklab_to_srgb(space::srgb_to_oklab(c));
            let d = (0..3)
                .map(|i| (back[i] - c[i]).abs())
                .fold(0.0f32, f32::max);
            assert!(
                f64::from(d) <= tol,
                "srgb_to_oklab / oklab_to_srgb at {code:?}: {d:e}"
            );
        }
    }

    negative_control!(
        round_trip_edges_cpu,
        "M₁[0][0] wrong in its fourth decimal must break the round trip",
        expected = "exceeds the requirement",
        check_round_trip(
            &Coefficients {
                m1: [
                    [0.4123214708, 0.5363325363, 0.0514459929],
                    [0.2119034982, 0.6806995451, 0.1073969566],
                    [0.0883024619, 0.2817188376, 0.6299787005],
                ],
                ..OKLAB
            },
            tolerance()
        )
    );

    // ── 7. The WGSL on the GPU: the published pairs, white, black and the round trip ──────────────────

    const ENTRY: &str = r"
    @group(2) @binding(0) var<storage, read> cases: array<vec4<u32>>;

    const QA_WIDTH: u32 = 256u;

    @fragment
    fn qa_colour(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
        let i = min(u32(pos.y) * QA_WIDTH + u32(pos.x), arrayLength(&cases) - 1u);
        let c = cases[i];
        let x = bitcast<vec3<f32>>(c.yzw);
        var r = vec3<f32>(0.0);
        switch c.x {
            case 1u: { r = linear_to_oklab(x); }
            case 2u: { r = oklab_to_linear(x); }
            case 3u: {
                let lin = srgb_to_linear(x);
                r = oklab_to_linear(linear_to_oklab(lin)) - lin;
            }
            case 4u: { r = oklab_to_srgb(srgb_to_oklab(x)) - x; }
            default: {}
        }
        return vec4<u32>(bitcast<vec3<u32>>(r), 0u);
    }
    ";

    const QA_WIDTH: usize = 256;

    /// Each `(op, x)` through the checked-in prelude and `colour_space.wgsl`, with `(from, to)` replaced in the latter.
    fn gpu(cases: &[(u32, [f32; 3])], replace: (&str, &str)) -> Vec<[f64; 3]> {
        let gpu = GpuHarness::new().expect("a GPU device");
        let colour_space = read("crates/render/shaders/wgsl/lib/colour_space.wgsl");
        let colour_space = if replace.0.is_empty() {
            colour_space
        } else {
            assert!(
                colour_space.contains(replace.0),
                "`{}` is not in colour_space.wgsl",
                replace.0
            );
            colour_space.replace(replace.0, replace.1)
        };
        let module = format!("{}\n{colour_space}\n{ENTRY}", read(prelude::PATH));
        let words: Vec<u32> = cases
            .iter()
            .flat_map(|(op, x)| [*op, x[0].to_bits(), x[1].to_bits(), x[2].to_bits()])
            .collect();
        let rows = cases.len().div_ceil(QA_WIDTH);
        let kernel = gpu
            .fragment(
                &module,
                "qa_colour",
                &[&[], &[], &[BindingKind::Storage]],
                QA_WIDTH as u32,
                rows as u32,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        let pixels = kernel
            .draw(&[&[], &[], &[&words]])
            .unwrap_or_else(|e| panic!("{e}"));
        pixels[..cases.len()]
            .iter()
            .map(|p| [p[0], p[1], p[2]].map(|w| f64::from(f32::from_bits(w))))
            .collect()
    }

    fn check_gpu(replace: (&str, &str)) {
        let tol = tolerance();
        let mut cases: Vec<(u32, [f32; 3])> = O_TABLE
            .iter()
            .map(|(xyz, _)| (1, table_rgb(*xyz).map(|v| v as f32)))
            .collect();
        cases.extend([
            (1, [1.0; 3]),
            (2, [1.0, 0.0, 0.0]),
            (1, [0.0; 3]),
            (2, [0.0; 3]),
        ]);
        let fixed = cases.len();
        for code in edge_codes() {
            let c = code.map(|x| f32::from(x) / 255.0);
            cases.push((3, c));
            cases.push((4, c));
        }
        let out = gpu(&cases, replace);
        let (mut el, mut es) = (0.0f64, 0.0f64);
        for (j, r) in out[fixed..].iter().enumerate() {
            let e = r.iter().fold(0.0f64, |m, v| m.max(v.abs()));
            if j % 2 == 0 {
                el = el.max(e);
            } else {
                es = es.max(e);
            }
        }
        println!("GPU f32 round trip over the cube's edges and greys: linear {el:e}, encoded {es:e}, tolerance {tol:e}");
        assert!(
            el <= tol && es <= tol,
            "GPU: the round trip exceeds the requirement's {tol:e}: linear {el:e}, encoded {es:e}"
        );
        for (i, (_, want)) in O_TABLE.iter().enumerate() {
            let d = max_abs_diff(out[i], *want);
            assert!(
                d <= TABLE_HALF_UNIT,
                "GPU: table pair {i} gives {:?}, not {want:?} (off by {d:e})",
                out[i]
            );
        }
        let n = O_TABLE.len();
        assert!(
            max_abs_diff(out[n], [1.0, 0.0, 0.0]) <= TABLE_HALF_UNIT,
            "GPU: white → {:?}",
            out[n]
        );
        assert!(
            max_abs_diff(out[n + 1], [1.0; 3]) <= TABLE_HALF_UNIT,
            "GPU: (1, 0, 0) → {:?}",
            out[n + 1]
        );
        assert!(
            out[n + 2] == [0.0; 3] && out[n + 3] == [0.0; 3],
            "GPU: black → {:?}, {:?}",
            out[n + 2],
            out[n + 3]
        );
    }

    #[test]
    fn wgsl_on_gpu() {
        check_gpu(("", ""));
    }

    negative_control!(
        wgsl_on_gpu,
        "the WGSL's M₁[0][0] wrong in its fourth decimal must break the GPU round trip",
        expected = "GPU: the round trip exceeds",
        check_gpu(("0.4122214708", "0.4123214708"))
    );
}

// ── stain_lib.wgsl's lightness and OKLCH maps ────────────────────────────────────────────────────────────────────

mod stain_lib_colour {
    use crate::compaction_ramps::stain_lib::eval;
    #[cfg(feature = "controls")]
    use crate::compaction_ramps::stain_lib::mutated;
    use render::colour::stain_lib::{self as twin, WGSL as LIB};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    const BODY: &str = r"
    let c = v3(i, 1u);
    switch u32(arg(i, 0u)) {
        case 0u: { out = vec4<f32>(lightness(c), 0.0, 0.0, 0.0); }
        case 1u: { out = vec4<f32>(with_lightness(c, arg(i, 4u)), 0.0); }
        default: { out = vec4<f32>(oklch_to_srgb(c.x, c.y, c.z), 0.0); }
    }
";

    fn colours() -> Vec<[f32; 3]> {
        let mut v = Vec::new();
        for r in [0.3f32, 0.5, 0.7] {
            for g in [0.35f32, 0.55, 0.65] {
                for b in [0.3f32, 0.5, 0.75] {
                    v.push([r, g, b]);
                }
            }
        }
        v
    }

    /// Pass criterion, written before the run: on the GPU, `lightness`, `with_lightness` and `oklch_to_srgb` are each
    /// within 2e-4 of their f64 twin (the f32 sRGB transfer and the cube and cube root of OKLab); `with_lightness`
    /// at the colour's own lightness gives the colour back within 4e-4; and a colour set to a lightness 0.03 away,
    /// well inside the gamut, has that lightness within 2e-4.
    fn check(lib: &str) {
        let hues = [-7.0f32, -3.0, -0.5, 0.0, 1.0, 3.1, 4.5, 6.2, 9.0, 13.0];
        let mut cases = Vec::new();
        for c in colours() {
            cases.push(vec![0.0, c[0], c[1], c[2], 0.0]);
            let own = twin::lightness(c.map(f64::from)) as f32;
            cases.push(vec![1.0, c[0], c[1], c[2], own]);
            cases.push(vec![1.0, c[0], c[1], c[2], own + 0.03]);
        }
        for h in hues {
            for (l, ch) in [(0.4f32, 0.05f32), (0.6, 0.1), (0.75, 0.08)] {
                cases.push(vec![2.0, l, ch, h, 0.0]);
            }
        }
        let got = eval(&GpuHarness::new().expect("a GPU device"), lib, BODY, &cases);
        for (c, g) in cases.iter().zip(&got) {
            let col = [c[1], c[2], c[3]].map(f64::from);
            let (want, n): (Vec<f64>, usize) = match c[0] as u32 {
                0 => (vec![twin::lightness(col)], 1),
                1 => (twin::with_lightness(col, f64::from(c[4])).to_vec(), 3),
                _ => (twin::oklch_to_srgb(col[0], col[1], col[2]).to_vec(), 3),
            };
            let name = ["lightness", "with_lightness", "oklch_to_srgb"][c[0] as usize];
            for k in 0..n {
                assert!(
                    (f64::from(g[k]) - want[k]).abs() <= 2e-4,
                    "{name} of {:?}: the GPU's {:?} is not the twin's {want:?}",
                    &c[1..],
                    &g[..n]
                );
            }
            if c[0] == 1.0 {
                let out = [g[0], g[1], g[2]].map(f64::from);
                let target = f64::from(c[4]);
                let own = twin::lightness(col);
                if (target - own).abs() < 1e-6 {
                    for k in 0..3 {
                        assert!(
                            (out[k] - col[k]).abs() <= 4e-4,
                            "with_lightness at its own lightness: {out:?} is not the colour {col:?}"
                        );
                    }
                } else {
                    assert!(
                        (twin::lightness(out) - target).abs() <= 2e-4,
                        "with_lightness of {col:?} to {target}: the colour {out:?} has lightness {}",
                        twin::lightness(out)
                    );
                }
            }
        }
    }

    #[test]
    fn stain_lightness_and_oklch_maps_match_the_twins() {
        check(LIB);
    }

    negative_control!(
        stain_lightness_and_oklch_maps_match_the_twins,
        "a lightness edit that also scales the chroma is not the twin's",
        expected = "with_lightness of",
        check(&mutated(
            LIB,
            "oklab_to_linear(vec3<f32>(l, lab.y, lab.z))",
            "oklab_to_linear(vec3<f32>(l, lab.y * 1.1, lab.z))"
        ))
    );

    mod hue {
        use super::*;

        negative_control!(
            stain_lightness_and_oklch_maps_match_the_twins,
            "an OKLCH hue read in the wrong unit is not the twin's",
            expected = "oklch_to_srgb of",
            check(&mutated(LIB, "h / 6.2831855", "h / 6.0"))
        );
    }
}
