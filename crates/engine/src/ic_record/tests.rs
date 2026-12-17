//! The IC record, `principia.ic/1` (ic_save §3.1, §3.2): written, opened, re-saved and judged.
//!
//! Pass criteria, fixed before the first run:
//! - **Re-save** (`ic_record_resave_bytes`): save, open and re-save give byte-identical text, the re-save keeping the
//!   opened record's `made`. Control: a re-save stamped with a new `made`.
//! - **Bitwise** (`ic_record_as_built_bitwise`): over 10⁴ random ICs, a tenth of them with −0 components, the reopened
//!   `as_built` is the entered IC bit for bit. Control: a lossy number format (12 significant digits).
//! - **`v` is the primary** (`ic_record_v_primary`): the same 10⁴, `v` reopened bit for bit, never re-derived from `p`.
//!   Control: `v` read back as `(m·v)/m`, `p` stored as the primary.
//! - **−0 written `0`** (`ic_record_minus_zero_written`): no number token of the text is `-0`, and a −0 entered reopens
//!   as +0. Control: a −0 that survives (the record's `as_built` holding it, written by serde's own writer).
//! - **−0 at entry** (`ic_record_minus_zero_at_entry`): the IC in memory after entry holds the bits the record reopens
//!   to. Control: −0 normalised only on write.
//! - **Entry refuses non-finite** (`ic_record_entry_refuses_non_finite`): NaN, +∞ and −∞ at `v[1][0]` each refused
//!   naming `as_built.v[1][0]`; the IC given is unchanged. Control: an entry that only normalises −0, so a value is
//!   refused only on load.
//! - **`1e999` on load** (`ic_record_overflow_token`): a record whose `v[1][0]` is the token `1e999` is corrupt, naming
//!   `as_built.v[1][0]`; one holding a bare `NaN` is corrupt as not parsing. Control: the token `1e300`, finite, which
//!   loads and is judged on its residual, never naming the field.
//! - **A missing field** (`ic_record_missing_field`): a record with `as_built.v` removed is corrupt, naming `v`. Control:
//!   a record with a missing field that loads (the field put back as a reader with defaults would).
//! - **A contradiction** (`ic_record_contradiction`): a stored `hemisphere` or `mirrored` other than the re-derived one
//!   is corrupt, naming the field. Control: a contradiction that loads (the record as written).
//! - **The residual** (`ic_record_residual`): `z[3]` moved by half the bound reopens recovered with that residual (to
//!   4 ulp of `z[3]`); moved by twice the bound, corrupt. Control: a residual within the bound read as corrupt (judged
//!   with a bound of 0).
//! - **Exactly 0 on the saving build** (`ic_record_residual_zero`): over the 10⁴, every residual is exactly 0.
//!   Control: a save that rounds `z` to 15 significant digits.
//! - **The branch cut** (`ic_record_branch_cut`): collinear on the x-axis, `ρ̃_x < 0`, `r₁_y = +0`, `r₂_y = −0`: entered,
//!   saved and reopened, residual exactly 0 and `C(as_built)`, the state `computeICState` starts from, bitwise the
//!   original's. Control: −0 normalised only on write (measured first: the −0 left in moves a bit of `C`'s output).
//! - **The hemisphere** (`ic_record_hemisphere`): over states whose computed `λ̃_y` lies within 10⁻³ of `+δ_λ` and of
//!   `−δ_λ` on both sides of each, and over collinear states with dyadic coordinates on a tilted line: `hemisphere = +1`
//!   exactly when `C`'s side test on the reflected state reads `λ̃_y < 0`, and −1 or 0 exactly when the state's own reads
//!   `λ̃_y < 0` or `λ̃_y = 0`. Control: `hemisphere` taken from the rounded `λ̃_y` past the deadband `δ_λ`.
//! - **Physics only** (`ic_record_physics_only`): the `beta` link's entry hash changed opens physics only, naming
//!   `beta` and its link, `as_built` loaded bitwise. Control: a default link standing in (the hash left alone).

use crate::contract::sim_config::{SimConfig, Window};
use crate::first_slice::Quad;
use crate::ic_record::{
    self, enter, open, open_within, record, to_json, IcRecord, Opened, Outcome, Source,
    RESIDUAL_BOUND,
};
use crate::inspector::ic_edit::{PlainIc, SplitMix};
use crate::inspector::readouts::as_built;
use crate::precision::built_ic;
use kernel::canon::{canonicalise, reflect};
use kernel::chart::Latent;
use kernel::generated::constants::ChartConstants;
use validation::negative_control;

const MADE: &str = "2026-12-17T07:00:00Z";
const N: usize = 10_000;

fn sim() -> SimConfig {
    let eight = |k: f32| core::array::from_fn(|i| k * (i as f32 - 3.5) / 8.0);
    Quad {
        chart: Latent {
            z0: eight(1.0),
            q1: eight(0.5),
            q2: eight(-0.25),
        },
        window: Window::SQUARE,
        size: [1, 1],
    }
    .sim_key()
}

/// The 10⁴ random ICs: every tenth with its zero-able components set to −0.
fn ics() -> Vec<PlainIc> {
    let mut rng = SplitMix(84);
    (0..N)
        .map(|i| {
            let mut ic = PlainIc::random(&mut rng);
            if i % 10 == 0 {
                ic.v[0][1] = -0.0;
                ic.v[2][0] = -0.0;
            }
            ic
        })
        .collect()
}

fn saved(ic: &PlainIc) -> IcRecord {
    record(ic, Source::Built, &sim(), "test", MADE).expect("a record")
}

fn bits(ic: &PlainIc) -> Vec<u64> {
    ic.m.iter()
        .chain(ic.r.iter().flatten())
        .chain(ic.v.iter().flatten())
        .map(|x| x.to_bits())
        .collect()
}

fn recovered(opened: &Opened) -> f64 {
    match opened.outcome {
        Outcome::Recovered { residual } => residual,
        ref other => panic!("not recovered: {other:?}"),
    }
}

fn corrupt_why(opened: &Opened) -> String {
    match &opened.outcome {
        Outcome::Corrupt { why } => why.clone(),
        other => panic!("not corrupt: {other:?}"),
    }
}

fn value_of(rec: &IcRecord) -> serde_json::Value {
    serde_json::from_str(&to_json(rec).unwrap()).unwrap()
}

// --- Re-save --------------------------------------------------------------------------------------------------------

fn check_resave(stamp: Option<&str>) {
    let ic = PlainIc::random(&mut SplitMix(7));
    let first = to_json(&saved(&ic)).unwrap();
    let opened = open(&first);
    recovered(&opened);
    let mut again = opened.record.expect("the record");
    if let Some(made) = stamp {
        again.made = made.to_owned();
    }
    assert_eq!(
        to_json(&again).unwrap(),
        first,
        "the re-save is not byte-identical"
    );
}

#[test]
fn ic_record_resave_bytes() {
    check_resave(None);
}

negative_control!(
    ic_record_resave_bytes,
    "a re-save stamped with a new made",
    expected = "the re-save is not byte-identical",
    check_resave(Some("2026-12-18T00:00:00Z"))
);

// --- Bitwise --------------------------------------------------------------------------------------------------------

/// 12 significant digits for every `as_built` number: a lossy format.
#[cfg(feature = "controls")]
fn lossy(text: &str) -> String {
    let mut v: serde_json::Value = serde_json::from_str(text).unwrap();
    fn round(v: &mut serde_json::Value) {
        match v {
            serde_json::Value::Number(n) => {
                let x: f64 = format!("{:.11e}", n.as_f64().unwrap()).parse().unwrap();
                *v = serde_json::json!(x);
            }
            serde_json::Value::Array(a) => a.iter_mut().for_each(round),
            serde_json::Value::Object(o) => o.values_mut().for_each(round),
            _ => {}
        }
    }
    round(&mut v["as_built"]);
    serde_json::to_string(&v).unwrap()
}

fn check_bitwise(write: fn(&str) -> String) {
    for ic in ics() {
        let entered = enter(&ic).unwrap();
        let text = write(&to_json(&saved(&ic)).unwrap());
        let opened = open(&text);
        assert!(
            opened.ic().is_some_and(|b| bits(&b) == bits(&entered)),
            "as_built is not bitwise: {:?}",
            opened.outcome
        );
    }
}

#[test]
fn ic_record_as_built_bitwise() {
    check_bitwise(|t| t.to_owned());
}

negative_control!(
    ic_record_as_built_bitwise,
    "a lossy number format",
    expected = "as_built is not bitwise",
    check_bitwise(lossy)
);

fn check_v_primary(p_primary: bool) {
    for ic in ics() {
        let entered = enter(&ic).unwrap();
        let rec = open(&to_json(&saved(&ic)).unwrap())
            .record
            .expect("a record");
        let v: Vec<u64> = (0..3)
            .flat_map(|k| {
                let a = rec.as_built;
                (0..2).map(move |c| {
                    if p_primary {
                        (a.m[k] * a.v[k][c]) / a.m[k]
                    } else {
                        a.v[k][c]
                    }
                    .to_bits()
                })
            })
            .collect();
        let want: Vec<u64> = entered.v.iter().flatten().map(|x| x.to_bits()).collect();
        assert_eq!(v, want, "v is not reopened bitwise");
    }
}

#[test]
fn ic_record_v_primary() {
    check_v_primary(false);
}

negative_control!(
    ic_record_v_primary,
    "p stored as the primary",
    expected = "v is not reopened bitwise",
    check_v_primary(true)
);

// --- −0 -------------------------------------------------------------------------------------------------------------

fn minus_zero_ic() -> PlainIc {
    PlainIc {
        m: [1.0, 2.0, 3.0],
        r: [[0.5, -0.0], [-0.5, 0.25], [-0.0, -0.75]],
        v: [[-0.0, 0.1], [0.2, -0.0], [-0.3, 0.4]],
    }
}

fn check_written(keep_minus_zero: bool) {
    let mut rec = saved(&minus_zero_ic());
    let text = if keep_minus_zero {
        rec.as_built = ic_record::AsBuilt::from(&minus_zero_ic());
        serde_json::to_string(&rec).unwrap()
    } else {
        to_json(&rec).unwrap()
    };
    let tokens = text
        .split(|c: char| !(c.is_ascii_digit() || "-+.eE".contains(c)))
        .filter(|t| !t.is_empty());
    for t in tokens {
        assert!(
            !(t.starts_with('-') && t.parse::<f64>() == Ok(0.0)),
            "a −0 survives in the text: {t}"
        );
    }
    let back = open(&text).ic().expect("an IC");
    assert!(back.r[0][1].to_bits() == 0 && back.v[0][0].to_bits() == 0);
}

#[test]
fn ic_record_minus_zero_written() {
    check_written(false);
}

negative_control!(
    ic_record_minus_zero_written,
    "a −0 that survives",
    expected = "a −0 survives in the text",
    check_written(true)
);

fn check_at_entry(entry: fn(&PlainIc) -> PlainIc) {
    let in_memory = entry(&minus_zero_ic());
    let back = open(&to_json(&saved(&in_memory)).unwrap())
        .ic()
        .expect("an IC");
    assert_eq!(
        bits(&in_memory),
        bits(&back),
        "the IC in memory is not the record's"
    );
}

#[test]
fn ic_record_minus_zero_at_entry() {
    check_at_entry(|ic| enter(ic).unwrap());
}

negative_control!(
    ic_record_minus_zero_at_entry,
    "−0 normalised only on write",
    expected = "the IC in memory is not the record's",
    check_at_entry(|ic| *ic)
);

// --- Non-finite -----------------------------------------------------------------------------------------------------

fn check_entry_refuses(entry: fn(&PlainIc) -> Result<PlainIc, ic_record::Refused>) {
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut ic = minus_zero_ic();
        ic.v[1][0] = bad;
        let before = ic;
        let refused = entry(&ic);
        assert!(
            refused
                .as_ref()
                .is_err_and(|r| r.field == "as_built.v[1][0]"),
            "{bad} is not refused at entry naming as_built.v[1][0]: {refused:?}"
        );
        assert_eq!(bits(&ic), bits(&before), "the IC changed");
    }
}

#[test]
fn ic_record_entry_refuses_non_finite() {
    check_entry_refuses(enter);
}

negative_control!(
    ic_record_entry_refuses_non_finite,
    "a value refused only on load and not at entry",
    expected = "is not refused at entry",
    check_entry_refuses(|ic| Ok(PlainIc {
        r: ic.r.map(|r| r.map(ic_record::plus_zero)),
        ..*ic
    }))
);

fn with_token(token: &str) -> String {
    let rec = saved(&PlainIc::random(&mut SplitMix(3)));
    let text = to_json(&rec).unwrap();
    let old = crate::contract::canonical::format_f64(rec.as_built.v[1][0]).unwrap();
    let at = text.find("\"v\":[").expect("as_built.v") + 5;
    let (head, tail) = text.split_at(at);
    let second = tail.find("],[").expect("the second row") + 3;
    let (mid, rest) = tail.split_at(second);
    assert!(rest.starts_with(&old));
    format!("{head}{mid}{token}{}", &rest[old.len()..])
}

fn check_overflow(token: &str) {
    let why = corrupt_why(&open(&with_token(token)));
    assert!(
        why.contains("as_built.v[1][0]"),
        "the field is not named: {why}"
    );
    let why = corrupt_why(&open(&with_token("NaN")));
    assert!(why.contains("does not parse"), "a bare NaN parsed: {why}");
}

#[test]
fn ic_record_overflow_token() {
    check_overflow("1e999");
}

negative_control!(
    ic_record_overflow_token,
    "a finite token in its place",
    expected = "the field is not named",
    check_overflow("1e300")
);

// --- Missing, contradicted ------------------------------------------------------------------------------------------

fn check_missing(put_back: bool) {
    let rec = saved(&PlainIc::random(&mut SplitMix(5)));
    let mut v = value_of(&rec);
    let removed = v["as_built"].as_object_mut().unwrap().remove("v").unwrap();
    if put_back {
        v["as_built"]["v"] = removed;
    }
    let why = corrupt_why(&open(&v.to_string()));
    assert!(why.contains("`v`"), "the missing field is not named: {why}");
}

#[test]
fn ic_record_missing_field() {
    check_missing(false);
}

negative_control!(
    ic_record_missing_field,
    "a record with a missing field that loads",
    expected = "not corrupt",
    check_missing(true)
);

fn check_contradiction(contradict: bool) {
    // A lower-hemisphere IC, so `mirrored` is true and `hemisphere` −1.
    let ic = PlainIc {
        m: [1.0, 1.0, 1.0],
        r: [[-0.5, 0.0], [0.5, 0.0], [0.1, -0.6]],
        v: [[0.0, 0.1], [0.0, -0.1], [0.05, 0.0]],
    };
    let rec = saved(&ic);
    assert_eq!(
        (rec.canonical.hemisphere, rec.canonical.mirrored),
        (-1, true)
    );
    for (field, wrong) in [
        ("hemisphere", serde_json::json!(1)),
        ("mirrored", serde_json::json!(false)),
    ] {
        let mut v = value_of(&rec);
        if contradict {
            v["canonical"][field] = wrong;
        }
        let why = corrupt_why(&open(&v.to_string()));
        assert!(
            why.contains(&format!("canonical.{field}")),
            "not named: {why}"
        );
    }
}

#[test]
fn ic_record_contradiction() {
    check_contradiction(true);
}

negative_control!(
    ic_record_contradiction,
    "a contradiction that loads",
    expected = "not corrupt",
    check_contradiction(false)
);

// --- The residual ---------------------------------------------------------------------------------------------------

fn check_residual(bound: f64) {
    let rec = saved(&PlainIc::random(&mut SplitMix(11)));
    let z3 = rec.canonical.z[3];
    let moved = |by: f64| {
        let mut r = rec.clone();
        r.canonical.z[3] += by;
        to_json(&r).unwrap()
    };
    let half = open_within(&moved(RESIDUAL_BOUND / 2.0), bound);
    let residual = recovered(&half);
    let ulp = f64::EPSILON * z3.abs().max(f64::MIN_POSITIVE);
    assert!(
        (residual - RESIDUAL_BOUND / 2.0).abs() <= 4.0 * ulp,
        "the residual shown is {residual:e}"
    );
    let why = corrupt_why(&open_within(&moved(2.0 * RESIDUAL_BOUND), bound));
    assert!(why.contains("canonical.z"));
}

#[test]
fn ic_record_residual() {
    check_residual(RESIDUAL_BOUND);
}

negative_control!(
    ic_record_residual,
    "a residual within the bound read as corrupt",
    expected = "not recovered",
    check_residual(0.0)
);

fn check_residual_zero(round_z: bool) {
    let mut worst = 0.0_f64;
    for ic in ics() {
        let mut rec = saved(&ic);
        if round_z {
            rec.canonical.z = rec
                .canonical
                .z
                .map(|x| format!("{x:.14e}").parse().unwrap());
        }
        worst = worst.max(recovered(&open(&to_json(&rec).unwrap())));
    }
    println!("ic_record_residual_zero: the largest residual over {N} ICs is {worst:e}");
    assert!(worst == 0.0, "a residual on the saving build: {worst:e}");
}

#[test]
fn ic_record_residual_zero() {
    check_residual_zero(false);
}

negative_control!(
    ic_record_residual_zero,
    "a save that rounds z",
    expected = "a residual on the saving build",
    check_residual_zero(true)
);

// --- The branch cut -------------------------------------------------------------------------------------------------

fn branch_cut() -> PlainIc {
    // ρ = r₁ − r₀ points along −x, the third body on the axis, its y a −0.
    PlainIc {
        m: [1.0, 1.0, 1.0],
        r: [[0.5, 0.0], [-0.5, 0.0], [0.25, -0.0]],
        v: [[0.1, 0.2], [-0.05, 0.1], [0.0, -0.3]],
    }
}

fn check_branch_cut(entry: fn(&PlainIc) -> PlainIc) {
    let original = entry(&branch_cut());
    let opened = open(&to_json(&saved(&original)).unwrap());
    assert_eq!(recovered(&opened), 0.0, "a residual on the branch cut");
    let state = |ic: &PlainIc| {
        let s = built_ic(&as_built(ic).unwrap());
        s.r.iter()
            .chain(&s.p)
            .flatten()
            .map(|x| x.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        state(&opened.ic().unwrap()),
        state(&original),
        "C(as_built) is not the original's"
    );
}

#[test]
fn ic_record_branch_cut() {
    check_branch_cut(|ic| enter(ic).unwrap());
}

negative_control!(
    ic_record_branch_cut,
    "−0 normalised only on write",
    expected = "C(as_built) is not the original's",
    check_branch_cut(|ic| *ic)
);

// --- The hemisphere -------------------------------------------------------------------------------------------------

/// A built state whose third body sits at height `y` over the axis of the first two, apart from that near `C`'s own
/// frame, with velocities that move none of the signs.
fn at_height(y: f64) -> PlainIc {
    PlainIc {
        m: [0.3, 0.3, 0.4],
        r: [[-0.9, 0.0], [0.9, 0.0], [0.2, y]],
        v: [[0.0, 0.1], [0.0, -0.1], [0.05, 0.0]],
    }
}

/// States straddling `±δ_λ` in their computed `λ̃_y`, and collinear states with dyadic coordinates on a tilted line.
fn hemisphere_states() -> Vec<PlainIc> {
    let d = <f64 as ChartConstants>::DELTA_LAMBDA;
    let lam = |ic: &PlainIc| canonicalise(&as_built(ic).unwrap()).lambda_t_y;
    // λ̃_y is linear in a small height (`C`'s rescale is set by the axis pair there); its slope at 10⁻⁶ places the sweep.
    let unit = lam(&at_height(1e-6)) / 1e-6;
    let mut out = Vec::new();
    for sign in [1.0, -1.0] {
        let (mut inside, mut outside) = (0, 0);
        for k in -200..=200 {
            let ic = at_height(sign * d * (1.0 + f64::from(k) * 5e-6) / unit);
            let l = lam(&ic);
            if (l.abs() - d).abs() <= 1e-3 * d {
                if l.abs() < d {
                    inside += 1;
                } else {
                    outside += 1;
                }
                out.push(ic);
            }
        }
        println!(
            "ic_record_hemisphere: about {sign:+}δ_λ, {inside} states inside, {outside} outside"
        );
        assert!(
            inside > 0 && outside > 0,
            "the sweep does not straddle {sign:+}δ_λ"
        );
    }
    for t in 1..=8 {
        let (a, b) = (f64::from(t) / 8.0, f64::from(t) * 3.0 / 16.0);
        out.push(PlainIc {
            m: [0.25, 0.25, 0.5],
            r: [[0.0, 0.0], [a, b], [2.0 * a, 2.0 * b]],
            v: [[0.0, 0.1], [0.0, -0.1], [0.05, 0.0]],
        });
    }
    out
}

#[cfg(feature = "controls")]
fn deadband(ic: &PlainIc) -> Option<i8> {
    let l = canonicalise(&as_built(ic)?).lambda_t_y;
    let d = <f64 as ChartConstants>::DELTA_LAMBDA;
    Some(if l > d {
        1
    } else if l < -d {
        -1
    } else {
        0
    })
}

fn check_hemisphere(hemisphere: fn(&PlainIc) -> Option<i8>) {
    for ic in hemisphere_states() {
        let h = hemisphere(&ic).expect("a hemisphere");
        let reflected = canonicalise(&reflect(&as_built(&ic).unwrap(), true)).signs;
        assert_eq!(
            h == 1,
            reflected.y_negative,
            "hemisphere {h} against the reflected state's side test at {:?}",
            ic.r[2]
        );
        let own = canonicalise(&as_built(&ic).unwrap()).signs;
        assert_eq!(
            (h == -1, h == 0),
            (own.y_negative, own.y_zero),
            "hemisphere {h} against the state's own side test at {:?}",
            ic.r[2]
        );
    }
}

#[test]
fn ic_record_hemisphere() {
    check_hemisphere(ic_record::hemisphere);
}

negative_control!(
    ic_record_hemisphere,
    "hemisphere taken from the rounded lambda_t_y",
    expected = "against the reflected state's side test",
    check_hemisphere(deadband)
);

// --- Physics only ---------------------------------------------------------------------------------------------------

fn check_physics_only(change_hash: bool) {
    let ic = PlainIc::random(&mut SplitMix(13));
    let rec = saved(&ic);
    let mut v = value_of(&rec);
    if change_hash {
        v["canonical"]["entry_hashes"]["beta"] = serde_json::json!("1");
    }
    let opened = open(&v.to_string());
    match &opened.outcome {
        Outcome::PhysicsOnly { block, link, .. } => {
            assert_eq!(block, "beta");
            assert_eq!(link, &rec.canonical.links.beta.id);
        }
        other => panic!("not physics only: {other:?}"),
    }
    assert_eq!(bits(&opened.ic().unwrap()), bits(&enter(&ic).unwrap()));
    assert!(opened.locate_refused().unwrap().contains("links.beta"));
}

#[test]
fn ic_record_physics_only() {
    check_physics_only(true);
}

negative_control!(
    ic_record_physics_only,
    "a default link standing in",
    expected = "not physics only",
    check_physics_only(false)
);

/// A record whose `z` was encoded at `mu_max` on the mass link, or under `tanh_q` for the momenta (its own entry
/// hash), opens physics only, naming the block and the link: `z` is not this build's at those links.
fn check_link_params(mu_max: f64, momenta: &str) {
    let ic = PlainIc::random(&mut SplitMix(17));
    let rec = saved(&ic);
    let mut v = value_of(&rec);
    v["canonical"]["links"]["mass"]["params"]["mu_max"] = serde_json::json!(mu_max);
    let opened = open(&v.to_string());
    match &opened.outcome {
        Outcome::PhysicsOnly { block, link, why } => {
            assert_eq!((block.as_str(), link.as_str()), ("mass", "softmax_tanh"));
            assert!(why.contains("parameters"), "{why}");
        }
        other => panic!("not physics only at mu_max {mu_max}: {other:?}"),
    }
    let mut v = value_of(&rec);
    v["canonical"]["links"]["momenta"]["id"] = serde_json::json!(momenta);
    let hash = ledger::version::entry_hash(momenta).expect("a registry entry");
    v["canonical"]["entry_hashes"]["momenta"] = serde_json::json!(hash.to_string());
    match &open(&v.to_string()).outcome {
        Outcome::PhysicsOnly { block, link, .. } => {
            assert_eq!((block.as_str(), link.as_str()), ("momenta", momenta));
        }
        other => panic!("not physics only under {momenta}: {other:?}"),
    }
}

#[test]
fn ic_record_link_params() {
    check_link_params(6.0, "tanh_q");
}

negative_control!(
    ic_record_link_params,
    "the record's own links standing in",
    expected = "not physics only at mu_max",
    check_link_params(5.0, "tanh_q")
);
