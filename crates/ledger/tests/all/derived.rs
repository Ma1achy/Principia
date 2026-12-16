//! The read side (lowering Part 3a; payload §4–§6), its WGSL target run on the GPU through `derived_entry.wgsl`, and
//! the ledger it is generated from:
//! - REQ-PAY-021, REQ-PAY-031: no derived quantity and none of payload §5's removed fields is a stored field of the
//!   ledger or a member of a generated stored layout; `ftle` equals a reference with the partial renorm interval
//!   finalised (`derived_not_stored`).
//! - REQ-PAY-022: with FTLE baked out, `ftle` reads NaN and `ftle_valid` is false; the generated validity logic tests
//!   no value for NaN (`ftle_baked_out`).
//! - REQ-PAY-026: the read type is the same at both tiers; with `has_ftle = false`, `ftle` reads NaN
//!   (`read_type_both_tiers`).
//! - REQ-PAY-027: a resumed `total_substeps` equals the uninterrupted sum; the proxy is ⌊log₂⌋, 0 for 0 and 1, over
//!   all of u32 (`total_substeps_resume`).
//! - REQ-PAY-030: `diffusion` is NaN and invalid for `n < 2` (R-245), and a latched sample uses its own `n`
//!   (`diffusion_slope`).
//! - REQ-PAY-032: `ftle_valid`'s truth table over tier, state, `n` and completed renorms, `ftle` NaN exactly when it
//!   is false (R-254) (`ftle_valid_truth_table`); and R-972's clause, false exactly where `S` is the mark
//!   `S_FAILED_BITS` of a shadow whose sum went non-finite (`ftle_valid_false_on_the_failed_sum`).
//! - REQ-RENDER-013, REQ-RENDER-077: the tier-absent reads are lowering Part 3a's values, the canonical quiet NaN's
//!   bits and the unbound word (`tier_absent_nan_bits`).
//! - REQ-RENDER-019: the time fractions read 0 at a zero horizon and exactly 1.0 at it (`time_fraction`).
//! - REQ-PAY-031: the current drifts are computed at read, `energy_drift = H(r, p) − E_0` and
//!   `Lz_drift = L_z(r, p) − Lz_0` (payload §5; dd_generation_root §3.8), against hand-computed configurations and an
//!   f64 reference, at every tier (`current_drift`).
//!
//! The Rust target's behaviour is `kernel/tests/derived.rs`'s. Each GPU check takes the generated WGSL, the unpack
//! layer then the read side, as text, so its
//! control runs the same check on the text with one mutation and shows it fails (pitfalls §9).

use std::collections::BTreeSet;
use std::path::Path;

use ledger::gen::read::{self, Tier};
use ledger::gen::{self, rust, wgsl};
use ledger::schema::{Entry, Ledger, Location, Storage, Struct, Word};
use naga::{Expression, Function, Handle, Module, Statement, TypeInner};
use proptest::prelude::*;
use validation::gpu::GpuHarness;
use validation::{negative_control, prop};

/// Lowering Part 3a's canonical quiet NaN (R-72; REQ-RENDER-077).
const QNAN: u32 = 0x7fc0_0000;
/// Lowering Part 3a's unbound word: payload zero, `length_raw` 127.
const UNBOUND: [u32; 4] = [0, 0, 0, 0xfe00_0000];

/// The test entry point, appended to the generated unpack layer.
const ENTRY: &str = include_str!("../derived_entry.wgsl");

/// `derived_entry.wgsl`'s member selectors.
const FTLE: u32 = 0;
const FTLE_VALID: u32 = 1;
const DIFFUSION: u32 = 2;
const DIFFUSION_VALID: u32 = 3;
const LOG2: u32 = 4;
const T_END_FRACTION: u32 = 5;
const T_DMIN_FRACTION: u32 = 6;
const IS_RESOLVED: u32 = 9;
const IS_RUNNING: u32 = 10;
const IS_FAILED: u32 = 11;
const IS_FINISHED: u32 = 12;
const SPREAD: u32 = 13;
const WORD: [u32; 4] = [14, 15, 16, 17];
const TOTAL: u32 = 18;
const ENERGY_DRIFT: u32 = 24;
const LZ_DRIFT: u32 = 25;
/// The shadow's first and last components, `r_sh[0].x` and `p_sh[2].y` (RQ-228).
const SHADOW: [u32; 2] = [26, 27];

/// Render contract Part 6's `ICDescriptor` row, "all 12": the members a stain reads as `ctx.ic.<member>`.
const IC_MEMBERS: [&str; 12] = [
    "m0",
    "m1",
    "m2",
    "q_mass",
    "rho_mag",
    "lambda_mag",
    "rho_ratio",
    "rho_angle",
    "K_0",
    "V_0",
    "virial_ratio",
    "r_min_pair_0",
];

/// The quantities derived at read, and payload §5's removed fields: none is stored (REQ-PAY-021, REQ-PAY-031).
const NOT_STORED: [&str; 30] = [
    "ftle",
    "ftle_valid",
    "diffusion",
    "diffusion_slope",
    "diffusion_slope_valid",
    "total_substeps_log2",
    "orbit_count",
    "retrograde",
    "energy_drift",
    "Lz_drift",
    "ensemble_spread",
    "spread",
    "n",
    "shape",
    "completed_renorms",
    "benettin_renorms",
    "current_substeps",
    "arc_length_n",
    "peak_substep",
    "peak_substeps",
    "encounter_count",
    "enc_01",
    "enc_02",
    "enc_12",
    "dominant_pair",
    "trajectory_stats",
    "timeout",
    "benettin_count",
    "suspect_energy",
    "suspect_lz",
];

/// The ledger's derived entries (dd_generation_root §3.4): each is `derived`, never stored.
const DERIVED_ENTRIES: [&str; 4] = ["ftle", "energy_drift", "Lz_drift", "diffusion"];

fn root() -> &'static Path {
    crate::repo_root()
}

fn checked_in(path: &str) -> String {
    let path = root().join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The checked-in fragment unpack layer, then the read side, which follows it at assembly: the full tier, its
/// `sample_read` filling every field.
fn full_text() -> String {
    format!("{}{}", checked_in(wgsl::PATH), checked_in(read::WGSL_PATH))
}

/// The generated WGSL a GPU check reads, at each tier, with at most one mutation, a control's: `from` replaced by
/// `to` in the text of every tier read, which must contain it at least once.
#[derive(Clone, Copy, Debug)]
struct Gen {
    from: &'static str,
    to: &'static str,
}

/// The generated WGSL as it is.
fn generated() -> Gen {
    Gen { from: "", to: "" }
}

/// The generated WGSL with `from` replaced by `to`: a control's one mutation.
#[cfg(feature = "controls")]
fn mutated(from: &'static str, to: &'static str) -> Gen {
    Gen { from, to }
}

/// The generated WGSL at `tier`, `sample_read` filling every field: the checked-in files at the full tier, the
/// assembler's per-tier output otherwise ([`read::assemble`]).
fn tier_text(tier: Tier) -> String {
    if tier == Tier::FULL {
        return full_text();
    }
    let ledger = ledger::layout();
    let entries = gen::validate(&ledger).expect("the ledger validates");
    let every: Vec<String> = read::members(&ledger.words, &entries)
        .into_iter()
        .map(|m| m.name)
        .collect();
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    read::assemble(&ledger.words, &entries, tier, &every).expect("every field")
}

/// The tier with FTLE baked out and no word buffer.
const BARE: Tier = Tier {
    has_ftle: false,
    has_word: false,
};

/// `text` with the group-1 binding `@group(1) @binding(<from>) var<storage, read> <buffer>` moved to group 0's
/// binding `to`: the harness binds its inputs in group 0 alone. The binding numbers are the lint's to check
/// (`cargo xtask lint wgsl`); the reads are the generated ones.
fn rebound(text: &str, from: u32, buffer: &str, to: u32) -> String {
    let at = format!("@group(1) @binding({from}) var<storage, read> {buffer}");
    assert!(text.contains(&at), "the generated WGSL has no `{at}`");
    text.replace(
        &at,
        &format!("@group(0) @binding({to}) var<storage, read> {buffer}"),
    )
}

/// The harness's module at `tier` from `text`: the buffers moved to group 0 after the entry point's selectors and
/// arguments (bindings 0 and 1), the state at 2, the word at 3 when bound, then the output.
fn module(text: &str, tier: Tier) -> String {
    let text = rebound(text, 0, "simstate_buffer", 2);
    let (text, out) = if tier.has_word {
        (rebound(&text, 1, "word_buffer", 3), 4)
    } else {
        (text, 3)
    };
    format!(
        "{text}\n{ENTRY}\n@group(0) @binding({out}) var<storage, read_write> t_out: array<u32>;\n"
    )
}

fn gpu() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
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

/// The stored variant named `name` (payload §1).
fn variant(name: &str) -> Struct {
    ledger::payload::structs()
        .into_iter()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no stored `{name}`"))
}

/// One sample's stored values, the fields the read side's tests set.
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
    r_sh: [[f32; 2]; 3],
    p_sh: [[f32; 2]; 3],
    s: f32,
    theta: f32,
    c_ty: f32,
    state: u32,
    t_end_step: u32,
    t_dmin_step: u32,
    total_substeps: u32,
    e_0: f32,
    lz_0: f32,
}

impl Sample {
    /// The sample stored as the variant `s`, in u32 words at the ledger's f32 offsets (payload §1, §2).
    fn words(&self, s: &Struct) -> Vec<u32> {
        let (offsets, size) = rust::offsets(s);
        let mut out = vec![0u32; size as usize / 4];
        let vec2x3 = |out: &mut Vec<u32>, at: usize, v: &[[f32; 2]; 3]| {
            for (k, x) in v.iter().flatten().enumerate() {
                out[at + k] = x.to_bits();
            }
        };
        for (m, &at) in s.members.iter().zip(&offsets) {
            let at = at as usize / 4;
            match m.name {
                "r" => vec2x3(&mut out, at, &self.r),
                "p" => vec2x3(&mut out, at, &self.p),
                "r_sh" => vec2x3(&mut out, at, &self.r_sh),
                "p_sh" => vec2x3(&mut out, at, &self.p_sh),
                "S" => out[at] = self.s.to_bits(),
                "theta" => out[at] = self.theta.to_bits(),
                "C_ty" => out[at] = self.c_ty.to_bits(),
                "E_0" => out[at] = self.e_0.to_bits(),
                "Lz_0" => out[at] = self.lz_0.to_bits(),
                // d_min unset, f16 +∞ (R-271), above the descriptor.
                "packed_a" => out[at] = self.state | 0x7c00 << 16,
                "times" => out[at] = self.t_end_step | self.t_dmin_step << 16,
                "total_substeps" => out[at] = self.total_substeps,
                _ => {}
            }
        }
        out
    }
}

/// One read: the sample, which variant stores it, the word and ensemble arguments, the sample's `ICDescriptor` masses
/// and the sim-key values.
#[derive(Clone, Copy, Debug)]
struct Case {
    sample: Sample,
    masses: [f32; 3],
    ftle_variant: bool,
    word: [u32; 4],
    has_word: bool,
    spread: f32,
    has_ensemble: bool,
    dt: f32,
    delta_0: f32,
    n_renorm: u32,
    horizon: u32,
}

impl Case {
    /// The tier the case is read at: its variant's, and whether the word buffer is bound.
    fn tier(&self) -> Tier {
        Tier {
            has_ftle: self.ftle_variant,
            has_word: self.has_word,
        }
    }

    /// `sample` in the FTLE variant, the word bound, E ≥ 1, masses (0.25, 0.35, 0.4), the tick `dt_macro` 0.001, `δ₀`
    /// 1e-6, `n_renorm` 2 landings, horizon 10000 ticks.
    fn new(sample: Sample) -> Self {
        Case {
            sample,
            masses: [0.25, 0.35, 0.4],
            ftle_variant: true,
            word: [1, 2, 3, 4 << 25],
            has_word: true,
            spread: 0.5,
            has_ensemble: true,
            dt: 0.001,
            delta_0: 1e-6,
            n_renorm: 2,
            horizon: 10_000,
        }
    }
}

/// The ticks in one landing at the default tick `τ` = 0.001 and `Δ_sync` = 1/8: 125, so the landings a tick `t` has
/// completed are `t / 125` (docs/design/principia_one_march.md, "Event times keep 0.001 resolution").
const M: u32 = 125;

/// The landings completed by tick `t` at the default tick: `⌊t·τ/Δ_sync⌋ = ⌊t/125⌋`.
fn n_land(t: u32) -> u32 {
    t / M
}

/// The compiled-in `Δ_sync`, the Welford samples' spacing `h`.
const SYNC_QUANTUM: f32 = 0.125;

/// The tick most fixtures sit at: 1000, landing 8, four renormalisations of [`Case::new`]'s two landings.
const AT: u32 = 1000;

/// A bounded sample at tick `n` whose shadow sits `ratio · δ₀` (δ₀ = 1e-6) from it along `r[0].x`, `S` = 2.
fn marching(n: u32, ratio: f32) -> Sample {
    let r = [[0.5, -0.25], [-0.75, 0.125], [0.25, 0.125]];
    let p = [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]];
    let mut r_sh = r;
    r_sh[0][0] += ratio * 1e-6;
    Sample {
        r,
        p,
        r_sh,
        p_sh: p,
        s: 2.0,
        theta: 7.0,
        c_ty: 3.0,
        state: 1,
        t_end_step: n,
        t_dmin_step: n / 2,
        total_substeps: 1000,
        e_0: -1.0,
        lz_0: 0.1,
    }
}

/// Each case's `members`, read on the GPU through `generated`'s `sample_read` at the case's tier, one dispatch per
/// tier.
fn read_members(
    gpu: &GpuHarness,
    generated: Gen,
    cases: &[Case],
    members: &[u32],
) -> Vec<Vec<u32>> {
    let mut out = vec![Vec::new(); cases.len()];
    let mut mutated = false;
    for tier in Tier::ALL {
        let at: Vec<usize> = (0..cases.len())
            .filter(|&k| cases[k].tier() == tier)
            .collect();
        if at.is_empty() {
            continue;
        }
        let mut text = tier_text(tier);
        if !generated.from.is_empty() && text.contains(generated.from) {
            mutated = true;
            text = text.replace(generated.from, generated.to);
        }
        let stored = variant(if tier.has_ftle {
            "SimStateFTLE"
        } else {
            "SimStateBase"
        });
        let (mut sel, mut state, mut word, mut args) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (i, &k) in (0u32..).zip(&at) {
            let c = &cases[k];
            sel.extend(members.iter().map(|&m| i << 8 | m));
            state.extend(c.sample.words(&stored));
            word.extend(c.word);
            args.extend([
                u32::from(c.has_ensemble) << 2,
                c.spread.to_bits(),
                c.dt.to_bits(),
                c.delta_0.to_bits(),
            ]);
            args.extend([c.n_renorm, c.horizon, SYNC_QUANTUM.to_bits(), 0]);
            args.extend(c.masses.map(f32::to_bits));
            args.push(0);
        }
        let mut inputs: Vec<&[u32]> = vec![&sel, &args, &state];
        if tier.has_word {
            inputs.push(&word);
        }
        let got = gpu.run_wgsl(&module(&text, tier), "t_derived", &inputs);
        for (&k, row) in at.iter().zip(got.chunks(members.len())) {
            out[k] = row.to_vec();
        }
    }
    assert!(
        generated.from.is_empty() || mutated,
        "the mutation's target `{}` is not in the generated WGSL of any tier read",
        generated.from
    );
    out
}

/// `S_final / (n · dt)`, `S_final = S + ln(δ/δ₀)`, in f64 from the stored f32 values (payload §5), and the f32
/// read's error bound against it ([`ftle_bound`]).
fn ftle_reference(c: &Case) -> (f64, f64) {
    let sq = |a: &[[f32; 2]; 3], b: &[[f32; 2]; 3]| -> f64 {
        let a = a.iter().flatten();
        a.zip(b.iter().flatten())
            .map(|(&x, &y)| (f64::from(y) - f64::from(x)).powi(2))
            .sum()
    };
    let s = &c.sample;
    let delta = (sq(&s.r, &s.r_sh) + sq(&s.p, &s.p_sh)).sqrt();
    let l = (delta / f64::from(c.delta_0)).ln();
    let s_final = f64::from(s.s) + l;
    let n_dt = f64::from(s.t_end_step) * f64::from(c.dt);
    (s_final / n_dt, ftle_bound(l, s_final, n_dt))
}

/// `C_ty / C_tt(n)`, `C_tt(n) = h²·n(n²−1)/12`, `n` the landings and `h = Δ_sync`, in f64 (payload §4).
fn diffusion_reference(c_ty: f32, n: u32, h: f32) -> f64 {
    let (n, h) = (f64::from(n), f64::from(h));
    f64::from(c_ty) / (h * h * n * (n * n - 1.0) / 12.0)
}

/// The f32 unit roundoff, `2⁻²⁴`: a correctly rounded f32 `+ − ×` is within `U` of the exact result, relatively.
/// The bounds below take WGSL's stated accuracies (WGSL § "Floating Point Accuracy"), the looser target's: `x / y`
/// within 2.5 ULP (at most `5U` relative), `sqrt` inherited from `1 / inverseSqrt` (2 + 2.5 ULP, at most `9U`), and
/// `log` within an absolute `2⁻²¹` (`8U`) on [0.5, 2] and 3 ULP (`6U` relative) outside it. Rust's `/`, `sqrt` and
/// `ln` are within those, so a Rust read meets the same bound. A sum of `k` non-negative rounded terms, in any order,
/// is within `γ_k ≈ kU` (Higham, *Accuracy and Stability of Numerical Algorithms*, §3.1), so the GPU's reassociation
/// does not loosen them. The f64 reference's own error, ~1e-16, is covered by rounding each constant up.
const U: f64 = f32::EPSILON as f64 / 2.0;

/// The f32 `ftle`'s worst-case error against [`ftle_reference`]'s f64 value, derived from the read's operations:
/// - `δ²`: 12 differences and 12 squares, each term within `3U`, summed within `11U` more: `14U` relative;
/// - `δ = sqrt(δ²)`: half of `14U`, plus `sqrt`'s `9U`: `16U`; `δ / δ₀`: `5U` more, `21U`;
/// - `L = ln(δ/δ₀)`: its argument's `21U` becomes an absolute `22U`, plus `log`'s own, at most `8U + 6U·|L|`;
/// - `S + L`: `U·|S_final|` more, so `S_final` is within `30U + 6U·|L| + U·|S_final|` absolutely;
/// - `/ (f32(n) · dt)`: `f32(n)` is exact (`n < 2²⁴`), the product `U`, the division `5U`: `7U·|ftle|` with the
///   second-order terms, and `|ftle| = |S_final| / (n·dt)`.
///
/// Rounded up: `U·(32 + 8·|L| + 10·|S_final|) / (n·dt)`.
fn ftle_bound(l: f64, s_final: f64, n_dt: f64) -> f64 {
    U * (32.0 + 8.0 * l.abs() + 10.0 * s_final.abs()) / n_dt
}

/// The f32 `diffusion`'s worst-case error against [`diffusion_reference`]'s, relative: `f32(n)`, `n − 1` and `n + 1`
/// are exact (`n < 2²⁴`), the four products `h·h·m·(m−1)·(m+1)` within `U` each, the two divisions (`/ 12`,
/// `C_ty / C_tt`) within `5U` each: `γ_14`, rounded up to `15U`.
const DIFFUSION_REL: f64 = 15.0 * U;

/// Whether the f32 bits `got` are within `bound` of `want`.
fn close(got: u32, want: f64, bound: f64) -> bool {
    (f64::from(f32::from_bits(got)) - want).abs() <= bound
}

// ── derived_not_stored (REQ-PAY-021, REQ-PAY-031) ─────────────────────────────────────────────────────────────────

/// The member names of each struct `names` declares in the Rust `source`, `pub struct <name>…{ pub m: … }`.
fn rust_members(source: &str, names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for name in names {
        let start = source
            .find(&format!("pub struct {name}"))
            .unwrap_or_else(|| panic!("the generated Rust declares no `{name}`"));
        let body = &source[start..];
        let body = &body[..body.find("\n}").expect("the struct's end")];
        out.extend(body.lines().skip(1).filter_map(|l| {
            let l = l.trim().strip_prefix("pub ")?;
            Some(l[..l.find(':')?].to_owned())
        }));
    }
    out
}

/// The member names of each struct `names` declares in the WGSL `module`.
fn wgsl_members(module: &Module, names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for name in names {
        let ty = module
            .types
            .iter()
            .find(|(_, t)| t.name.as_deref() == Some(*name))
            .unwrap_or_else(|| panic!("the generated WGSL declares no `{name}`"));
        let TypeInner::Struct { members, .. } = &ty.1.inner else {
            panic!("`{name}` is not a struct");
        };
        out.extend(members.iter().filter_map(|m| m.name.clone()));
    }
    out
}

/// No name of [`NOT_STORED`] is a stored entry, a word or a member of a stored layout in `ledger`, the payload structs,
/// or the generated Rust (`rust_source`) and WGSL (`wgsl_source`); each of [`DERIVED_ENTRIES`] is derived; the
/// descriptor's bits 10–14 are still reserved (bit 15 the departed bit, R-545) (no log proxy); no state is `timeout`.
fn check_not_stored(ledger: &Ledger, rust_source: &str, wgsl_source: &str) {
    let entries = gen::validate(ledger).expect("the ledger validates");
    let mut stored: Vec<String> = entries
        .iter()
        .filter(|e| !matches!(e.location, Location::Derived { .. }))
        .map(|e| e.name.to_owned())
        .collect();
    stored.extend(ledger.words.iter().map(|w| w.name.to_owned()));
    let structs = ledger::payload::structs();
    stored.extend(
        structs
            .iter()
            .flat_map(|s| s.members.iter().map(|m| m.name.to_owned())),
    );
    let layouts = ["SimStateFTLE", "SimStateBase"];
    stored.extend(rust_members(
        rust_source,
        &["SimStateFTLEOf", "SimStateBaseOf"],
    ));
    stored.extend(wgsl_members(&parse(wgsl_source), &layouts));
    for name in &stored {
        assert!(
            !NOT_STORED.contains(&name.as_str()),
            "`{name}` is stored: a derived quantity or removed field (payload §5; REQ-PAY-021, REQ-PAY-031)"
        );
    }
    for name in DERIVED_ENTRIES {
        let mut named = entries.iter().filter(|e| e.name == name).peekable();
        assert!(named.peek().is_some(), "the ledger has no `{name}` entry");
        assert!(
            named.all(|e| matches!(e.location, Location::Derived { .. })),
            "`{name}` is stored: it is derived at read (payload §5)"
        );
    }
    let packed_a = ledger
        .words
        .iter()
        .find(|w| w.name == "packed_a")
        .expect("packed_a");
    let reserved: Vec<(u32, u32)> = packed_a
        .reserved
        .iter()
        .map(|s| (s.offset, s.width))
        .collect();
    assert!(
        reserved.is_empty(),
        "`packed_a` reserves {reserved:?}: since R-545 its bits 10–14 are `I_max`'s level and 15 the departed bit \
         (payload §2)"
    );
    assert!(
        !ledger::payload::states()
            .iter()
            .any(|s| s.contains("timeout")),
        "a `timeout` state is stored (payload §5)"
    );
}

#[test]
fn derived_not_stored_ledger_holds_no_derived_or_removed_field() {
    let rust_source = checked_in(rust::PATH);
    check_not_stored(&ledger::layout(), &rust_source, &full_text());
}

negative_control!(
    derived_not_stored_ledger_holds_no_derived_or_removed_field,
    "a ledger with a stored `encounter_count` must fail the scan",
    expected = "is stored: a derived quantity or removed field",
    {
        let mut ledger = ledger::layout();
        let mut extra = ledger
            .entries
            .iter()
            .find(|e| e.name == Some("theta"))
            .cloned()
            .expect("theta");
        extra.name = Some("encounter_count");
        extra.location = Some(Location::Scalar(36));
        ledger.entries.push(extra);
        check_not_stored(&ledger, &checked_in(rust::PATH), &full_text())
    }
);

/// Each case's `ftle`, read through `generated`, against [`ftle_reference`].
fn check_ftle_reference(gpu: &GpuHarness, generated: Gen, cases: &[Case]) {
    let got = read_members(gpu, generated, cases, &[FTLE, FTLE_VALID]);
    for (c, g) in cases.iter().zip(&got) {
        let (want, bound) = ftle_reference(c);
        assert_eq!(g[1], 1, "ftle_valid is false for {c:?}");
        assert!(
            close(g[0], want, bound),
            "ftle {} differs from the finalised reference {want} for {c:?}",
            f32::from_bits(g[0])
        );
    }
}

/// Payload §5's example: renormalised every 2 landings, read between renormalisations and between landings.
fn partial_interval() -> Vec<Case> {
    [300, 610, 999, 1130]
        .map(|n| Case::new(marching(n, 50.0)))
        .to_vec()
}

#[test]
fn derived_not_stored_ftle_finalises_the_partial_interval() {
    check_ftle_reference(&gpu(), generated(), &partial_interval());
}

negative_control!(
    derived_not_stored_ftle_finalises_the_partial_interval,
    "plain S/t, the unfinished interval dropped, must fail the reference",
    expected = "differs from the finalised reference",
    check_ftle_reference(
        &gpu(),
        mutated("(s_sum + log(delta / delta_0))", "(s_sum)"),
        &partial_interval()
    )
);

/// 64 cases from `seed`: positions and momenta in [−2, 2], the shadow `ratio · δ₀` off along a random direction, `S`,
/// `δ₀`, the tick `n` and `n_renorm` (landings, at most 64) drawn, `n` at least `n_renorm` landings, at the default
/// tick.
fn random_cases(seed: u64) -> Vec<Case> {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..64)
        .map(|_| {
            let mut v = [[[0f32; 2]; 3]; 2];
            v.iter_mut()
                .flatten()
                .flatten()
                .for_each(|x| *x = (4.0 * next() - 2.0) as f32);
            let delta_0 = 10f64.powf(-5.0 + 3.0 * next());
            let ratio = 2.0 + 998.0 * next();
            let mut dir = [0f64; 12];
            dir.iter_mut().for_each(|d| *d = next() - 0.5);
            let norm = dir.iter().map(|d| d * d).sum::<f64>().sqrt();
            let mut sh = v;
            for (k, x) in sh.iter_mut().flatten().flatten().enumerate() {
                *x = (f64::from(*x) + ratio * delta_0 * dir[k] / norm) as f32;
            }
            let n_renorm = 1 + (next() * 64.0) as u32;
            let mut c = Case::new(Sample {
                r: v[0],
                p: v[1],
                r_sh: sh[0],
                p_sh: sh[1],
                s: (50.0 * next()) as f32,
                state: (next() * 4.0) as u32,
                t_end_step: n_renorm * M + (next() * f64::from(65535 - n_renorm * M)) as u32,
                ..Sample::default()
            });
            c.delta_0 = delta_0 as f32;
            c.n_renorm = n_renorm;
            c
        })
        .collect()
}

#[test]
fn derived_not_stored_ftle_property_matches_the_finalised_reference() {
    let gpu = gpu();
    prop::run(&any::<u64>(), |seed| {
        check_ftle_reference(&gpu, generated(), &random_cases(seed));
        Ok(())
    });
}

negative_control!(
    derived_not_stored_ftle_property_matches_the_finalised_reference,
    "dividing by the completed renormalisations' time instead of n·dt must fail the reference",
    expected = "differs from the finalised reference",
    check_ftle_reference(
        &gpu(),
        mutated(
            "(f32(n) * dt_macro)",
            "(f32((n / 125u - (n / 125u) % 2u) * 125u) * dt_macro)"
        ),
        &partial_interval()
    )
);

// ── ftle_baked_out (REQ-PAY-022) ──────────────────────────────────────────────────────────────────────────────────

/// A sample with every other `ftle_valid` clause true, read from `SimStateBase`: `ftle` is the canonical quiet NaN and
/// `ftle_valid` false.
fn check_ftle_baked_out(gpu: &GpuHarness, generated: Gen) {
    let mut c = Case::new(marching(AT, 50.0));
    c.ftle_variant = false;
    let got = &read_members(gpu, generated, &[c], &[FTLE, FTLE_VALID])[0];
    assert_eq!(got[1], 0, "ftle_valid is true with FTLE baked out");
    assert_eq!(
        got[0], QNAN,
        "ftle reads {:#010x} with FTLE baked out, not the canonical quiet NaN",
        got[0]
    );
}

#[test]
fn ftle_baked_out_reads_nan_and_is_invalid() {
    check_ftle_baked_out(&gpu(), generated());
}

negative_control!(
    ftle_baked_out_reads_nan_and_is_invalid,
    "a base read that returns the stored S as ftle must fail",
    expected = "with FTLE baked out, not the canonical quiet NaN",
    check_ftle_baked_out(
        &gpu(),
        mutated("out.ftle = canonical_nan();", "out.ftle = s_S;")
    )
);

// ── The shadow on the read side (RQ-228; lowering Part 3a) ───────────────────────────────────────────────────────

/// One sample read at each tier: at the FTLE tier the shadow's first and last components are the stored ones; at the
/// base tier, which stores no shadow, both are the canonical quiet NaN.
fn check_shadow_read(gpu: &GpuHarness, generated: Gen) {
    let on = Case::new(marching(AT, 50.0));
    let mut off = Case::new(marching(AT, 50.0));
    off.ftle_variant = false;
    let got = read_members(gpu, generated, &[on, off], &SHADOW);
    let s = &on.sample;
    assert_eq!(
        got[0],
        [s.r_sh[0][0].to_bits(), s.p_sh[2][1].to_bits()],
        "the FTLE tier does not read the stored shadow"
    );
    assert_eq!(
        got[1],
        [QNAN, QNAN],
        "the base tier reads the shadow {:#010x?}, not the canonical quiet NaN",
        got[1]
    );
}

#[test]
fn shadow_read_stored_at_ftle_nan_at_base() {
    check_shadow_read(&gpu(), generated());
}

negative_control!(
    shadow_read_stored_at_ftle_nan_at_base,
    "a base read whose shadow is zero must fail",
    expected = "not the canonical quiet NaN",
    check_shadow_read(
        &gpu(),
        mutated(
            "array<vec2<f32>, 3>(vec2<f32>(canonical_nan()), vec2<f32>(canonical_nan()), vec2<f32>(canonical_nan()))",
            "array<vec2<f32>, 3>()"
        )
    )
);

/// The read side's text: the WGSL and Rust read sides.
fn read_side_text() -> String {
    format!(
        "{}\n{}",
        checked_in(read::WGSL_PATH),
        checked_in(read::RUST_PATH)
    )
}

/// No call in `text` tests a value for NaN or infinity: validity is decided by `has_<feature>` and the predicates,
/// never `isnan()` (lowering Part 3a; R-255).
fn check_no_isnan(text: &str) {
    for call in [
        "isnan",
        "isNan",
        "is_nan",
        "isinf",
        "isInf",
        "is_infinite",
        "is_finite",
    ] {
        assert!(
            !text.contains(&format!("{call}(")),
            "the generated validity logic tests a value with `{call}`"
        );
    }
}

#[test]
fn ftle_baked_out_validity_logic_has_no_isnan() {
    check_no_isnan(&read_side_text());
}

negative_control!(
    ftle_baked_out_validity_logic_has_no_isnan,
    "a validity predicate written with isnan must fail",
    expected = "tests a value with `isnan`",
    check_no_isnan(&format!(
        "{}\nfn bad(x: f32) -> bool {{ return !isnan(x); }}",
        read_side_text()
    ))
);

// ── read_type_both_tiers (REQ-PAY-026) ────────────────────────────────────────────────────────────────────────────

/// The read-side `SimState` in `module`: each member's name, byte offset and type, and the struct's span.
fn shape(module: &Module) -> (Vec<(String, u32, String)>, u32) {
    let (_, ty) = module
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("SimState"))
        .expect("a read-side `SimState`");
    let TypeInner::Struct { members, span } = &ty.inner else {
        panic!("`SimState` is not a struct");
    };
    let describe = |h| format!("{:?}", module.types[h].inner);
    let members = members
        .iter()
        .map(|m| (m.name.clone().unwrap_or_default(), m.offset, describe(m.ty)))
        .collect();
    (members, *span)
}

/// The tiers' modules, `on` (`has_ftle = true`) and `off`, each parse and validate, and their read-side `SimState`s
/// are one shape, member for member, whose names are the generator's ([`read::members`]).
fn check_same_shape(on: &str, off: &str) {
    let (a, b) = (shape(&parse(on)), shape(&parse(off)));
    let entries = gen::validate(&ledger::layout()).expect("the ledger validates");
    let names: Vec<String> = read::members(&ledger::layout().words, &entries)
        .into_iter()
        .map(|m| m.name)
        .collect();
    let got: Vec<String> = a.0.iter().map(|m| m.0.clone()).collect();
    assert_eq!(
        got, names,
        "the read-side SimState's members are not the generator's"
    );
    assert_eq!(a, b, "the read-side SimState differs between the tiers");
}

#[test]
fn read_type_both_tiers_have_one_shape() {
    check_same_shape(&tier_text(Tier::FULL), &tier_text(BARE));
}

negative_control!(
    read_type_both_tiers_have_one_shape,
    "a tier whose read type gains a member must fail",
    expected = "the read-side SimState differs between the tiers",
    check_same_shape(
        &tier_text(Tier::FULL),
        &tier_text(BARE).replace(
            "    n: vec3<f32>,\n}",
            "    n: vec3<f32>,\n    shadow_only: f32,\n}"
        )
    )
);

/// At the tier `has_ftle`, a sample with every `ftle_valid` clause true: with `has_ftle = false` it reads
/// `SimStateBase`, and `ftle` is the canonical quiet NaN.
fn check_ftle_off_reads_nan(gpu: &GpuHarness, has_ftle: bool) {
    let mut c = Case::new(marching(AT, 50.0));
    c.ftle_variant = has_ftle;
    let got = &read_members(gpu, generated(), &[c], &[FTLE])[0];
    assert_eq!(
        got[0], QNAN,
        "with has_ftle = {has_ftle}, ftle reads {:#010x}, not the canonical quiet NaN",
        got[0]
    );
}

#[test]
fn read_type_both_tiers_ftle_off_reads_nan() {
    check_ftle_off_reads_nan(&gpu(), false);
}

negative_control!(
    read_type_both_tiers_ftle_off_reads_nan,
    "the FTLE tier computes ftle, so the check must fail there",
    expected = "not the canonical quiet NaN",
    check_ftle_off_reads_nan(&gpu(), true)
);

// ── total_substeps_resume (REQ-PAY-027) ───────────────────────────────────────────────────────────────────────────

/// ⌊log₂ total⌋ for a total ≥ 2, 0 for 0 and 1 (payload §6; R-86).
fn log2_reference(total: u32) -> u32 {
    if total > 1 {
        total.ilog2()
    } else {
        0
    }
}

/// A march from `start` substeps adding `n_sub`, stored after its first `split` steps and resumed from the read
/// `total_substeps`: the resumed total equals the uninterrupted one, and the stored total's proxy is
/// [`log2_reference`]'s.
fn check_resume(gpu: &GpuHarness, generated: Gen, start: u32, n_sub: &[u32], split: usize) {
    let (done, rest) = n_sub.split_at(split);
    let stored = start + done.iter().sum::<u32>();
    let mut sample = marching(AT, 50.0);
    sample.total_substeps = stored;
    let got = &read_members(gpu, generated, &[Case::new(sample)], &[TOTAL, LOG2])[0];
    let resumed = got[0] + rest.iter().sum::<u32>();
    let uninterrupted = start + n_sub.iter().sum::<u32>();
    assert_eq!(
        resumed, uninterrupted,
        "the resumed total differs from the uninterrupted march (stored {stored}, read {})",
        got[0]
    );
    assert_eq!(
        got[1],
        log2_reference(stored),
        "total_substeps_log2({stored})"
    );
}

#[test]
fn total_substeps_resume_equals_the_uninterrupted_march() {
    let gpu = gpu();
    let marches = (
        0u32..=u32::MAX - 64 * 512,
        proptest::collection::vec(1u32..=64, 1..512),
        any::<proptest::sample::Index>(),
    );
    prop::run(&marches, |(start, n_sub, split)| {
        check_resume(
            &gpu,
            generated(),
            start,
            &n_sub,
            split.index(n_sub.len() + 1),
        );
        Ok(())
    });
}

negative_control!(
    total_substeps_resume_equals_the_uninterrupted_march,
    "a read that keeps only the log proxy cannot resume the count",
    expected = "the resumed total differs from the uninterrupted march",
    check_resume(
        &gpu(),
        mutated(
            "out.total_substeps = s_total_substeps;",
            "out.total_substeps = 1u << total_substeps_log2(s_total_substeps);"
        ),
        1000,
        &[3, 5, 7],
        1
    )
);

/// Each total's `total_substeps_log2`, read on the GPU, is [`log2_reference`]'s.
fn check_proxy(gpu: &GpuHarness, generated: Gen, totals: &[u32]) {
    let cases: Vec<Case> = totals
        .iter()
        .map(|&t| {
            let mut s = marching(AT, 50.0);
            s.total_substeps = t;
            Case::new(s)
        })
        .collect();
    for (t, got) in totals
        .iter()
        .zip(read_members(gpu, generated, &cases, &[LOG2]))
    {
        assert_eq!(
            got[0],
            log2_reference(*t),
            "total_substeps_log2({t}) is not ⌊log₂⌋"
        );
    }
}

/// 0, 1, and 2^k − 1, 2^k and 2^k + 1 for every k, and u32::MAX.
fn proxy_edges() -> Vec<u32> {
    let mut out = vec![0, 1, u32::MAX];
    for k in 1..32 {
        let p = 1u32 << k;
        out.extend([p - 1, p, p + 1]);
    }
    out
}

#[test]
fn total_substeps_resume_proxy_at_every_power_of_two() {
    check_proxy(&gpu(), generated(), &proxy_edges());
}

negative_control!(
    total_substeps_resume_proxy_at_every_power_of_two,
    "a proxy one too large must fail",
    expected = "is not ⌊log₂⌋",
    check_proxy(
        &gpu(),
        mutated("31u - countLeadingZeros", "32u - countLeadingZeros"),
        &proxy_edges()
    )
);

#[test]
fn total_substeps_resume_proxy_property_over_u32() {
    let gpu = gpu();
    prop::run(&proptest::collection::vec(any::<u32>(), 64), |totals| {
        check_proxy(&gpu, generated(), &totals);
        Ok(())
    });
}

negative_control!(
    total_substeps_resume_proxy_property_over_u32,
    "a proxy that is 1 at a total of 1 must fail",
    expected = "is not ⌊log₂⌋",
    check_proxy(
        &gpu(),
        mutated("total > 1u)", "total > 0u) + select(0u, 1u, total == 1u)"),
        &[1]
    )
);

// ── diffusion_slope (REQ-PAY-030) ─────────────────────────────────────────────────────────────────────────────────

/// The ticks of fewer than two landings: none, one tick, the last tick before landing 1, landing 1, and the last tick
/// before landing 2.
const BELOW_TWO: [u32; 5] = [0, 1, M - 1, M, 2 * M - 1];

/// At each tick of [`BELOW_TWO`], fewer than two landings in, `diffusion` is the canonical quiet NaN and
/// `diffusion_slope_valid` false: fewer than two landings is no fit.
fn check_diffusion_invalid(gpu: &GpuHarness, generated: Gen) {
    let cases = BELOW_TWO.map(|n| Case::new(marching(n, 50.0)));
    let got = read_members(gpu, generated, &cases, &[DIFFUSION, DIFFUSION_VALID]);
    for (n, g) in BELOW_TWO.iter().zip(&got) {
        assert_eq!(g[1], 0, "diffusion_slope_valid is true at tick {n}");
        assert_eq!(
            g[0], QNAN,
            "diffusion reads {:#010x} at tick {n}, not NaN",
            g[0]
        );
    }
}

#[test]
fn diffusion_slope_reads_nan_below_two() {
    check_diffusion_invalid(&gpu(), generated());
}

negative_control!(
    diffusion_slope_reads_nan_below_two,
    "a fit valid from one landing must fail",
    expected = "diffusion_slope_valid is true at tick 125",
    check_diffusion_invalid(&gpu(), mutated("return n >= 2u;", "return n >= 1u;"))
);

mod diffusion_slope_reads_nan_below_two_landings {
    use super::*;

    negative_control!(
        diffusion_slope_reads_nan_below_two,
        "a fit counted in ticks, the per-step form, must fail",
        expected = "diffusion_slope_valid is true at tick 124",
        check_diffusion_invalid(
            &gpu(),
            mutated("diffusion_slope_valid(n_land)", "diffusion_slope_valid(n)")
        )
    );
}

/// A sample latched mid-interval at tick 400 (an escape, 3 landings) and one running at tick 1250 (landing 10), the
/// horizon 10000, the same `C_ty`: each slope is `C_ty / C_tt` at its own landings `n = t_end_step / 125`,
/// `h = Δ_sync`, and valid.
fn check_diffusion_own_n(gpu: &GpuHarness, generated: Gen) {
    let mut latched = marching(400, 50.0);
    latched.state = 0;
    let mut running = marching(1250, 50.0);
    running.state = 3;
    let cases = [Case::new(latched), Case::new(running)];
    let got = read_members(gpu, generated, &cases, &[DIFFUSION, DIFFUSION_VALID]);
    for (c, g) in cases.iter().zip(&got) {
        let n = n_land(c.sample.t_end_step);
        let want = diffusion_reference(c.sample.c_ty, n, SYNC_QUANTUM);
        assert_eq!(g[1], 1, "diffusion_slope_valid is false at n = {n}");
        assert!(
            close(g[0], want, DIFFUSION_REL * want.abs()),
            "diffusion {} is not C_ty/C_tt at the sample's own n = {n} ({want})",
            f32::from_bits(g[0])
        );
    }
}

#[test]
fn diffusion_slope_latched_sample_uses_its_own_n() {
    check_diffusion_own_n(&gpu(), generated());
}

negative_control!(
    diffusion_slope_latched_sample_uses_its_own_n,
    "a slope at the horizon's n must fail",
    expected = "is not C_ty/C_tt at the sample's own n",
    check_diffusion_own_n(
        &gpu(),
        mutated(
            "diffusion_slope(s_C_ty, n_land, params.delta_sync)",
            "diffusion_slope(s_C_ty, params.horizon_steps / 125u, params.delta_sync)"
        )
    )
);

/// At each tick `t` from two landings to the u16 limit, `diffusion` is [`diffusion_reference`]'s at the landings
/// `t / 125`, `h = Δ_sync`.
fn check_diffusion_reference(gpu: &GpuHarness, generated: Gen, ns: &[u32]) {
    let cases: Vec<Case> = ns.iter().map(|&n| Case::new(marching(n, 50.0))).collect();
    let got = read_members(gpu, generated, &cases, &[DIFFUSION]);
    for (c, g) in cases.iter().zip(&got) {
        let t = c.sample.t_end_step;
        let n = n_land(t);
        let want = diffusion_reference(c.sample.c_ty, n, SYNC_QUANTUM);
        assert!(
            close(g[0], want, DIFFUSION_REL * want.abs()),
            "diffusion {} at tick {t} differs from C_ty/C_tt(n) = {want}, n = {n}",
            f32::from_bits(g[0])
        );
    }
}

/// Ticks from two landings to the u16's end: on a landing, mid-interval, and the last tick of an interval.
const SLOPE_NS: [u32; 7] = [250, 374, 2125, 2188, 30_000, 40_000, 65_535];

#[test]
fn diffusion_slope_matches_the_closed_form() {
    check_diffusion_reference(&gpu(), generated(), &SLOPE_NS);
}

negative_control!(
    diffusion_slope_matches_the_closed_form,
    "a C_tt without its /12 must fail",
    expected = "differs from C_ty/C_tt(n)",
    check_diffusion_reference(&gpu(), mutated("(m + 1.0) / 12.0", "(m + 1.0)"), &SLOPE_NS)
);

mod diffusion_slope_matches_the_closed_form_per_tick {
    use super::*;

    negative_control!(
        diffusion_slope_matches_the_closed_form,
        "the per-step form, the slope over every tick at h = τ, must fail",
        expected = "at tick 250 differs from C_ty/C_tt(n)",
        check_diffusion_reference(
            &gpu(),
            mutated(
                "diffusion_slope(s_C_ty, n_land, params.delta_sync)",
                "diffusion_slope(s_C_ty, n, params.dt_macro)"
            ),
            &SLOPE_NS
        )
    );
}

/// At a stretched tick, `τ = 100/65535` (`T = 100`), where `Δ_sync/τ ≈ 81.9` is not whole: each tick mid-interval
/// reads `n = ⌊t·τ/Δ_sync⌋` landings, from the design's form in f64, and the slope there.
fn check_stretched(gpu: &GpuHarness, generated: Gen) {
    let tau = (100.0f64 / 65535.0) as f32;
    let ticks = [200u32, 1000, 8000, 65_000];
    let cases: Vec<Case> = ticks
        .iter()
        .map(|&t| {
            let mut c = Case::new(marching(t, 50.0));
            c.dt = tau;
            c.horizon = 65_535;
            c
        })
        .collect();
    let got = read_members(gpu, generated, &cases, &[DIFFUSION]);
    for (c, g) in cases.iter().zip(&got) {
        let t = c.sample.t_end_step;
        let x = f64::from(t) * f64::from(tau) / 0.125;
        assert!(
            (x - x.round()).abs() > 0.01,
            "tick {t} is within 0.01 of a landing: the case is a test input, off the landings"
        );
        let n = x.floor() as u32;
        let want = diffusion_reference(c.sample.c_ty, n, SYNC_QUANTUM);
        assert!(
            close(g[0], want, DIFFUSION_REL * want.abs()),
            "diffusion {} at the stretched tick {t} differs from C_ty/C_tt(n) = {want}, n = {n}",
            f32::from_bits(g[0])
        );
    }
}

#[test]
fn diffusion_slope_stretched_tick_reads_its_landings() {
    check_stretched(&gpu(), generated());
}

negative_control!(
    diffusion_slope_stretched_tick_reads_its_landings,
    "landings read at the default's 125 ticks a landing, not the stretched tick's, must fail",
    expected = "at the stretched tick",
    check_stretched(
        &gpu(),
        mutated(
            "return select(down, t / max(m, 1u), m > 0u);",
            "return t / 125u;"
        )
    )
);

// ── ftle_valid_truth_table (REQ-PAY-032) ──────────────────────────────────────────────────────────────────────────

/// Every tier (variant), state code 0–7, tick `n` and `n_renorm` (landings) of the table: `ftle_valid` is the tier
/// on, the state not failed, `n > 0` and the completed renormalisations `(n / 125) / n_renorm > 0` (none when
/// `n_renorm` is 0); `ftle` is the canonical quiet NaN exactly when it is false; and the state predicates follow
/// the code (payload §6).
fn check_truth_table(gpu: &GpuHarness, generated: Gen) {
    let mut cases = Vec::new();
    for tier in [true, false] {
        for state in 0..8 {
            for n in [0, 1, M - 1, M, 2 * M - 1, 2 * M, 16 * M - 1, 16 * M, 65535] {
                for n_renorm in [0, 1, 16] {
                    let mut sample = marching(n, 50.0);
                    sample.state = state;
                    let mut c = Case::new(sample);
                    c.ftle_variant = tier;
                    c.n_renorm = n_renorm;
                    cases.push(c);
                }
            }
        }
    }
    let members = [
        FTLE,
        FTLE_VALID,
        IS_RESOLVED,
        IS_RUNNING,
        IS_FAILED,
        IS_FINISHED,
    ];
    let got = read_members(gpu, generated, &cases, &members);
    for (c, g) in cases.iter().zip(&got) {
        let (state, n) = (c.sample.state, c.sample.t_end_step);
        let renorms = n_land(n).checked_div(c.n_renorm).unwrap_or(0);
        let valid = c.ftle_variant && state <= 3 && n > 0 && renorms > 0;
        let row = format!(
            "tier {}, state {state}, tick {n}, n_renorm {}",
            c.ftle_variant, c.n_renorm
        );
        assert_eq!(g[1], u32::from(valid), "ftle_valid at {row}");
        assert_eq!(
            g[0] == QNAN,
            !valid,
            "ftle is NaN exactly when ftle_valid is false, at {row}"
        );
        let predicates = [state <= 2, state == 3, state >= 4, state != 3];
        let got_predicates = [g[2], g[3], g[4], g[5]];
        assert_eq!(
            got_predicates,
            predicates.map(u32::from),
            "the state predicates at {row}"
        );
    }
}

#[test]
fn ftle_valid_truth_table_over_tier_state_n_and_renorms() {
    check_truth_table(&gpu(), generated());
}

negative_control!(
    ftle_valid_truth_table_over_tier_state_n_and_renorms,
    "an ftle_valid that ignores a failed state must fail",
    expected = "ftle_valid at tier true, state 4",
    check_truth_table(
        &gpu(),
        mutated(
            "ftle_tier_on && !sd_is_failed(state) && ",
            "ftle_tier_on && "
        )
    )
);

mod ftle_valid_truth_table_per_tick {
    use super::*;

    negative_control!(
        ftle_valid_truth_table_over_tier_state_n_and_renorms,
        "renormalisations counted in ticks, the per-step form, must fail",
        expected = "ftle_valid at tier true, state 0, tick 1, n_renorm 1",
        check_truth_table(
            &gpu(),
            mutated(
                "completed_renorms(n_land, params.n_renorm)",
                "completed_renorms(n, params.n_renorm)"
            )
        )
    );
}

// ── ftle_valid_failed_sum (R-972) ─────────────────────────────────────────────────────────────────────────────────

/// A sample valid on every other clause (the FTLE tier, bounded, tick 1000, `n_renorm` 2 landings), its `S` set to each
/// of the bit patterns: `ftle_valid` is false, and `ftle` the canonical quiet NaN, exactly where `S` is the mark
/// `S_FAILED_BITS`, `f32::MAX`'s bits, of a shadow whose sum went non-finite (payload §6; R-972, R-254); the largest
/// finite value below it and a plain sum stay valid.
fn check_failed_sum(gpu: &GpuHarness, generated: Gen) {
    let rows = [
        (ledger::payload::s_failed_bits(), true),
        (ledger::payload::s_failed_bits() - 1, false),
        (2f32.to_bits(), false),
        ((-2f32).to_bits(), false),
    ];
    let cases: Vec<Case> = rows
        .iter()
        .map(|&(bits, _)| {
            let mut sample = marching(AT, 50.0);
            sample.s = f32::from_bits(bits);
            Case::new(sample)
        })
        .collect();
    let got = read_members(gpu, generated, &cases, &[FTLE, FTLE_VALID]);
    for (&(bits, marked), g) in rows.iter().zip(&got) {
        assert_eq!(
            g[1],
            u32::from(!marked),
            "ftle_valid with S's bits {bits:#010x} is not the failed sum's clause (R-972)"
        );
        assert_eq!(
            g[0] == QNAN,
            marked,
            "ftle with S's bits {bits:#010x} is NaN where ftle_valid is true, or not where it is false"
        );
    }
}

#[test]
fn ftle_valid_false_on_the_failed_sum() {
    check_failed_sum(&gpu(), generated());
}

negative_control!(
    ftle_valid_false_on_the_failed_sum,
    "an ftle_valid that ignores the shadow's failed sum (R-972) must fail",
    expected = "is not the failed sum's clause",
    check_failed_sum(
        &gpu(),
        mutated("\n        && bitcast<u32>(s_sum) != S_FAILED_BITS", "")
    )
);

// ── tier_absent_nan_bits (REQ-RENDER-013, REQ-RENDER-077) ────────────────────────────────────────────────────────

/// A no-FTLE read's `ftle`, and `ensemble_spread` at E = 0, are the canonical quiet NaN's bits, and an unbound word
/// reads the unbound word; at E ≥ 1 and with the word bound, the values pass through.
fn check_tier_absent(gpu: &GpuHarness, generated: Gen) {
    let mut base = Case::new(marching(AT, 50.0));
    base.ftle_variant = false;
    let mut absent = Case::new(marching(AT, 50.0));
    absent.has_ensemble = false;
    absent.has_word = false;
    let present = Case::new(marching(AT, 50.0));
    let members = [FTLE, SPREAD, WORD[0], WORD[1], WORD[2], WORD[3]];
    let got = read_members(gpu, generated, &[base, absent, present], &members);
    assert_eq!(
        got[0][0], QNAN,
        "a no-FTLE read's ftle is {:#010x}, not the canonical quiet NaN",
        got[0][0]
    );
    assert_eq!(
        got[1][1], QNAN,
        "ensemble_spread at E = 0 is {:#010x}, not the canonical quiet NaN",
        got[1][1]
    );
    assert_eq!(
        got[1][2..],
        UNBOUND,
        "an unbound word buffer does not read the unbound word"
    );
    assert_eq!(
        got[2][1],
        present.spread.to_bits(),
        "ensemble_spread at E ≥ 1 is not the resolve value"
    );
    assert_eq!(
        got[2][2..],
        present.word,
        "a bound word does not read through"
    );
}

#[test]
fn tier_absent_nan_bits_read_the_canonical_patterns() {
    check_tier_absent(&gpu(), generated());
}

negative_control!(
    tier_absent_nan_bits_read_the_canonical_patterns,
    "a no-FTLE read of a stored value must fail",
    expected = "a no-FTLE read's ftle is",
    check_tier_absent(
        &gpu(),
        mutated("out.ftle = canonical_nan();", "out.ftle = s_S;")
    )
);

/// The sentinels are lowering Part 3a's (`lowering`): the generated WGSL's and Rust's constants, the ledger's
/// canonical NaN and the generator's unbound word.
fn check_sentinel_values(lowering: &str) {
    let part = &lowering[lowering.find("## Part 3a").expect("Part 3a")..];
    let part = &part[..part.find("\n## Part 4").expect("Part 4")];
    for value in [
        "**`0x7FC00000`**",
        "**`vec4<u32>(0u, 0u, 0u, 0xFE000000u)`**",
    ] {
        assert!(
            part.contains(value),
            "lowering Part 3a does not define {value}"
        );
    }
    assert_eq!(
        ledger::payload::canonical_qnan_bits(),
        QNAN,
        "the ledger's canonical NaN"
    );
    let entries = gen::validate(&ledger::layout()).expect("the ledger validates");
    assert_eq!(
        read::unbound_word(&entries),
        Ok(UNBOUND),
        "the generator's unbound word"
    );
    let wgsl_source = full_text();
    for line in [
        "const CANONICAL_QNAN_BITS: u32 = 0x7fc00000u;",
        "const FGW_UNBOUND: vec4<u32> = vec4<u32>(0u, 0u, 0u, 0xfe000000u);",
    ] {
        assert!(
            wgsl_source.contains(line),
            "the generated WGSL lacks `{line}`"
        );
    }
    let rust_source = checked_in(read::RUST_PATH);
    for line in [
        "pub const CANONICAL_QNAN_BITS: u32 = 0x7fc0_0000;",
        "pub const FGW_UNBOUND: [u32; 4] = [0, 0, 0, 0xfe00_0000];",
    ] {
        assert!(
            rust_source.contains(line),
            "the generated Rust lacks `{line}`"
        );
    }
}

#[test]
fn tier_absent_nan_bits_are_lowering_part_3as() {
    check_sentinel_values(&checked_in("docs/contracts/principia_lowering_contract.md"));
}

negative_control!(
    tier_absent_nan_bits_are_lowering_part_3as,
    "a Part 3a that gives a different NaN must fail",
    expected = "lowering Part 3a does not define",
    check_sentinel_values(
        &checked_in("docs/contracts/principia_lowering_contract.md")
            .replace("**`0x7FC00000`**", "**`0xFFC00000`**")
    )
);

// ── time_fraction (REQ-RENDER-019) ────────────────────────────────────────────────────────────────────────────────

/// `(t_end_step, t_dmin_step, horizon_steps)` and the fractions' expected bits.
type FractionCase = (u32, u32, u32, f32, f32);

const FRACTIONS: [FractionCase; 4] = [
    (5, 7, 0, 0.0, 0.0),
    (0, 0, 0, 0.0, 0.0),
    (65535, 65535, 65535, 1.0, 1.0),
    (1000, 0, 1000, 1.0, 0.0),
];

/// Each case's `t_end_fraction` and `t_dmin_fraction` are bit for bit the expected: 0 at a zero horizon, exactly 1.0
/// at it (payload §2, §6; R-361).
fn check_fractions(gpu: &GpuHarness, generated: Gen, fractions: &[FractionCase]) {
    let cases: Vec<Case> = fractions
        .iter()
        .map(|&(end, dmin, horizon, ..)| {
            let mut s = marching(end, 50.0);
            s.t_dmin_step = dmin;
            let mut c = Case::new(s);
            c.horizon = horizon;
            c
        })
        .collect();
    let got = read_members(gpu, generated, &cases, &[T_END_FRACTION, T_DMIN_FRACTION]);
    for (&(end, dmin, horizon, e, d), g) in fractions.iter().zip(&got) {
        assert_eq!(
            g[..],
            [e.to_bits(), d.to_bits()],
            "the fractions of ({end}, {dmin}) at horizon {horizon} are ({}, {}), not ({e}, {d})",
            f32::from_bits(g[0]),
            f32::from_bits(g[1])
        );
    }
}

#[test]
fn time_fraction_zero_horizon_and_endpoint() {
    check_fractions(&gpu(), generated(), &FRACTIONS);
}

negative_control!(
    time_fraction_zero_horizon_and_endpoint,
    "fractions without the zero-horizon guard must fail",
    expected = "at horizon 0",
    check_fractions(
        &gpu(),
        mutated("horizon_steps > 0u);", "horizon_steps >= 0u);"),
        &FRACTIONS
    )
);

// ── current_drift (REQ-PAY-031) ───────────────────────────────────────────────────────────────────────────────────

/// The f64 reference of the current drifts' terms, from the stored f32 values (integrator dd §3.5; decoder dd §3.6;
/// `G = 1`): `(K, V, L_z)`, `K = Σᵢ ‖pᵢ‖²/2mᵢ`, `V = −Σ_{i<j} mᵢmⱼ/‖rᵢ − rⱼ‖`, `L_z = Σᵢ (xᵢ p_{y,i} − yᵢ p_{x,i})`;
/// and the scales the f32 reads are held to, `|K| + |V|` and `Σᵢ (|xᵢ p_{y,i}| + |yᵢ p_{x,i}|)`.
fn drift_reference(r: &[[f32; 2]; 3], p: &[[f32; 2]; 3], m: &[f32; 3]) -> [f64; 5] {
    let f = |x: f32| f64::from(x);
    let k: f64 = (0..3)
        .map(|i| (f(p[i][0]).powi(2) + f(p[i][1]).powi(2)) / (2.0 * f(m[i])))
        .sum();
    let v: f64 = [(0, 1), (0, 2), (1, 2)]
        .iter()
        .map(|&(i, j)| {
            let d = (f(r[i][0]) - f(r[j][0])).hypot(f(r[i][1]) - f(r[j][1]));
            -f(m[i]) * f(m[j]) / d
        })
        .sum();
    let lz: f64 = (0..3)
        .map(|i| f(r[i][0]) * f(p[i][1]) - f(r[i][1]) * f(p[i][0]))
        .sum();
    let lz_scale: f64 = (0..3)
        .map(|i| (f(r[i][0]) * f(p[i][1])).abs() + (f(r[i][1]) * f(p[i][0])).abs())
        .sum();
    [k, v, lz, k + v.abs(), lz_scale]
}

/// The drifts' tolerance, relative to the scale of the terms they are differences of: parity §4's class for the
/// monitored `E₀`/`L_z`, ~1e-6 relative. The drift is a cancellation (payload §5), so its error is the terms', not its
/// own magnitude's.
const DRIFT_TOL: f64 = 1e-6;

/// Whether `got` is within [`DRIFT_TOL`] of `want` against `scale`, the terms' magnitude.
fn drift_close(got: u32, want: f64, scale: f64) -> bool {
    let got = f64::from(f32::from_bits(got));
    (got - want).abs() <= DRIFT_TOL * scale
}

/// Each case's `energy_drift` and `Lz_drift`, read through `generated` at the case's tier, against `want`'s
/// `(ΔE, ΔLz)` where given, and against the f64 reference ([`drift_reference`]) always.
fn check_drifts(gpu: &GpuHarness, generated: Gen, cases: &[(Case, Option<(f64, f64)>)]) {
    let reads: Vec<Case> = cases.iter().map(|(c, _)| *c).collect();
    let got = read_members(gpu, generated, &reads, &[ENERGY_DRIFT, LZ_DRIFT]);
    for ((c, want), g) in cases.iter().zip(&got) {
        let s = &c.sample;
        let [k, v, lz, e_scale, lz_scale] = drift_reference(&s.r, &s.p, &c.masses);
        let e_scale = e_scale + f64::from(s.e_0).abs();
        let lz_scale = lz_scale + f64::from(s.lz_0).abs();
        let reference = (k + v - f64::from(s.e_0), lz - f64::from(s.lz_0));
        for (name, (want_e, want_lz)) in [("the reference", Some(reference)), ("by hand", *want)]
            .into_iter()
            .filter_map(|(n, w)| Some((n, w?)))
        {
            assert!(
                drift_close(g[0], want_e, e_scale),
                "energy_drift {} differs from H(r,p) − E_0 = {want_e} ({name}) for {c:?}",
                f32::from_bits(g[0])
            );
            assert!(
                drift_close(g[1], want_lz, lz_scale),
                "Lz_drift {} differs from L_z(r,p) − Lz_0 = {want_lz} ({name}) for {c:?}",
                f32::from_bits(g[1])
            );
        }
    }
}

/// A sample at rest or moving with masses `m`, positions `r`, momenta `p`, `E_0` and `Lz_0`, at `tier`.
fn drift_case(
    m: [f32; 3],
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
    e_0: f32,
    lz_0: f32,
    tier: Tier,
) -> Case {
    let mut c = Case::new(Sample {
        r,
        p,
        r_sh: r,
        p_sh: p,
        e_0,
        lz_0,
        state: 1,
        t_end_step: 40,
        ..Sample::default()
    });
    c.masses = m;
    c.ftle_variant = tier.has_ftle;
    c.has_word = tier.has_word;
    c
}

/// Hand-computed configurations, each at every tier, with its `(ΔE, ΔLz)`:
/// - equal unit masses at (1, 0), (−1, 0), (0, 0) with momenta (0, 1), (0, −1), 0: `K = ½ + ½ = 1`,
///   `V = −(1/2 + 1 + 1) = −5/2`, `H = −3/2`; `L_z = 1·1 + (−1)(−1) = 2`. Read against `E_0 = −1`, `Lz_0 = 0.5`:
///   `ΔE = −1/2`, `ΔLz = 3/2`; and against `E_0 = H`, `Lz_0 = L_z`: both 0.
/// - Burrau's problem (dd_predictability_horizon § "Units, so the numbers mean something": `G = 1`,
///   `m = (3, 4, 5)`, `E = −12.82`), at rest at (1, 3), (−2, −1), (1, −1), the CoM at the origin: the pair distances
///   5, 4 and 3 give `V = −(12/5 + 15/4 + 20/3) = −769/60`, `K = 0`; `L_z = 0`. Read against `E_0 = 0`:
///   `ΔE = −769/60 ≈ −12.8167`.
/// - The Chenciner–Montgomery figure-eight (dd_validation_orbits §0: equal masses, `E = −1.2871419918`, `L_z = 0`
///   exactly), from its published initial condition, unit masses: `r₁ = −r₂ = (0.97000436, −0.24308753)`, `r₃ = 0`,
///   `p₃ = (−0.93240737, −0.86473146)`, `p₁ = p₂ = −p₃/2`. Read against its own `E_0` and `Lz_0 = 0`: both drifts 0.
fn hand_cases() -> Vec<(Case, Option<(f64, f64)>)> {
    const EIGHT_E: f32 = -1.287_141_991_8_f64 as f32;
    let unit = [1.0, 1.0, 1.0];
    let line = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
    let line_p = [[0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];
    let burrau = [[1.0, 3.0], [-2.0, -1.0], [1.0, -1.0]];
    let (x, y) = (0.970_004_36_f64 as f32, -0.243_087_53_f64 as f32);
    let (vx, vy) = (-0.932_407_37_f64 as f32, -0.864_731_46_f64 as f32);
    let eight = [[x, y], [-x, -y], [0.0, 0.0]];
    let eight_p = [[-vx / 2.0, -vy / 2.0], [-vx / 2.0, -vy / 2.0], [vx, vy]];
    let mut out = Vec::new();
    for tier in Tier::ALL {
        out.push((
            drift_case(unit, line, line_p, -1.0, 0.5, tier),
            Some((-0.5, 1.5)),
        ));
        out.push((
            drift_case(unit, line, line_p, -1.5, 2.0, tier),
            Some((0.0, 0.0)),
        ));
        out.push((
            drift_case([3.0, 4.0, 5.0], burrau, [[0.0; 2]; 3], 0.0, 0.0, tier),
            Some((-769.0 / 60.0, 0.0)),
        ));
        out.push((
            drift_case(unit, eight, eight_p, EIGHT_E, 0.0, tier),
            Some((0.0, 0.0)),
        ));
    }
    out
}

#[test]
fn current_drift_hand_computed_configurations() {
    check_drifts(&gpu(), generated(), &hand_cases());
}

negative_control!(
    current_drift_hand_computed_configurations,
    "a kinetic energy without its ½ must fail the hand-computed energies",
    expected = "differs from H(r,p) − E_0",
    check_drifts(
        &gpu(),
        mutated("dot(p[0], p[0]) / (2.0 * m.x)", "dot(p[0], p[0]) / m.x"),
        &hand_cases()
    )
);

/// The hand-computed values are the f64 reference's: the reference itself is right, on the same configurations.
/// A reference of the drifts' terms, as [`drift_reference`].
type Reference = fn(&[[f32; 2]; 3], &[[f32; 2]; 3], &[f32; 3]) -> [f64; 5];

fn check_reference_by_hand(reference: Reference) {
    for (c, want) in hand_cases() {
        let (want_e, want_lz) = want.expect("a hand value");
        let s = &c.sample;
        let [k, v, lz, ..] = reference(&s.r, &s.p, &c.masses);
        let (e, l) = (k + v - f64::from(s.e_0), lz - f64::from(s.lz_0));
        assert!(
            (e - want_e).abs() <= 1e-6 && (l - want_lz).abs() <= 1e-6,
            "the reference gives ({e}, {l}), by hand ({want_e}, {want_lz}), for {c:?}"
        );
    }
}

#[test]
fn current_drift_reference_matches_the_hand_values() {
    check_reference_by_hand(drift_reference);
}

negative_control!(
    current_drift_reference_matches_the_hand_values,
    "a reference whose potential is positive must fail",
    expected = "the reference gives",
    check_reference_by_hand(|r, p, m| {
        let mut out = drift_reference(r, p, m);
        out[1] = -out[1];
        out
    })
);

/// 64 cases from `seed` over every tier: positions and momenta in [−2, 2], masses in [0.05, 1], `E_0` and `Lz_0` in
/// [−4, 4].
fn random_drift_cases(seed: u64) -> Vec<(Case, Option<(f64, f64)>)> {
    let mut state = seed;
    let mut next = move || {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    };
    (0..64)
        .map(|k| {
            let mut v = [[[0f32; 2]; 3]; 2];
            v.iter_mut()
                .flatten()
                .flatten()
                .for_each(|x| *x = (4.0 * next() - 2.0) as f32);
            let m = [0, 1, 2].map(|_| (0.05 + 0.95 * next()) as f32);
            let e_0 = (8.0 * next() - 4.0) as f32;
            let lz_0 = (8.0 * next() - 4.0) as f32;
            (drift_case(m, v[0], v[1], e_0, lz_0, Tier::ALL[k % 4]), None)
        })
        .collect()
}

#[test]
fn current_drift_property_matches_the_reference() {
    let gpu = gpu();
    prop::run(&any::<u64>(), |seed| {
        check_drifts(&gpu, generated(), &random_drift_cases(seed));
        Ok(())
    });
}

negative_control!(
    current_drift_property_matches_the_reference,
    "an L_z with one cross product's sign flipped must fail the reference",
    expected = "differs from L_z(r,p) − Lz_0",
    check_drifts(
        &gpu(),
        mutated(
            "(r[1].x * p[1].y - r[1].y * p[1].x)",
            "(r[1].y * p[1].x - r[1].x * p[1].y)"
        ),
        &random_drift_cases(1)
    )
);

// ── The shadow and `ctx.ic` on the GPU, from hand-filled buffers ──────────────────────────────────────────────────

/// The FTLE tier without the word buffer.
const FTLE_NO_WORD: Tier = Tier {
    has_ftle: true,
    has_word: false,
};

/// Samples per run.
const IC_SAMPLES: u32 = 3;
/// Output words per sample: the shadow's 12 components, then the twelve `ICDescriptor` members.
const IC_OUT: u32 = 24;

/// A distinct finite f32 for word `k` of a buffer `tag`, never NaN, never 0.
fn fill(tag: u32, k: u32) -> f32 {
    (tag * 1000 + k + 1) as f32 * 0.25
}

/// The named struct `name` in `m`: its size in words and its members' word offsets by name.
fn struct_layout(m: &Module, name: &str) -> (u32, Vec<(String, u32)>) {
    let (_, ty) = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("no struct `{name}`"));
    let TypeInner::Struct { members, span } = &ty.inner else {
        panic!("`{name}` is not a struct");
    };
    (
        span / 4,
        members
            .iter()
            .map(|mb| (mb.name.clone().unwrap_or_default(), mb.offset / 4))
            .collect(),
    )
}

/// The read side at `tier` filling `fields`, moved to the harness's group 0 (state 0, `ICDescriptor` 1, output 2),
/// with an entry writing each sample's shadow and descriptor.
fn shadow_ic_module(tier: Tier, fields: &[&str]) -> String {
    let l = ledger::layout();
    let entries = gen::validate(&l).expect("the ledger validates");
    let text = read::assemble(&l.words, &entries, tier, fields).unwrap_or_else(|e| panic!("{e}"));
    let mv = |t: String, from: &str, to: &str| {
        assert!(t.contains(from), "no `{from}` in the read side");
        t.replace(from, to)
    };
    let t = mv(text, "@group(1) @binding(0)", "@group(0) @binding(0)");
    let t = mv(t, "@group(1) @binding(2)", "@group(0) @binding(1)");
    let ic: String = IC_MEMBERS
        .iter()
        .enumerate()
        .map(|(k, m)| format!("    ic_out[o + {}u] = bitcast<u32>(ic.{m});\n", 12 + k))
        .collect();
    // Constant indices only: the shadow's six components of each of `r_sh` and `p_sh`, in order.
    let shadow: String = ["r_sh", "p_sh"]
        .iter()
        .enumerate()
        .flat_map(|(a, n)| {
            (0..3).flat_map(move |j| {
                ["x", "y"].iter().enumerate().map(move |(c, xy)| {
                    format!(
                        "    ic_out[o + {}u] = bitcast<u32>(s.{n}[{j}].{xy});\n",
                        6 * a + 2 * j + c
                    )
                })
            })
        })
        .collect();
    format!(
        "{t}\n@group(0) @binding(2) var<storage, read_write> ic_out: array<u32>;\n\
         @compute @workgroup_size(64)\n\
         fn ic_main(@builtin(global_invocation_id) id: vec3<u32>) {{\n\
         \x20   let i = id.x;\n\
         \x20   // Both buffers are bound whatever the read side loads: the harness binds what the entry uses.\n\
         \x20   if i >= {IC_SAMPLES}u || arrayLength(&simstate_buffer) == 0u || arrayLength(&ic_buffer) == 0u {{ return; }}\n\
         \x20   let s = sample_read(i, 0.0, false, vec3<f32>(1.0, 1.0, 1.0), ReadParams(0.125, 0.0625, 16u, 1000u, 0.125));\n\
         \x20   let ic = ic_read(i);\n\
         \x20   let o = {IC_OUT}u * i;\n{shadow}{ic}}}\n"
    )
}

/// One sample's output words, its expected shadow words (`None` at the base tier) and its descriptor's words.
type Drawn = (Vec<u32>, Option<Vec<u32>>, Vec<u32>);

/// Runs `module` at `tier` over hand-filled buffers; returns each sample's output and the expected shadow (`None`
/// at the base tier) and descriptor words, the latter for every member.
fn run_shadow_ic(module: &str, tier: Tier) -> Vec<Drawn> {
    let m = naga::front::wgsl::parse_str(module)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(module)));
    let simstate = if tier.has_ftle {
        "SimStateFTLE"
    } else {
        "SimStateBase"
    };
    let (s_words, s_members) = struct_layout(&m, simstate);
    let (i_words, i_members) = struct_layout(&m, "ICDescriptor");
    let state: Vec<u32> = (0..IC_SAMPLES * s_words)
        .map(|k| fill(1, k).to_bits())
        .collect();
    let ic: Vec<u32> = (0..IC_SAMPLES * i_words)
        .map(|k| fill(2, k).to_bits())
        .collect();
    // The output must hold every sample's words; the harness sizes it by the first input.
    assert!(
        state.len() >= (IC_SAMPLES * IC_OUT) as usize,
        "the state buffer is shorter than the output"
    );
    let gpu = GpuHarness::new().expect("a GPU device");
    let out = gpu.run_wgsl(module, "ic_main", &[&state, &ic]);
    let off = |members: &[(String, u32)], n: &str| {
        members
            .iter()
            .find(|(m, _)| m == n)
            .map(|(_, o)| *o)
            .unwrap_or_else(|| panic!("no member `{n}`"))
    };
    (0..IC_SAMPLES)
        .map(|i| {
            let got = out[(i * IC_OUT) as usize..((i + 1) * IC_OUT) as usize].to_vec();
            let shadow = tier.has_ftle.then(|| {
                ["r_sh", "p_sh"]
                    .iter()
                    .flat_map(|n| {
                        let o = i * s_words + off(&s_members, n);
                        (0..6).map(move |j| fill(1, o + j).to_bits())
                    })
                    .collect()
            });
            let desc = IC_MEMBERS
                .iter()
                .map(|n| fill(2, i * i_words + off(&i_members, n)).to_bits())
                .collect();
            (got, shadow, desc)
        })
        .collect()
}

/// The shadow reads the stored shadow, every component, at the FTLE tier, and the canonical quiet NaN in every
/// component at the base tier; `ic_read` reads each member in `ic_read` as stored and leaves every other
/// member unloaded, zero (the module's `ic_fields`).
fn check_shadow_and_ic(tier: Tier, ic_fields: &[&str], module: &str) {
    for (i, (got, shadow, desc)) in run_shadow_ic(module, tier).into_iter().enumerate() {
        for j in 0..12 {
            let want = shadow.as_ref().map_or(QNAN, |s| s[j]);
            assert_eq!(
                got[j],
                want,
                "sample {i}: shadow component {j} at {} is {:#010x}, not {want:#010x}",
                if tier.has_ftle {
                    "the FTLE tier"
                } else {
                    "the base tier"
                },
                got[j]
            );
        }
        for (k, m) in IC_MEMBERS.iter().enumerate() {
            let want = if ic_fields.contains(&format!("ic.{m}").as_str()) {
                desc[k]
            } else {
                0
            };
            assert_eq!(
                got[12 + k],
                want,
                "sample {i}: ctx.ic.{m} is {:#010x}, not {want:#010x}",
                got[12 + k]
            );
        }
    }
}

/// The module reading the shadow and `ic_fields` at `tier`.
fn shadow_ic_case(tier: Tier, ic_fields: &[&str]) -> String {
    let mut fields = vec!["r_sh", "p_sh"];
    fields.extend_from_slice(ic_fields);
    shadow_ic_module(tier, &fields)
}

#[test]
fn shadow_and_ic_read_on_the_gpu() {
    let every: Vec<String> = IC_MEMBERS.iter().map(|m| format!("ic.{m}")).collect();
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    for tier in [FTLE_NO_WORD, BARE] {
        for ic in [&every[..], &["ic.rho_angle", "ic.m1"][..], &[][..]] {
            let module = shadow_ic_case(tier, ic);
            check_shadow_and_ic(tier, ic, &module);
        }
    }
}

negative_control!(
    shadow_and_ic_read_on_the_gpu,
    "a base-tier shadow that reads 0.0 is not the canonical NaN",
    expected = "at the base tier is 0x00000000, not 0x7fc00000",
    {
        let module = shadow_ic_case(BARE, &[]);
        let from = "vec2<f32>(canonical_nan())";
        assert!(module.contains(from), "the control's pattern is gone");
        check_shadow_and_ic(BARE, &[], &module.replace(from, "vec2<f32>(0.0)"))
    }
);

/// An `ic_read` filling `rho_angle` from another member's reader reads another value.
#[cfg(feature = "controls")]
mod shadow_and_ic_read_on_the_gpu_ic {
    use super::*;

    negative_control!(
        shadow_and_ic_read_on_the_gpu,
        "`ic.rho_angle` filled through `rho_ratio`'s reader is not the stored `rho_angle`",
        expected = "ctx.ic.rho_angle is",
        {
            let module = shadow_ic_case(FTLE_NO_WORD, &["ic.rho_angle"]);
            let from = "v.rho_angle = ic_read_rho_angle(i);";
            assert!(module.contains(from), "the control's pattern is gone");
            check_shadow_and_ic(
                FTLE_NO_WORD,
                &["ic.rho_angle"],
                &module.replace(from, "v.rho_angle = ic_read_rho_ratio(i);"),
            )
        }
    );
}

/// The FTLE tier's shadow read from the state `r` rather than the stored shadow is caught.
#[cfg(feature = "controls")]
mod shadow_and_ic_read_on_the_gpu_ftle {
    use super::*;

    negative_control!(
        shadow_and_ic_read_on_the_gpu,
        "an FTLE-tier `r_sh` that reads the stored `r` is not the stored shadow",
        expected = "at the FTLE tier is",
        {
            let module = shadow_ic_case(FTLE_NO_WORD, &[]);
            let from = "simstate_buffer[i].r_sh";
            assert!(module.contains(from), "the control's pattern is gone");
            check_shadow_and_ic(
                FTLE_NO_WORD,
                &[],
                &module.replace(from, "simstate_buffer[i].r"),
            )
        }
    );
}

/// The read side refuses a field list naming no `ICDescriptor` member: an unknown one and the padding (the twelve
/// members, never the struct's padding), naming it.
fn check_ic_names_refused(names: &[&str]) {
    let l = ledger::layout();
    let entries = gen::validate(&l).expect("the ledger validates");
    for n in names {
        match read::wgsl_for(&l.words, &entries, Tier::FULL, &[n]) {
            Ok(_) => panic!("`{n}` was not refused"),
            Err(e) => assert!(
                e.contains(&format!("`{n}`")),
                "the refusal of `{n}` does not name it: {e}"
            ),
        }
    }
    for m in IC_MEMBERS {
        let f = format!("ic.{m}");
        read::wgsl_for(&l.words, &entries, Tier::FULL, &[&f])
            .unwrap_or_else(|e| panic!("`{f}` is refused: {e}"));
    }
}

#[test]
fn read_side_refuses_a_field_that_is_no_ic_member() {
    check_ic_names_refused(&["ic.nope", "ic._pad", "ic.", "ic.r_sh"]);
}

negative_control!(
    read_side_refuses_a_field_that_is_no_ic_member,
    "a real member is not refused",
    expected = "`ic.virial_ratio` was not refused",
    check_ic_names_refused(&["ic.virial_ratio"])
);

const UNPACK: &str = "crates/render/frag/generated/payload_unpack.wgsl";
const READ_SIDE: &str = "crates/render/frag/generated/read_side.wgsl";
const READ_SIDE_RS: &str = "crates/kernel/src/payload/generated/read_side.rs";
const LOWERING: &str = "docs/contracts/principia_lowering_contract.md";

fn inputs() -> (Vec<Word>, Vec<Entry>) {
    let l = ledger::payload::ledger();
    let e = gen::validate(&l).expect("the ledger validates");
    (l.words, e)
}

/// The fragment's generated WGSL at `tier`, its `sample_read` filling `fields`.
fn assembled(tier: Tier, fields: &[&str]) -> String {
    let (w, e) = inputs();
    read::assemble(&w, &e, tier, fields).unwrap_or_else(|why| panic!("{why}"))
}

/// Every read-side member (not the word's single components).
fn every_member() -> Vec<String> {
    let (w, e) = inputs();
    read::members(&w, &e).into_iter().map(|m| m.name).collect()
}

fn assembled_every(tier: Tier) -> String {
    let every = every_member();
    let every: Vec<&str> = every.iter().map(String::as_str).collect();
    assembled(tier, &every)
}

fn tier_name(t: Tier) -> &'static str {
    match (t.has_ftle, t.has_word) {
        (true, true) => "FTLE+word",
        (true, false) => "FTLE, no word",
        (false, true) => "no FTLE, word",
        (false, false) => "no FTLE, no word",
    }
}

const NO_FTLE: Tier = Tier {
    has_ftle: false,
    has_word: true,
};

const NO_WORD: Tier = Tier {
    has_ftle: true,
    has_word: false,
};

// ── Per-member loads, read off naga's IR of the generated `sample_read` ──────────────────────────────────────────────

/// What `sample_read` loads from the two buffers, and what `ic_read` loads from `ic_buffer`.
#[derive(Debug, Default, PartialEq, Eq)]
struct Loads {
    /// The stored members loaded, by name.
    state: BTreeSet<String>,
    /// The word's components loaded (`x y z w`); a whole-word load adds all four.
    word: BTreeSet<char>,
    /// The `ICDescriptor` members `ic_read` loads, by name, itself or through the functions it calls.
    ic: BTreeSet<String>,
}

/// The `ICDescriptor` buffer the read side binds.
const IC_BUFFER: &str = "ic_buffer";

/// A call: the function called and its arguments.
type Call = (Handle<Function>, Vec<Handle<Expression>>);

/// The functions `block` calls, with each call's arguments, recursively through nested blocks.
fn calls(block: &naga::Block, out: &mut Vec<Call>) {
    for st in block.iter() {
        match st {
            Statement::Call {
                function,
                arguments,
                ..
            } => out.push((*function, arguments.clone())),
            Statement::Block(b) => calls(b, out),
            Statement::If { accept, reject, .. } => {
                calls(accept, out);
                calls(reject, out);
            }
            Statement::Loop {
                body, continuing, ..
            } => {
                calls(body, out);
                calls(continuing, out);
            }
            Statement::Switch { cases, .. } => {
                for c in cases {
                    calls(&c.body, out);
                }
            }
            _ => {}
        }
    }
}

/// The members of `ic_buffer` that `f` loads, each at `f`'s first argument; or the first breach of the per-member rule: a whole
/// `ICDescriptor` loaded, or the buffer indexed by anything else.
fn ic_loads(m: &Module, f: &Function) -> Result<BTreeSet<String>, String> {
    let fname = f.name.clone().unwrap_or_default();
    let mut out = BTreeSet::new();
    for (_, e) in f.expressions.iter() {
        let Expression::Load { pointer } = *e else {
            continue;
        };
        let Some((g, steps, idx)) = chain(f, pointer) else {
            continue;
        };
        if m.global_variables[g].name.as_deref() != Some(IC_BUFFER) {
            continue;
        }
        if steps.first() != Some(&None)
            || !matches!(f.expressions[idx[0]], Expression::FunctionArgument(0))
        {
            return Err(format!(
                "`{fname}` reads `{IC_BUFFER}` not at its sample index"
            ));
        }
        let Some(Some(k)) = steps.get(1) else {
            return Err(format!(
                "`{fname}` loads the whole `ICDescriptor` from `{IC_BUFFER}`"
            ));
        };
        let elem = match m.types[m.global_variables[g].ty].inner {
            TypeInner::Array { base, .. } => base,
            ref t => return Err(format!("`{IC_BUFFER}` is {t:?}")),
        };
        let TypeInner::Struct { ref members, .. } = m.types[elem].inner else {
            return Err(format!("`{IC_BUFFER}`'s element is not a struct"));
        };
        out.insert(members[*k as usize].name.clone().unwrap_or_default());
    }
    Ok(out)
}

/// What `ic_read` loads from `ic_buffer`, itself and through each function it calls with its own sample index.
fn ic_read_loads(m: &Module) -> Result<BTreeSet<String>, String> {
    let Some((_, f)) = m
        .functions
        .iter()
        .find(|(_, f)| f.name.as_deref() == Some("ic_read"))
    else {
        return Ok(BTreeSet::new());
    };
    let mut out = ic_loads(m, f)?;
    let mut called = Vec::new();
    calls(&f.body, &mut called);
    for (h, args) in called {
        let callee = &m.functions[h];
        let loads = ic_loads(m, callee)?;
        if loads.is_empty() {
            continue;
        }
        if !args
            .first()
            .is_some_and(|&a| matches!(f.expressions[a], Expression::FunctionArgument(0)))
        {
            return Err(format!(
                "`ic_read` calls `{}` not at its own sample index",
                callee.name.clone().unwrap_or_default()
            ));
        }
        out.extend(loads);
    }
    Ok(out)
}

/// A pointer's root global, its access steps and its runtime indices, in order from the global.
type Chain = (
    Handle<naga::GlobalVariable>,
    Vec<Option<u32>>,
    Vec<Handle<Expression>>,
);

/// The global and the access steps from it to `e`: `None` for a runtime index, `Some(k)` for a member or component.
fn chain(f: &Function, mut e: Handle<Expression>) -> Option<Chain> {
    let mut steps = Vec::new();
    let mut idx = Vec::new();
    loop {
        match f.expressions[e] {
            Expression::GlobalVariable(g) => {
                steps.reverse();
                idx.reverse();
                return Some((g, steps, idx));
            }
            Expression::Access { base, index } => {
                steps.push(None);
                idx.push(index);
                e = base;
            }
            Expression::AccessIndex { base, index } => {
                steps.push(Some(index));
                e = base;
            }
            _ => return None,
        }
    }
}

/// The loads `sample_read` makes in `src`, or the first breach of the per-member rule: a buffer used by another function,
/// a buffer indexed by anything but `sample_read`'s first argument, or a whole stored struct loaded.
fn loads(src: &str) -> Result<Loads, String> {
    let m = parse(src);
    let name_of =
        |g: Handle<naga::GlobalVariable>| m.global_variables[g].name.clone().unwrap_or_default();
    let fns = m
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(m.entry_points.iter().map(|e| &e.function));
    let mut out = Loads::default();
    let mut found = false;
    for f in fns {
        let fname = f.name.clone().unwrap_or_default();
        for (_, e) in f.expressions.iter() {
            if let Expression::GlobalVariable(g) = *e {
                let n = name_of(g);
                if (n == "simstate_buffer" || n == "word_buffer") && fname != "sample_read" {
                    return Err(format!(
                        "`{fname}` uses `{n}`: only `sample_read` reads the buffers"
                    ));
                }
                if n == IC_BUFFER && !fname.starts_with("ic_read") {
                    return Err(format!(
                        "`{fname}` uses `{n}`: only `ic_read` and its readers read it"
                    ));
                }
            }
        }
        if fname != "sample_read" {
            continue;
        }
        found = true;
        for (_, e) in f.expressions.iter() {
            let Expression::Load { pointer } = *e else {
                continue;
            };
            let Some((g, steps, idx)) = chain(f, pointer) else {
                continue;
            };
            let n = name_of(g);
            if n != "simstate_buffer" && n != "word_buffer" {
                continue;
            }
            if steps.first() != Some(&None)
                || !matches!(f.expressions[idx[0]], Expression::FunctionArgument(0))
            {
                return Err(format!(
                    "`sample_read` reads `{n}` not at its sample index, its first argument"
                ));
            }
            if n == "simstate_buffer" {
                let Some(Some(k)) = steps.get(1) else {
                    return Err(
                        "`sample_read` loads the whole stored struct from `simstate_buffer`".into(),
                    );
                };
                let elem = match m.types[m.global_variables[g].ty].inner {
                    TypeInner::Array { base, .. } => base,
                    ref t => return Err(format!("`simstate_buffer` is {t:?}")),
                };
                let TypeInner::Struct { ref members, .. } = m.types[elem].inner else {
                    return Err("`simstate_buffer`'s element is not a struct".into());
                };
                out.state
                    .insert(members[*k as usize].name.clone().unwrap_or_default());
            } else {
                match steps.get(1) {
                    None => out.word.extend(['x', 'y', 'z', 'w']),
                    Some(Some(c)) => {
                        out.word.insert(['x', 'y', 'z', 'w'][*c as usize]);
                    }
                    Some(None) => {
                        return Err("`sample_read` indexes the word by a runtime index".into())
                    }
                }
            }
        }
    }
    if !found {
        return Err("no `sample_read`".into());
    }
    out.ic = ic_read_loads(&m)?;
    Ok(out)
}

/// The stored members (payload §1) and word components each read-side field needs, from payload §2, §5 and §6:
/// the packed words' fields read `packed_a`, `packed_b` or `times`, and `coll_floor` its own `coll_floor_bits`; `ftle` the state, the shadow, `S`, and the
/// validity's `packed_a` (state) and `times` (n); `diffusion` `C_ty` and `n`; the drifts `r`, `p` and their own
/// reference; the shape point `n` only `r`. The shadow `r_sh`/`p_sh` is its own stored member at the FTLE tier, which
/// stores it, and nothing at the base tier, which reads it as NaN. An `ICDescriptor` field `ic.<member>` loads nothing of the `SimState` or the word ([`ic_needs`] gives its `ICDescriptor` load). `None` for a field this table does not know, which fails
/// the test until it is added.
fn needs(field: &str, tier: Tier) -> Option<(Vec<&'static str>, Vec<char>)> {
    let st = |v: &[&'static str]| Some((v.to_vec(), vec![]));
    let word = |c: &[char]| Some((vec![], if tier.has_word { c.to_vec() } else { vec![] }));
    match field {
        "r" => st(&["r"]),
        "p" => st(&["p"]),
        "S" => st(&["S"]),
        "theta" | "orbit_count" | "retrograde" => st(&["theta"]),
        "mean_y" => st(&["mean_y"]),
        "C_ty" => st(&["C_ty"]),
        "E_0" => st(&["E_0"]),
        "Lz_0" => st(&["Lz_0"]),
        "state"
        | "detail"
        | "saturated"
        | "dmin_pair"
        | "last_symbol"
        | "I_max"
        | "departed"
        | "d_min"
        | "is_resolved_outcome"
        | "is_running"
        | "is_failed"
        | "is_finished" => st(&["packed_a"]),
        "dE_max" | "dLz_max" => st(&["packed_b"]),
        // The budget word and the regularised drift (payload §1, §2)
        "budget_exhausted" | "floor_hits" | "cap_hits" | "interval_capped" => st(&["budget_bits"]),
        "dE_reg_final" | "dE_reg_max" => st(&["dE_reg"]),
        "t_end_step"
        | "t_dmin_step"
        | "t_end_fraction"
        | "t_dmin_fraction"
        | "diffusion_slope_valid" => st(&["times"]),
        "total_substeps" | "total_substeps_log2" => st(&["total_substeps"]),
        "closure_min" => st(&["closure_min"]),
        "closure_step" => st(&["closure_step_reserved"]),
        // payload §2's `coll_floor_bits`, bits 0–7
        "coll_floor" => st(&["coll_floor_bits"]),
        "diffusion" => st(&["C_ty", "times"]),
        "ftle" if tier.has_ftle => st(&["r", "p", "r_sh", "p_sh", "S", "packed_a", "times"]),
        "ftle_valid" if tier.has_ftle => st(&["packed_a", "times", "S"]),
        "ftle" | "ftle_valid" | "ensemble_spread" => st(&[]),
        "r_sh" if tier.has_ftle => st(&["r_sh"]),
        "p_sh" if tier.has_ftle => st(&["p_sh"]),
        "r_sh" | "p_sh" => st(&[]),
        f if ic_needs(f).is_some() => st(&[]),
        "energy_drift" => st(&["r", "p", "E_0"]),
        "Lz_drift" => st(&["r", "p", "Lz_0"]),
        // The shape point `n = shape(r, masses)` (payload §5): the stored `r` alone; the masses are the read's
        // `masses` argument, as the current drifts' are.
        "n" => st(&["r"]),
        "word" => word(&['x', 'y', 'z', 'w']),
        "word.x" => word(&['x']),
        "word.y" => word(&['y']),
        "word.z" => word(&['z']),
        "word.w" => word(&['w']),
        _ => None,
    }
}

/// The `ICDescriptor` member `field` loads, for `ic.<member>` with `member` one of Part 6's twelve.
fn ic_needs(field: &str) -> Option<&'static str> {
    let member = field.strip_prefix("ic.")?;
    IC_MEMBERS.iter().copied().find(|&m| m == member)
}

/// `field`'s `sample_read` and `ic_read` in `src` load exactly what [`needs`] and [`ic_needs`] give at `tier`.
fn check_field_loads(src: &str, tier: Tier, field: &str) {
    let (state, word) = needs(field, tier)
        .unwrap_or_else(|| panic!("no expectation for read-side field `{field}`"));
    let got = loads(src).unwrap_or_else(|why| panic!("`{field}` at {}: {why}", tier_name(tier)));
    let want = Loads {
        state: state.into_iter().map(str::to_owned).collect(),
        word: word.into_iter().collect(),
        ic: ic_needs(field).into_iter().map(str::to_owned).collect(),
    };
    assert_eq!(
        got,
        want,
        "a stain reading `{field}` at {} does not load exactly the stored words it needs",
        tier_name(tier)
    );
}

#[test]
fn each_field_loads_only_its_own_members() {
    let (w, e) = inputs();
    let fields = read::fields(&w, &e);
    // The shadow and every one of Part 6's twelve `ICDescriptor` fields are among what a stain reads.
    for f in ["r_sh", "p_sh"]
        .into_iter()
        .map(str::to_owned)
        .chain(IC_MEMBERS.iter().map(|m| format!("ic.{m}")))
    {
        assert!(fields.contains(&f), "`{f}` is not a read-side field");
    }
    for tier in Tier::ALL {
        for f in &fields {
            check_field_loads(&assembled(tier, &[f]), tier, f);
        }
    }
}

negative_control!(
    each_field_loads_only_its_own_members,
    "a sample_read for `energy_drift` that also loads `S` loads more than the field needs",
    expected = "does not load exactly the stored words it needs",
    {
        let src = assembled(Tier::FULL, &["energy_drift"]);
        let from = "    let s_E_0 = simstate_buffer[i].E_0;\n";
        assert!(src.contains(from), "the control's pattern is gone");
        check_field_loads(
            &src.replacen(
                from,
                &format!("{from}    let extra_s = simstate_buffer[i].S;\n"),
                1,
            ),
            Tier::FULL,
            "energy_drift",
        )
    }
);

/// An `ic_read` that loads a member the stain does not read loads more than the field needs.
#[cfg(feature = "controls")]
mod each_field_loads_only_its_own_members_ic {
    use super::*;

    negative_control!(
        each_field_loads_only_its_own_members,
        "an `ic_read` for `ic.m2` that also loads `m1` loads another member",
        expected = "does not load exactly the stored words it needs",
        {
            let src = assembled(Tier::FULL, &["ic.m2"]);
            let from = "    v.m2 = ic_read_m2(i);\n";
            assert!(src.contains(from), "the control's pattern is gone");
            check_field_loads(
                &src.replacen(from, &format!("{from}    v.m1 = ic_read_m1(i);\n"), 1),
                Tier::FULL,
                "ic.m2",
            )
        }
    );
}

/// A base-tier read of the shadow that loads the full tier's stored shadow resurrects state.
#[cfg(feature = "controls")]
mod each_field_loads_only_its_own_members_shadow {
    use super::*;

    negative_control!(
        each_field_loads_only_its_own_members,
        "an FTLE-tier `r_sh` read held to the base tier's expectation loads the shadow",
        expected = "does not load exactly the stored words it needs",
        check_field_loads(&assembled(Tier::FULL, &["r_sh"]), BARE, "r_sh")
    );
}

/// The current drifts: a stain reading one loads only `r`, `p` and its own reference, at every tier.
#[test]
fn current_drift_loads_only_the_state_and_its_reference_at_every_tier() {
    for tier in Tier::ALL {
        for f in ["energy_drift", "Lz_drift"] {
            check_field_loads(&assembled(tier, &[f]), tier, f);
        }
    }
}

negative_control!(
    current_drift_loads_only_the_state_and_its_reference_at_every_tier,
    "an `Lz_drift` read that loads `E_0` too loads another field's reference",
    expected = "does not load exactly the stored words it needs",
    {
        let src = assembled(NO_FTLE, &["Lz_drift"]);
        let from = "    let s_Lz_0 = simstate_buffer[i].Lz_0;\n";
        assert!(src.contains(from), "the control's pattern is gone");
        check_field_loads(
            &src.replacen(
                from,
                &format!("{from}    let extra_e = simstate_buffer[i].E_0;\n"),
                1,
            ),
            NO_FTLE,
            "Lz_drift",
        )
    }
);

/// The full read side (every field, each tier and the checked-in files) never loads a whole stored struct.
fn check_never_whole(src: &str) {
    loads(src).unwrap_or_else(|why| panic!("{why}"));
}

#[test]
fn no_whole_struct_load_at_any_tier() {
    check_never_whole(&format!(
        "{}\n{}",
        checked_in(UNPACK),
        checked_in(READ_SIDE)
    ));
    for tier in Tier::ALL {
        check_never_whole(&assembled_every(tier));
    }
}

negative_control!(
    no_whole_struct_load_at_any_tier,
    "a sample_read that loads `simstate_buffer[i]` whole must fail",
    expected = "loads the whole stored struct",
    {
        let src = assembled_every(Tier::FULL);
        assert!(
            src.contains("    var out: SimState;\n"),
            "the control's pattern is gone"
        );
        check_never_whole(&src.replacen(
            "    var out: SimState;\n",
            "    let extra_whole = simstate_buffer[i];\n    var out: SimState;\n",
            1,
        ))
    }
);

#[test]
fn buffers_read_at_the_sample_index() {
    check_never_whole(&assembled_every(Tier::FULL));
}

negative_control!(
    buffers_read_at_the_sample_index,
    "a word read at a constant index is not the sample's",
    expected = "not at its sample index",
    {
        let src = assembled_every(Tier::FULL);
        assert!(
            src.contains("word_buffer[i]"),
            "the control's pattern is gone"
        );
        check_never_whole(&src.replacen("word_buffer[i]", "word_buffer[0u * i]", 1))
    }
);

// ── One read-side type at every tier; no isnan in validity logic ─────────────────────────────────────────────────────

/// The read-side `SimState`'s members `(name, offset, type)` and span in `src`.
fn read_type(src: &str) -> (Vec<(String, u32, String)>, u32) {
    let m = parse(src);
    let (_, t) = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("SimState"))
        .expect("a read-side `SimState`");
    let TypeInner::Struct { members, span } = &t.inner else {
        panic!("`SimState` is no struct")
    };
    let v = members
        .iter()
        .map(|mm| {
            (
                mm.name.clone().unwrap_or_default(),
                mm.offset,
                format!("{:?}", m.types[mm.ty].inner),
            )
        })
        .collect();
    (v, *span)
}

fn check_one_shape(texts: &[(Tier, String)]) {
    let (first, span) = read_type(&texts[0].1);
    assert!(
        first.iter().any(|m| m.0 == "ftle"),
        "the read type has no `ftle`"
    );
    assert!(first.iter().any(|m| m.0 == "energy_drift") && first.iter().any(|m| m.0 == "Lz_drift"));
    for (tier, t) in &texts[1..] {
        assert_eq!(
            read_type(t),
            (first.clone(), span),
            "the read-side `SimState` at {} differs from the full tier's",
            tier_name(*tier)
        );
    }
}

#[test]
fn read_type_one_shape_at_every_tier() {
    let mut texts = vec![(
        Tier::FULL,
        format!("{}\n{}", checked_in(UNPACK), checked_in(READ_SIDE)),
    )];
    texts.extend(Tier::ALL.iter().map(|&t| (t, assembled_every(t))));
    check_one_shape(&texts);
}

negative_control!(
    read_type_one_shape_at_every_tier,
    "a no-FTLE read type without `ftle` is another shape",
    expected = "differs from the full tier's",
    {
        let base = assembled_every(NO_FTLE);
        assert!(
            base.contains("    ftle: f32,\n"),
            "the control's pattern is gone"
        );
        let base = base.replacen("    ftle: f32,\n", "", 1).replacen(
            "    out.ftle = canonical_nan();\n",
            "",
            1,
        );
        check_one_shape(&[(Tier::FULL, assembled_every(Tier::FULL)), (NO_FTLE, base)])
    }
);

/// Code with `//` comments removed.
fn code(src: &str) -> String {
    src.lines()
        .map(|l| l.split("//").next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n")
}

fn check_no_isnan_per_tier(wgsl: &str, rust: &str) {
    let w = code(wgsl);
    assert!(
        !w.contains("isnan") && !w.contains("isNan"),
        "the generated WGSL read side calls isnan"
    );
    let r = code(rust);
    assert!(
        !r.contains("is_nan") && !r.contains("isnan"),
        "the generated Rust read side calls is_nan"
    );
}

#[test]
fn no_isnan_in_generated_validity() {
    check_no_isnan_per_tier(&checked_in(READ_SIDE), &checked_in(READ_SIDE_RS));
    for tier in Tier::ALL {
        check_no_isnan_per_tier(&assembled_every(tier), "");
    }
}

negative_control!(
    no_isnan_in_generated_validity,
    "an ftle_valid that tests the value with is_nan must fail",
    expected = "calls is_nan",
    check_no_isnan_per_tier(
        &checked_in(READ_SIDE),
        &format!(
            "{}\npub fn ftle_valid_by_value(x: f32) -> bool {{ !x.is_nan() }}\n",
            checked_in(READ_SIDE_RS)
        )
    )
);

// ── The ledger stores none of the derived or removed fields ──────────────────────────────────────────────────────────

/// Payload §1's stored members, in order (the u16 pair is the Rust `closure_step`, `_reserved`; the collision floor's
/// record `coll_floor_bits` last; the `_`-named members, `_reserved` and the escape rule's lagged
/// n̂ register `_nhat_lag_0..2`, are [`RESERVED_1`]).
const PAYLOAD_1: [&str; 19] = [
    "r",
    "p",
    "r_sh",
    "p_sh",
    "S",
    "theta",
    "mean_y",
    "C_ty",
    "E_0",
    "Lz_0",
    "packed_a",
    "packed_b",
    "times",
    "total_substeps",
    "budget_bits",
    "dE_reg",
    "closure_min",
    "closure_step",
    "coll_floor_bits",
];

/// Payload §1's `_`-named members, which no ledger entry reads, with their storage: the u16 pair's `_reserved` and
/// the escape rule's lagged n̂ register, three `Real`s of march state after `coll_floor_bits`; and the re-boot's two u32s,
/// `_dmin_d2` and `_march_bits` (payload §1, "Payload purity").
const RESERVED_1: [(&str, Storage); 6] = [
    ("_reserved", Storage::U16),
    ("_nhat_lag_0", Storage::F32),
    ("_nhat_lag_1", Storage::F32),
    ("_nhat_lag_2", Storage::F32),
    ("_dmin_d2", Storage::U32),
    ("_march_bits", Storage::U32),
];

/// Derived at read or removed from storage (payload §5's table and "Removed from storage entirely"), in the names the corpus uses for them.
const NOT_STORED_PAYLOAD: [&str; 27] = [
    "ftle",
    "ftle_valid",
    "spread",
    "ensemble_spread",
    "total_substeps_log2",
    "log_proxy",
    "n",
    "shape",
    "diffusion",
    "diffusion_slope",
    "energy_drift",
    "Lz_drift",
    "orbit_count",
    "retrograde",
    "arc_length_n",
    "peak_substep",
    "peak_substeps",
    "encounter_count",
    "enc_01",
    "enc_02",
    "enc_12",
    "dominant_pair",
    "trajectory_stats",
    "timeout",
    "fgw_reduced_length",
    "current_substeps",
    "substep_count",
];

fn check_stored_members(structs: &[Struct], entries: &[Entry]) {
    for name in ["SimStateFTLE", "SimStateBase"] {
        let s = structs
            .iter()
            .find(|s| s.name == name)
            .unwrap_or_else(|| panic!("no `{name}`"));
        let got: Vec<&str> = s
            .members
            .iter()
            .map(|m| m.name)
            .filter(|n| !n.starts_with('_'))
            .collect();
        let want: Vec<&str> = PAYLOAD_1
            .iter()
            .copied()
            .filter(|n| name == "SimStateFTLE" || (*n != "r_sh" && *n != "p_sh"))
            .collect();
        assert_eq!(got, want, "`{name}` stores other members than payload §1's");
        let reserved: Vec<(&str, Storage)> = s
            .members
            .iter()
            .filter(|m| m.name.starts_with('_'))
            .map(|m| (m.name, m.storage))
            .collect();
        assert_eq!(
            reserved, RESERVED_1,
            "`{name}` has a reserved member of another name or storage than payload §1's"
        );
    }
    for e in entries {
        if NOT_STORED_PAYLOAD.contains(&e.name) {
            assert!(
                matches!(e.location, Location::Derived { .. }),
                "`{}` is stored ({:?}): it is derived at read or removed (payload §5)",
                e.name,
                e.location
            );
        }
    }
    // packed_a holds the descriptor's five fields, the departed bit at 15 and d_min (payload §2): no stored
    // ftle_valid, no log proxy in 10–14.
    let mut in_a: Vec<&str> = entries
        .iter()
        .filter(|e| {
            matches!(
                e.location,
                Location::Packed {
                    word: "packed_a",
                    ..
                }
            )
        })
        .map(|e| e.name)
        .collect();
    in_a.sort_unstable();
    assert_eq!(
        in_a,
        [
            "I_max",
            "d_min",
            "departed",
            "detail",
            "dmin_pair",
            "last_symbol",
            "saturated",
            "state"
        ],
        "`packed_a` holds other fields than payload §2's"
    );
}

#[test]
fn ledger_stores_no_derived_or_removed_field() {
    let (_, e) = inputs();
    check_stored_members(&ledger::payload::structs(), &e);
}

negative_control!(
    ledger_stores_no_derived_or_removed_field,
    "a stored `ftle` scalar in SimStateFTLE must fail",
    expected = "stores other members than payload §1's",
    {
        let (_, e) = inputs();
        let mut s = ledger::payload::structs();
        let f = s
            .iter_mut()
            .find(|s| s.name == "SimStateFTLE")
            .expect("SimStateFTLE");
        f.members.insert(
            4,
            ledger::schema::Member {
                name: "ftle",
                storage: Storage::F32,
            },
        );
        check_stored_members(&s, &e)
    }
);

// ── The sentinels' values, from lowering Part 3a, and their IEEE / payload §3 meaning ────────────────────────────────

fn check_sentinels(contract: &str, wgsl: &str, rust: &str) {
    let part = contract
        .split("**The sentinels' values")
        .nth(1)
        .expect("lowering Part 3a defines the sentinels' values");
    let part = &part[..part.find("\n\n").unwrap_or(part.len())];
    assert!(
        part.contains("`0x7FC00000`"),
        "lowering Part 3a's quiet NaN is not 0x7FC00000"
    );
    assert!(
        part.contains("`vec4<u32>(0u, 0u, 0u, 0xFE000000u)`"),
        "lowering Part 3a's unbound word is not (0, 0, 0, 0xFE000000)"
    );
    // IEEE 754 binary32 default quiet NaN: sign 0, exponent all ones, quiet bit 22 alone.
    assert_eq!(QNAN >> 31, 0);
    assert_eq!((QNAN >> 23) & 0xFF, 0xFF);
    assert_eq!(QNAN & 0x7F_FFFF, 1 << 22);
    assert_eq!(
        QNAN,
        f32::NAN.to_bits(),
        "0x7FC00000 is not Rust's f32::NAN"
    );
    // payload §3: `.w` bits 25–31 are length_raw, 127 the truncation sentinel; the payload bits zero.
    assert_eq!(UNBOUND[3] >> 25, 127);
    assert_eq!(UNBOUND[3] & 0x01FF_FFFF, 0);
    let w = code(wgsl).replace(char::is_whitespace, "");
    assert!(
        w.contains("constCANONICAL_QNAN_BITS:u32=0x7fc00000u;"),
        "the generated WGSL's CANONICAL_QNAN_BITS is not lowering Part 3a's"
    );
    assert!(
        w.contains("constFGW_UNBOUND:vec4<u32>=vec4<u32>(0u,0u,0u,0xfe000000u);"),
        "the generated WGSL's FGW_UNBOUND is not lowering Part 3a's"
    );
    let r = code(rust).replace(char::is_whitespace, "");
    assert!(
        r.contains("pubconstCANONICAL_QNAN_BITS:u32=0x7fc0_0000;"),
        "the generated Rust's CANONICAL_QNAN_BITS is not lowering Part 3a's"
    );
    assert!(
        r.contains("pubconstFGW_UNBOUND:[u32;4]=[0,0,0,0xfe00_0000];"),
        "the generated Rust's FGW_UNBOUND is not lowering Part 3a's"
    );
    assert_eq!(ledger::payload::canonical_qnan_bits(), QNAN);
}

#[test]
fn sentinels_are_lowering_part_3a() {
    check_sentinels(
        &checked_in(LOWERING),
        &checked_in(READ_SIDE),
        &checked_in(READ_SIDE_RS),
    );
}

negative_control!(
    sentinels_are_lowering_part_3a,
    "a generated quiet NaN with the sign bit set is not the contract's",
    expected = "the generated WGSL's CANONICAL_QNAN_BITS is not lowering Part 3a's",
    check_sentinels(
        &checked_in(LOWERING),
        &checked_in(READ_SIDE).replace("0x7fc00000u", "0xffc00000u"),
        &checked_in(READ_SIDE_RS)
    )
);

// ── GPU: the generated `sample_read` on hand-filled buffers ──────────────────────────────────────────────────────────

/// One sample: the stored state (payload §1's FTLE layout; the base tier drops the shadow), its word, and the read's
/// arguments.
#[derive(Clone, Copy, Debug)]
struct FilledSample {
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
    r_sh: [[f32; 2]; 3],
    p_sh: [[f32; 2]; 3],
    s: f32,
    theta: f32,
    mean_y: f32,
    c_ty: f32,
    e_0: f32,
    lz_0: f32,
    packed_a: u32,
    packed_b: u32,
    times: u32,
    total: u32,
    word: [u32; 4],
    has_ensemble: bool,
    spread: f32,
    dt: f32,
    delta_0: f32,
    n_renorm: u32,
    horizon: u32,
    masses: [f32; 3],
}

const R: [[f32; 2]; 3] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
const P: [[f32; 2]; 3] = [[0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];

impl Default for FilledSample {
    fn default() -> Self {
        // Hand configuration A (masses 1, 1, 2): K = 1, V = −(1/2 + 2 + 2) = −4.5, H = −3.5; L_z = 1 + 1 = 2.
        let mut r_sh = R;
        r_sh[0][0] += 0.5; // δ = 0.5
        FilledSample {
            r: R,
            p: P,
            r_sh,
            p_sh: P,
            s: 1.75,
            theta: 0.5,
            mean_y: 0.25,
            c_ty: 3.0,
            e_0: -3.25,
            lz_0: 1.5,
            packed_a: 1, // bounded
            packed_b: 0,
            times: 30 | (7 << 16),
            total: 1000,
            word: [0x1234_5678, 0x9abc_def0, 0x0fed_cba9, (5 << 25) | 0x0123],
            has_ensemble: true,
            spread: 0.375,
            dt: 0.125,
            delta_0: 0.0625, // δ/δ₀ = 8
            n_renorm: 16,
            horizon: 1000,
            masses: [1.0, 1.0, 2.0],
        }
    }
}

fn state_word(state: u32) -> u32 {
    state & 7
}

fn times(t_end: u32, t_dmin: u32) -> u32 {
    (t_end & 0xFFFF) | (t_dmin << 16)
}

/// The stored words of `s` at `tier`, payload §1's order (closure fields zero; the collision floor's record and the
/// lagged n̂ register's three words zero).
fn stored(s: &FilledSample, tier: Tier) -> Vec<u32> {
    let mut v = Vec::new();
    let pairs = if tier.has_ftle {
        vec![s.r, s.p, s.r_sh, s.p_sh]
    } else {
        vec![s.r, s.p]
    };
    for a in pairs {
        for x in a {
            v.extend([x[0].to_bits(), x[1].to_bits()]);
        }
    }
    v.extend([s.s, s.theta, s.mean_y, s.c_ty, s.e_0, s.lz_0].map(f32::to_bits));
    // `budget_bits` and `dE_reg` zero after `total_substeps`, then `closure_min` and the u16 pair
    v.extend([s.packed_a, s.packed_b, s.times, s.total, 0, 0, 0, 0]);
    // `coll_floor_bits`, then `_nhat_lag_0..2`, then the re-boot's `_dmin_d2` and `_march_bits` (payload §1)
    v.extend([0, 0, 0, 0, 0, 0]);
    v
}

/// Words written per sample by the entry point below.
const FILLED_OUT: u32 = 20;

const FILLED_ENTRY: &str = r"
@compute @workgroup_size(64)
fn filled_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= arrayLength(&filled_args) / 12u { return; }
    let a = 12u * i;
    let masses = vec3<f32>(bitcast<f32>(filled_args[a + 6u]), bitcast<f32>(filled_args[a + 7u]), bitcast<f32>(filled_args[a + 8u]));
    let params = ReadParams(bitcast<f32>(filled_args[a + 2u]), bitcast<f32>(filled_args[a + 3u]), filled_args[a + 4u], filled_args[a + 5u], bitcast<f32>(filled_args[a + 9u]));
    let s = sample_read(i, bitcast<f32>(filled_args[a + 1u]), filled_args[a] != 0u, masses, params);
    let o = 20u * i;
    filled_out[o + 0u] = bitcast<u32>(s.ftle);
    filled_out[o + 1u] = select(0u, 1u, s.ftle_valid);
    filled_out[o + 2u] = bitcast<u32>(s.diffusion);
    filled_out[o + 3u] = select(0u, 1u, s.diffusion_slope_valid);
    filled_out[o + 4u] = s.total_substeps_log2;
    filled_out[o + 5u] = bitcast<u32>(s.t_end_fraction);
    filled_out[o + 6u] = bitcast<u32>(s.t_dmin_fraction);
    filled_out[o + 7u] = bitcast<u32>(s.ensemble_spread);
    filled_out[o + 8u] = s.word.x;
    filled_out[o + 9u] = s.word.y;
    filled_out[o + 10u] = s.word.z;
    filled_out[o + 11u] = s.word.w;
    filled_out[o + 12u] = bitcast<u32>(s.energy_drift);
    filled_out[o + 13u] = bitcast<u32>(s.Lz_drift);
    filled_out[o + 14u] = s.orbit_count;
    filled_out[o + 15u] = select(0u, 1u, s.retrograde);
    filled_out[o + 16u] = select(0u, 1u, s.is_resolved_outcome) | select(0u, 2u, s.is_running)
        | select(0u, 4u, s.is_failed) | select(0u, 8u, s.is_finished);
    filled_out[o + 17u] = s.total_substeps;
    filled_out[o + 18u] = s.t_end_step;
    filled_out[o + 19u] = s.state;
}
";

/// `text` (the generated WGSL at `tier`) moved to the harness's group 0: state at 0, the word at 1 when bound, then
/// the arguments and the output.
fn harness_module(text: &str, tier: Tier) -> String {
    let mv = |t: String, from: &str, to: u32| {
        assert!(t.contains(from), "no `{from}` in the generated WGSL");
        t.replace(from, &format!("@group(0) @binding({to})"))
    };
    let mut t = mv(text.to_owned(), "@group(1) @binding(0)", 0);
    let mut next = 1;
    if tier.has_word {
        t = mv(t, "@group(1) @binding(1)", 1);
        next = 2;
    }
    format!(
        "{t}\n@group(0) @binding({next}) var<storage, read> filled_args: array<u32>;\n\
         @group(0) @binding({}) var<storage, read_write> filled_out: array<u32>;\n{FILLED_ENTRY}",
        next + 1
    )
}

/// Runs `text` (every field filled, at `tier`) on `samples` and returns each sample's [`FILLED_OUT`] words.
fn run(text: &str, tier: Tier, samples: &[FilledSample]) -> Vec<Vec<u32>> {
    let state: Vec<u32> = samples.iter().flat_map(|s| stored(s, tier)).collect();
    let words: Vec<u32> = samples.iter().flat_map(|s| s.word).collect();
    let args: Vec<u32> = samples
        .iter()
        .flat_map(|s| {
            [
                u32::from(s.has_ensemble),
                s.spread.to_bits(),
                s.dt.to_bits(),
                s.delta_0.to_bits(),
                s.n_renorm,
                s.horizon,
                s.masses[0].to_bits(),
                s.masses[1].to_bits(),
                s.masses[2].to_bits(),
                SYNC_QUANTUM.to_bits(),
                0,
                0,
            ]
        })
        .collect();
    let gpu = GpuHarness::new().expect("a GPU device");
    let module = harness_module(text, tier);
    let out = if tier.has_word {
        gpu.run_wgsl(&module, "filled_main", &[&state, &words, &args])
    } else {
        gpu.run_wgsl(&module, "filled_main", &[&state, &args])
    };
    assert!(out.len() >= samples.len() * FILLED_OUT as usize);
    out.chunks(FILLED_OUT as usize)
        .take(samples.len())
        .map(<[u32]>::to_vec)
        .collect()
}

/// The text at `tier` with every field filled: the checked-in files at the full tier.
fn text(tier: Tier) -> String {
    if tier == Tier::FULL {
        format!("{}\n{}", checked_in(UNPACK), checked_in(READ_SIDE))
    } else {
        assembled_every(tier)
    }
}

/// `text(tier)` with `from` replaced by `to` (the pattern must be there); the controls' input.
#[cfg(feature = "controls")]
fn broken(tier: Tier, from: &str, to: &str) -> String {
    let t = text(tier);
    assert!(
        t.contains(from),
        "the control's pattern is not in the generated WGSL: {from}"
    );
    t.replace(from, to)
}

/// `got` (f32 bits) within `ops · 6u · mag` of `want`: each operation at most 3 ULP, which is `6u` relative, the
/// loosest of WGSL's per-operation figures; `sqrt` counts as two. WGSL § "Floating Point Accuracy": f32 `+ − ×` are
/// correctly rounded (within `u = 2⁻²⁴`, relative); `x / y` is within 2.5 ULP; `sqrt` is inherited from
/// `1 / inverseSqrt` (2 ULP, then 2.5 ULP), so it is counted as two operations; `log` is within an absolute `2⁻²¹` (`8u`)
/// on [0.5, 2] and 3 ULP outside it. One ULP of a value `y` reaches `2u·|y|`, so 2.5 ULP reaches `5u` and 3 ULP `6u`
/// relative: the bound is the first-order forward error `ops · 6u · mag`, `ops` an upper count of the rounded operations
/// on any one term's path to the result (`sqrt` as two; a sum of `k` terms, in any order, as `k − 1`), and `mag` the sum
/// of the terms' magnitudes. The counts used: `ftle` 40 (path 19), `diffusion` 12 (6), `energy_drift` 30 (13),
/// `Lz_drift` 8 (5), the time fractions 1 (one division of exact operands). `log`'s absolute `8u` on [0.5, 2] is covered
/// by `ftle`'s magnitude carrying `1 / (n·dt)` for it ([`ftle_ref`]): `8u ≤ 2 · 6u`.
fn near(got: u32, want: f64, mag: f64, ops: u32) -> bool {
    let g = f64::from(f32::from_bits(got));
    g.is_finite() && (g - want).abs() <= f64::from(ops) * 6.0 * U * mag
}

fn delta(s: &FilledSample) -> f64 {
    let mut sum = 0.0;
    for (a, b) in [(s.r, s.r_sh), (s.p, s.p_sh)] {
        for j in 0..3 {
            for k in 0..2 {
                let d = f64::from(b[j][k]) - f64::from(a[j][k]);
                sum += d * d;
            }
        }
    }
    sum.sqrt()
}

fn n_of(s: &FilledSample) -> u32 {
    s.times & 0xFFFF
}

/// payload §5: `ftle = (S + ln(δ/δ₀)) / (n·dt)`, and the magnitude its error scales with.
fn ftle_ref(s: &FilledSample) -> (f64, f64) {
    let l = (delta(s) / f64::from(s.delta_0)).ln();
    let t = f64::from(n_of(s)) * f64::from(s.dt);
    (
        (f64::from(s.s) + l) / t,
        (f64::from(s.s).abs() + l.abs() + 1.0) / t,
    )
}

/// payload §6: tier on, not failed (state ≥ 4), n > 0, completed renorms n / n_renorm > 0.
fn ftle_valid_ref(s: &FilledSample, has_ftle: bool) -> bool {
    let n = n_of(s);
    has_ftle && state_word(s.packed_a) < 4 && n > 0 && n / s.n_renorm > 0
}

fn hamiltonian(r: [[f32; 2]; 3], p: [[f32; 2]; 3], m: [f32; 3]) -> (f64, f64) {
    let f = |x: f32| f64::from(x);
    let mut k = 0.0;
    let mut mag = 0.0;
    for i in 0..3 {
        let t = (f(p[i][0]).powi(2) + f(p[i][1]).powi(2)) / (2.0 * f(m[i]));
        k += t;
        mag += t.abs();
    }
    let mut v = 0.0;
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        let d = ((f(r[i][0]) - f(r[j][0])).powi(2) + (f(r[i][1]) - f(r[j][1])).powi(2)).sqrt();
        let t = f(m[i]) * f(m[j]) / d;
        v -= t;
        mag += t.abs();
    }
    (k + v, mag)
}

fn lz(r: [[f32; 2]; 3], p: [[f32; 2]; 3]) -> (f64, f64) {
    let f = |x: f32| f64::from(x);
    let mut l = 0.0;
    let mut mag = 0.0;
    for i in 0..3 {
        let a = f(r[i][0]) * f(p[i][1]);
        let b = f(r[i][1]) * f(p[i][0]);
        l += a - b;
        mag += a.abs() + b.abs();
    }
    (l, mag)
}

/// n = 30 with renorms every 16 (a partial interval of 14 steps); δ/δ₀ = 8 and 4.
fn partial_interval_cases() -> Vec<FilledSample> {
    let mut b = FilledSample {
        s: -0.5,
        times: times(47, 3),
        ..FilledSample::default()
    };
    b.r_sh[2][1] += 0.25; // δ = √(0.25 + 0.0625)
    vec![FilledSample::default(), b]
}

fn check_ftle_finalised(text: &str, tier: Tier) {
    let cases = partial_interval_cases();
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        let (want, mag) = ftle_ref(s);
        assert!(
            ftle_valid_ref(s, true),
            "a partial-interval case must be valid"
        );
        assert!(
            near(o[0], want, mag, 40),
            "ftle is {}, not the finalised (S + ln(δ/δ₀))/(n·dt) = {want}",
            f32::from_bits(o[0])
        );
    }
}

#[test]
fn ftle_finalises_the_partial_interval() {
    check_ftle_finalised(&text(Tier::FULL), Tier::FULL);
    check_ftle_finalised(&text(NO_WORD), NO_WORD);
}

negative_control!(
    ftle_finalises_the_partial_interval,
    "plain S/t, the partial interval dropped, must fail",
    expected = "not the finalised",
    check_ftle_finalised(
        &broken(Tier::FULL, "(s_sum + log(delta / delta_0))", "(s_sum)"),
        Tier::FULL
    )
);

/// Every state code × n around the first renorm, for the truth table and the baked-out tier.
fn truth_cases() -> Vec<FilledSample> {
    let mut v = Vec::new();
    for state in 0..8 {
        for n in [0u32, 1, 15, 16, 17, 40] {
            v.push(FilledSample {
                packed_a: state,
                times: times(n, 0),
                ..FilledSample::default()
            });
        }
    }
    v
}

fn check_ftle_truth(text: &str, tier: Tier) {
    let cases = truth_cases();
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        let valid = ftle_valid_ref(s, tier.has_ftle);
        let ctx = format!(
            "state {} n {} at {}",
            state_word(s.packed_a),
            n_of(s),
            tier_name(tier)
        );
        assert_eq!(o[1] == 1, valid, "ftle_valid is not payload §6's for {ctx}");
        if valid {
            let (want, mag) = ftle_ref(s);
            assert!(
                near(o[0], want, mag, 40),
                "a valid ftle is not the finalised value for {ctx}"
            );
        } else {
            assert_eq!(
                o[0], QNAN,
                "ftle does not read the canonical quiet NaN when invalid, {ctx}"
            );
        }
        // payload §6's state predicates on the same samples.
        let st = state_word(s.packed_a);
        let want = u32::from(st <= 2)
            | u32::from(st == 3) << 1
            | u32::from(st >= 4) << 2
            | u32::from(st != 3) << 3;
        assert_eq!(o[16], want, "the sd_is_* predicates for {ctx}");
    }
}

#[test]
fn ftle_valid_truth_table() {
    check_ftle_truth(&text(Tier::FULL), Tier::FULL);
    check_ftle_truth(&text(NO_WORD), NO_WORD);
}

negative_control!(
    ftle_valid_truth_table,
    "an ftle_valid that ignores a failed state must fail",
    expected = "ftle_valid is not payload §6's",
    check_ftle_truth(
        &broken(
            Tier::FULL,
            "ftle_tier_on && !sd_is_failed(state) && n > 0u",
            "ftle_tier_on && n > 0u"
        ),
        Tier::FULL
    )
);

#[test]
fn ftle_baked_out_reads_nan_and_invalid() {
    check_ftle_truth(&text(NO_FTLE), NO_FTLE);
    check_ftle_truth(&text(BARE), BARE);
}

negative_control!(
    ftle_baked_out_reads_nan_and_invalid,
    "a baked-out ftle that reads 0.0 must fail",
    expected = "ftle does not read the canonical quiet NaN",
    check_ftle_truth(
        &broken(NO_FTLE, "out.ftle = canonical_nan();", "out.ftle = 0.0;"),
        NO_FTLE
    )
);

fn check_tier_absent_filled(text: &str, tier: Tier) {
    let a = FilledSample {
        has_ensemble: false,
        ..FilledSample::default()
    };
    let b = FilledSample {
        has_ensemble: true,
        spread: 2.5,
        ..FilledSample::default()
    };
    let cases = [a, b];
    let out = run(text, tier, &cases);
    // E = 0: ensemble_spread is lowering Part 3a's quiet NaN; E > 0: the argument as given.
    assert_eq!(
        out[0][7],
        QNAN,
        "ensemble_spread at E = 0 is not the canonical quiet NaN at {}",
        tier_name(tier)
    );
    assert_eq!(
        out[1][7],
        2.5f32.to_bits(),
        "ensemble_spread at E > 0 is not the argument"
    );
    for (s, o) in cases.iter().zip(&out) {
        let want = if tier.has_word { s.word } else { UNBOUND };
        assert_eq!(
            &o[8..12],
            &want,
            "the word at {} is not {}",
            tier_name(tier),
            if tier.has_word {
                "the stored word"
            } else {
                "the unbound sentinel word"
            }
        );
        if !tier.has_ftle {
            assert_eq!(o[0], QNAN, "a no-FTLE ftle is not the canonical quiet NaN");
        }
    }
}

#[test]
fn tier_absent_reads_lowering_part_3a_bits() {
    for tier in Tier::ALL {
        check_tier_absent_filled(&text(tier), tier);
    }
}

negative_control!(
    tier_absent_reads_lowering_part_3a_bits,
    "a quiet NaN with another payload is not the canonical one",
    expected = "is not the canonical quiet NaN",
    check_tier_absent_filled(&broken(BARE, "0x7fc00000u", "0x7fc00001u"), BARE)
);

negative_control!(
    unbound_word_control,
    "an unbound word that reads as the empty word must fail",
    expected = "is not the unbound sentinel word",
    check_tier_absent_filled(
        &broken(BARE, "vec4<u32>(0u, 0u, 0u, 0xfe000000u)", "vec4<u32>(0u)"),
        BARE
    )
);

#[test]
fn unbound_word_control() {
    check_tier_absent_filled(&text(NO_WORD), NO_WORD);
}

/// floor(log₂ t) for t ≥ 2, 0 for 0 and 1, by repeated halving.
fn log2_ref(t: u32) -> u32 {
    let mut k = 0;
    let mut v = t;
    while v > 1 {
        v /= 2;
        k += 1;
    }
    k
}

fn log2_totals() -> Vec<u32> {
    let mut v = vec![0, 1, 2, 3, u32::MAX, u32::MAX - 1];
    for k in 1..32 {
        let p = 1u32 << k;
        v.extend([p - 1, p, p.wrapping_add(1)]);
    }
    let mut x = 0x9E37_79B9u32;
    for _ in 0..512 {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        v.push(x >> (x % 32));
    }
    v
}

fn check_log2(text: &str, tier: Tier) {
    let cases: Vec<FilledSample> = log2_totals()
        .into_iter()
        .map(|t| FilledSample {
            total: t,
            ..FilledSample::default()
        })
        .collect();
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        assert_eq!(o[17], s.total, "total_substeps is not read exactly");
        assert_eq!(
            o[4],
            log2_ref(s.total),
            "total_substeps_log2({}) is not ⌊log₂⌋ (0 for 0 and 1)",
            s.total
        );
    }
}

#[test]
fn total_substeps_log2_over_u32() {
    check_log2(&text(Tier::FULL), Tier::FULL);
    check_log2(&text(BARE), BARE);
}

negative_control!(
    total_substeps_log2_over_u32,
    "a proxy that reads 0 at total 2 must fail",
    expected = "is not ⌊log₂⌋",
    check_log2(
        &broken(Tier::FULL, "total > 1u); }", "total > 2u); }"),
        Tier::FULL
    )
);

fn diffusion_cases() -> Vec<FilledSample> {
    let mut v = Vec::new();
    // the valid cases first, so a fault in the value is reported as such before the n < 2 cases
    for n in [2u32, 3, 50, 999, 0, 1] {
        // the horizon (the nearest thing to a playhead the read takes) differs from n
        v.push(FilledSample {
            times: times(n, 0),
            horizon: 1000,
            c_ty: 3.0,
            ..FilledSample::default()
        });
    }
    // a latched sample: same C_ty, its own n = 50, read at another horizon
    v.push(FilledSample {
        times: times(50, 0),
        horizon: 200,
        c_ty: 3.0,
        ..FilledSample::default()
    });
    v
}

fn check_diffusion(text: &str, tier: Tier) {
    let cases = diffusion_cases();
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        let n = n_of(s);
        if n < 2 {
            assert_eq!(o[2], QNAN, "diffusion at n = {n} is not NaN");
            assert_eq!(o[3], 0, "diffusion_slope_valid is true at n = {n}");
        } else {
            let h = f64::from(s.dt);
            let nf = f64::from(n);
            let want = f64::from(s.c_ty) / (h * h * nf * (nf * nf - 1.0) / 12.0);
            assert_eq!(o[3], 1, "diffusion_slope_valid is false at n = {n}");
            assert!(
                near(o[2], want, want.abs(), 12),
                "diffusion at n = {n} is {}, not C_ty / C_tt(n) = {want} with the sample's own n",
                f32::from_bits(o[2])
            );
        }
    }
}

#[test]
fn diffusion_slope() {
    check_diffusion(&text(Tier::FULL), Tier::FULL);
    check_diffusion(&text(BARE), BARE);
}

negative_control!(
    diffusion_slope,
    "a slope read at the horizon, not the sample's own n, must fail",
    expected = "with the sample's own n",
    check_diffusion(
        &broken(
            Tier::FULL,
            "diffusion_slope(s_C_ty, n_land, params.delta_sync)",
            "diffusion_slope(s_C_ty, landings(params.horizon_steps, params.delta_sync, params.dt_macro), params.delta_sync)"
        ),
        Tier::FULL
    )
);

negative_control!(
    diffusion_n_below_2_control,
    "a validity of n ≥ 1 divides by C_tt(1) = 0",
    expected = "is not NaN",
    check_diffusion(
        &broken(Tier::FULL, "return n >= 2u;", "return n >= 1u;"),
        Tier::FULL
    )
);

#[test]
fn diffusion_n_below_2_control() {
    check_diffusion(&text(NO_FTLE), NO_FTLE);
}

fn check_fractions_filled(text: &str, tier: Tier) {
    let mut cases = Vec::new();
    for (te, td, h) in [
        (0u32, 0u32, 0u32),
        (17, 9, 0),
        (65535, 65535, 0),
        (65535, 65535, 65535),
        (1000, 1000, 1000),
        (3, 7, 1000),
        (333, 65535, 65535),
    ] {
        cases.push(FilledSample {
            times: times(te, td),
            horizon: h,
            ..FilledSample::default()
        });
    }
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        let (te, td, h) = (s.times & 0xFFFF, s.times >> 16, s.horizon);
        for (step, got, name) in [
            (te, o[5], "tm_t_end_fraction"),
            (td, o[6], "tm_t_dmin_fraction"),
        ] {
            if h == 0 {
                assert_eq!(got, 0f32.to_bits(), "{name}({step}, 0) is not 0");
            } else if step == h {
                assert_eq!(
                    got,
                    1f32.to_bits(),
                    "{name}({step}, {h}) is not exactly 1.0"
                );
            } else {
                let want = f64::from(step) / f64::from(h);
                assert!(
                    near(got, want, want, 1),
                    "{name}({step}, {h}) is not step / horizon"
                );
            }
        }
    }
}

#[test]
fn time_fraction() {
    check_fractions_filled(&text(Tier::FULL), Tier::FULL);
    check_fractions_filled(&text(BARE), BARE);
}

negative_control!(
    time_fraction,
    "a fraction without the zero-horizon guard must fail",
    expected = "is not 0",
    check_fractions_filled(
        &broken(
            Tier::FULL,
            "return select(0.0, select(f32(s) / f32(horizon_steps), 1.0, s == horizon_steps), horizon_steps > 0u);",
            "return select(f32(s) / f32(horizon_steps), 1.0, s == horizon_steps);"
        ),
        Tier::FULL
    )
);

/// Hand-computed configurations (integrator dd §3.5, `G = 1`), each `(sample, ΔE, ΔLz)` worked by hand:
/// - A: masses (1, 1, 2), r = (1,0), (−1,0), (0,0), p = (0,1), (0,−1), 0: K = ½ + ½ = 1; r₀₁ = 2, r₀₂ = r₁₂ = 1,
///   V = −(1·1/2 + 1·2/1 + 1·2/1) = −4.5; H = −3.5; L_z = 1·1 + (−1)(−1) = 2. E₀ = −3.25, Lz₀ = 1.5:
///   ΔE = −0.25, ΔLz = 0.5.
/// - B: masses (0.5, 1.5, 1), r = (0,0), (3,0), (0,4), p = (1,0), (0,2), (−1,−2): K = 1/1 + 4/3 + 5/2 = 29/6;
///   r₀₁ = 3, r₀₂ = 4, r₁₂ = 5, V = −(0.75/3 + 0.5/4 + 1.5/5) = −0.675; H = 29/6 − 0.675;
///   L_z = 0 + (3·2 − 0) + (0·(−2) − 4·(−1)) = 10. E₀ = 4, Lz₀ = 10: ΔE = 29/6 − 4.675, ΔLz = 0.
/// - C: A with the momenta reversed: L_z = −2, so with Lz₀ = 1.5, ΔLz = −3.5 (the sign convention xp_y − yp_x).
/// - D: A with masses (2, 2, 4): K = ¼ + ¼ = ½, V = −(4/2 + 8 + 8) = −18, H = −17.5; E₀ = −3.5: ΔE = −14 — the
///   masses are the read's argument.
fn drift_cases() -> Vec<(FilledSample, f64, f64)> {
    let a = FilledSample::default();
    let b = FilledSample {
        r: [[0.0, 0.0], [3.0, 0.0], [0.0, 4.0]],
        p: [[1.0, 0.0], [0.0, 2.0], [-1.0, -2.0]],
        masses: [0.5, 1.5, 1.0],
        e_0: 4.0,
        lz_0: 10.0,
        ..FilledSample::default()
    };
    let c = FilledSample {
        p: [[0.0, -1.0], [0.0, 1.0], [0.0, 0.0]],
        ..FilledSample::default()
    };
    let d = FilledSample {
        masses: [2.0, 2.0, 4.0],
        e_0: -3.5,
        ..FilledSample::default()
    };
    vec![
        (a, -0.25, 0.5),
        (b, 29.0 / 6.0 - 4.675, 0.0),
        (c, -0.25, -3.5),
        (d, -14.0, 0.5),
    ]
}

fn check_drifts_filled(text: &str, tier: Tier) {
    let cases = drift_cases();
    let samples: Vec<FilledSample> = cases.iter().map(|c| c.0).collect();
    for ((s, de, dl), o) in cases.iter().zip(run(text, tier, &samples)) {
        // the f64 reference agrees with the hand values, so the hand values are the formula's
        let (h, hmag) = hamiltonian(s.r, s.p, s.masses);
        let (l, lmag) = lz(s.r, s.p);
        assert!(
            (h - f64::from(s.e_0) - de).abs() < 1e-12 && (l - f64::from(s.lz_0) - dl).abs() < 1e-12
        );
        assert!(
            near(o[12], *de, hmag + f64::from(s.e_0).abs(), 30),
            "energy_drift is {}, not H(r, p) − E_0 = {de} at {}",
            f32::from_bits(o[12]),
            tier_name(tier)
        );
        assert!(
            near(o[13], *dl, lmag + f64::from(s.lz_0).abs(), 8),
            "Lz_drift is {}, not L_z(r, p) − Lz_0 = {dl} at {}",
            f32::from_bits(o[13]),
            tier_name(tier)
        );
    }
}

#[test]
fn current_drift_hand_configurations() {
    for tier in Tier::ALL {
        check_drifts_filled(&text(tier), tier);
    }
}

negative_control!(
    current_drift_hand_configurations,
    "L_z with the opposite sign convention (yp_x − xp_y) must fail",
    expected = "Lz_drift is",
    check_drifts_filled(
        &broken(
            Tier::FULL,
            "(r[0].x * p[0].y - r[0].y * p[0].x)",
            "(r[0].y * p[0].x - r[0].x * p[0].y)"
        ),
        Tier::FULL
    )
);

negative_control!(
    energy_drift_control,
    "H = K + |V| (the potential's sign lost) must fail",
    expected = "energy_drift is",
    check_drifts_filled(
        &broken(Tier::FULL, "return k - v;", "return k + v;"),
        Tier::FULL
    )
);

#[test]
fn energy_drift_control() {
    check_drifts_filled(&text(NO_FTLE), NO_FTLE);
}

/// The winding count ⌊|θ̃|/2π⌋ and sense θ̃ < 0 (payload §5).
fn check_winding(text: &str, tier: Tier) {
    let tau = std::f64::consts::TAU;
    let thetas = [0.25f64, -0.25, 3.5 * tau, -2.5 * tau, 10.25 * tau];
    let cases: Vec<FilledSample> = thetas
        .iter()
        .map(|&t| FilledSample {
            theta: t as f32,
            ..FilledSample::default()
        })
        .collect();
    for (s, o) in cases.iter().zip(run(text, tier, &cases)) {
        let t = f64::from(s.theta);
        assert_eq!(
            o[14],
            (t.abs() / tau).floor() as u32,
            "orbit_count({t}) is not ⌊|θ|/2π⌋"
        );
        assert_eq!(o[15] == 1, t < 0.0, "retrograde({t}) is not θ < 0");
    }
}

#[test]
fn orbit_count_and_retrograde() {
    check_winding(&text(Tier::FULL), Tier::FULL);
}

negative_control!(
    orbit_count_and_retrograde,
    "a winding count of the signed θ must fail",
    expected = "is not ⌊|θ|/2π⌋",
    check_winding(
        &broken(
            Tier::FULL,
            "floor(abs(theta) / 6.2831855)",
            "floor(theta / 6.2831855)"
        ),
        Tier::FULL
    )
);
