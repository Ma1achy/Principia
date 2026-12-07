//! Substep control (dd_integrator §3.3, integrator_contract Part 3 and Part 4). The `N_sub` thresholds are generated
//! per sim key on the host with a pinned pure-software libm, shipped as exact f32 bits and read by constant index:
//! - `nsub_table_host`: the host generator's bits for every configuration of
//!   `fixtures/gates/nsub-table/tables.json` equal the reference script's correctly rounded bits, or, at an entry the
//!   fixture lists, one of its two neighbours and the generator's own rounding; `N_max = L_max + 1` and `N_max = 0`
//!   are refused with the typed error, as are an `r_sub` or `γ_sub` not finite and positive, a table that rises, and a
//!   threshold below `N_max` that is not a normal f32; the packing into `SimUniforms`' rows.
//! - `nsub_default_table_bitwise`: the host generator at the default sim key reproduces the checked-in
//!   build-time table bit for bit.
//! - `nsub_bucket_tree` (the substep law at the unit level): at every threshold, its value and its two f32
//!   neighbours, the generated tree's `N_sub` is the table's own count `min(1 + #{m : d² < THR[m]}, N_max)`;
//!   `d² = THR[n]` is bucket `n`, the f32 below it `n + 1`; `0`, `+∞` and NaN.
//! - `nsub_d2_quantised`: the square's floor at `2⁻⁴⁰`, the closest pair, and the f64 and f32 kernels' agreement on
//!   positions whose f32 casts agree.
//! - `nsub_live_readout`: the live `N_sub` readout; `saturated_sticky`: saturated is sticky and set iff
//!   `N_sub == N_max` occurred; `total_substeps_proxy`: `total_substeps` and its log proxy.
//!
//! parity-tier: L (substep integer)

use kernel::driver::nsub_table::{
    check_table, pack, threshold_bits, threshold_f64, thresholds, NsubConfig, NsubTableError,
};
use kernel::driver::substep::{
    d2_quantised, n_sub, square, NsubThresholds, Quantise, SubstepState,
};
use kernel::generated::nsub_thresholds::{
    DEFAULT_THRESHOLD_BITS, GAMMA_SUB_DEFAULT, NSUB_TABLE_MAX, NSUB_TABLE_ROWS,
    NSUB_THRESHOLD_LEAST, N_MAX_DEFAULT, R_SUB_DEFAULT,
};
use kernel::payload::{sd_saturated, total_substeps_log2};
use validation::negative_control;

const L: usize = NSUB_TABLE_MAX;

fn config(r_sub: f64, gamma_sub: f64, n_max: u32) -> NsubConfig {
    NsubConfig {
        r_sub,
        gamma_sub,
        n_max,
    }
}

fn default_table() -> NsubThresholds {
    thresholds(&NsubConfig::DEFAULT).expect("the default sim key generates")
}

/// The f32 next below / above a positive finite `x`.
fn below(x: f32) -> f32 {
    f32::from_bits(x.to_bits() - 1)
}
fn above(x: f32) -> f32 {
    f32::from_bits(x.to_bits() + 1)
}

// ── The host generator against the independent reference ────────────────────────────────────────────────────────

/// One configuration of the fixture: the sim key, its correctly rounded bits, and its listed exceptions
/// `(n, correctly rounded, other)`.
struct Reference {
    config: NsubConfig,
    bits: Vec<u32>,
    exceptions: Vec<(usize, u32, u32)>,
}

fn hex(v: &serde_json::Value) -> u32 {
    let s = v.as_str().expect("a hex string");
    u32::from_str_radix(s.trim_start_matches("0x"), 16).expect("hex bits")
}

fn references() -> Vec<Reference> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/gates/nsub-table/tables.json"
    );
    let text = std::fs::read_to_string(path).expect("read the nsub-table fixture");
    let doc: serde_json::Value = serde_json::from_str(&text).expect("the fixture is JSON");
    assert_eq!(
        doc["l_max"].as_u64(),
        Some(L as u64),
        "the fixture's l_max is not the register's"
    );
    doc["configs"]
        .as_array()
        .expect("configs")
        .iter()
        .map(|c| Reference {
            config: config(
                c["r_sub"].as_f64().expect("r_sub"),
                c["gamma_sub"].as_f64().expect("gamma_sub"),
                c["n_max"].as_u64().expect("n_max") as u32,
            ),
            bits: c["bits"]
                .as_array()
                .expect("bits")
                .iter()
                .map(hex)
                .collect(),
            exceptions: c["exceptions"]
                .as_array()
                .expect("exceptions")
                .iter()
                .map(|e| {
                    (
                        e["n"].as_u64().expect("n") as usize,
                        hex(&e["correctly_rounded"]),
                        hex(&e["other"]),
                    )
                })
                .collect(),
        })
        .collect()
}

/// The generator's table for `r.config` against `r`: each entry the correctly rounded bits, or, where listed, one of
/// the two neighbours and the generator's own rounding of its f64 value.
fn check_host(r: &Reference) {
    let c = r.config;
    let got = threshold_bits(&c).unwrap_or_else(|e| panic!("{c:?} is refused: {e}"));
    assert_eq!(r.bits.len(), L, "the fixture's table length for {c:?}");
    for n in 1..=L {
        let g = got[n - 1];
        match r.exceptions.iter().find(|e| e.0 == n) {
            Some(&(_, cr, other)) => {
                assert!(
                    g == cr || g == other,
                    "THR[{n}] of {c:?}: {g:#010X} is neither listed neighbour"
                );
                let own = (threshold_f64(c.r_sub, c.gamma_sub, n as u32) as f32).to_bits();
                assert_eq!(g, own, "THR[{n}] of {c:?} is not the generator's own rounding");
            }
            None => assert_eq!(
                g,
                r.bits[n - 1],
                "THR[{n}] of {c:?}: the generator's {g:#010X} is not the fixture's correctly rounded {:#010X}",
                r.bits[n - 1]
            ),
        }
    }
}

#[test]
fn nsub_table_host() {
    let refs = references();
    assert!(refs.len() >= 4, "the fixture holds its configurations");
    let d = NsubConfig::DEFAULT;
    let changed = |f: fn(&NsubConfig) -> bool| refs.iter().any(|r| f(&r.config));
    assert!(
        changed(|c| *c == NsubConfig::DEFAULT),
        "the default is in the fixture"
    );
    assert!(
        changed(|c| c.r_sub != R_SUB_DEFAULT) && changed(|c| c.gamma_sub != GAMMA_SUB_DEFAULT),
        "r_sub and gamma_sub are each changed"
    );
    assert!(
        refs.iter()
            .any(|r| r.config.n_max != d.n_max && !r.config.n_max.is_power_of_two()),
        "a non-power-of-two N_max"
    );
    for r in &refs {
        check_host(r);
    }
}

negative_control!(
    nsub_table_host,
    "a fixture entry one ulp off",
    expected = "is not the fixture's correctly rounded",
    {
        let mut r = references().remove(0);
        r.bits[10] += 1;
        check_host(&r);
    }
);

/// The listed-exception arm: an entry listed with the generator's bits as either neighbour passes; one listed with
/// neither fails.
#[test]
fn nsub_table_host_listed_exception() {
    let mut r = references().remove(0);
    let g = r.bits[4];
    r.bits[4] = g + 1;
    r.exceptions = vec![(5, g + 1, g)];
    check_host(&r);
    r.exceptions = vec![(5, g, g - 1)];
    check_host(&r);
}

negative_control!(
    nsub_table_host_listed_exception,
    "an exception listing neither of the generator's neighbours",
    expected = "is neither listed neighbour",
    {
        let mut r = references().remove(0);
        let g = r.bits[4];
        r.exceptions = vec![(5, g + 1, g + 2)];
        check_host(&r);
    }
);

/// `c` is refused with `want`, whose message names it. Compared by their `Debug` text, so a NaN field compares.
fn check_refused(c: NsubConfig, want: NsubTableError, says: &str) {
    let want_text = format!("{:?}", Err::<(), _>(want));
    assert_eq!(
        format!("{:?}", threshold_bits(&c).map(|_| ())),
        want_text,
        "{c:?} is not refused as {want:?}"
    );
    assert_eq!(
        format!("{:?}", thresholds(&c).map(|_| ())),
        want_text,
        "{c:?} packs though refused"
    );
    let message = want.to_string();
    assert!(
        message.contains(says),
        "{want:?} says `{message}`, not `{says}`"
    );
}

#[test]
fn nsub_table_host_refusals() {
    let l = L as u32;
    let d = NsubConfig::DEFAULT;
    check_refused(
        NsubConfig { n_max: l + 1, ..d },
        NsubTableError::NMaxAboveTable { n_max: l + 1 },
        "N_max 257 is above the threshold table's maximum length, 256",
    );
    check_refused(
        NsubConfig { n_max: 0, ..d },
        NsubTableError::NMaxBelowOne,
        "N_max is 0",
    );
    for n_max in [1, l] {
        assert!(
            threshold_bits(&NsubConfig { n_max, ..d }).is_ok(),
            "N_max {n_max} is refused"
        );
    }
    for r_sub in [0.0, -0.05, f64::NAN, f64::INFINITY] {
        check_refused(
            NsubConfig { r_sub, ..d },
            NsubTableError::RSub { r_sub },
            "is not finite and positive",
        );
    }
    for gamma_sub in [0.0, -1.5, f64::NAN, f64::INFINITY] {
        check_refused(
            NsubConfig { gamma_sub, ..d },
            NsubTableError::GammaSub { gamma_sub },
            "gamma_sub",
        );
    }
    // The least positive r_sub is accepted where no threshold decides (N_max = 1); at N_max = 2, THR[1] = 0 decides.
    assert!(
        threshold_bits(&config(f64::MIN_POSITIVE, 1.5, 1)).is_ok(),
        "a tiny r_sub at N_max 1"
    );
    check_refused(
        config(1e-25, 1.5, 2),
        NsubTableError::OutOfRange { n: 1, bits: 0 },
        "THR[1] 0e0 (bits 0x00000000) decides N_sub and is infinite or below 2^-55",
    );
    // At r_sub 0.05, γ_sub 0.25, THR[55] ≈ 2.99e-17 is the last at or above 2⁻⁵⁵ ≈ 2.78e-17 and THR[56] ≈ 2.58e-17 is
    // below it, normal though it is: N_max 56 is taken, 57 and L_max refused at THR[56], where the square's floor could
    // decide N_sub (the physics review's sim key, THR[200] ≈ 9.8e-22, among them).
    assert!(
        threshold_bits(&config(0.05, 0.25, 56)).is_ok(),
        "N_max 56 at gamma_sub 0.25 is refused"
    );
    let thr56 = (threshold_f64(0.05, 0.25, 56) as f32).to_bits();
    assert_eq!(thr56, 0x23EE_691C, "THR[56] at gamma_sub 0.25");
    for n_max in [57, l] {
        check_refused(
            config(0.05, 0.25, n_max),
            NsubTableError::OutOfRange { n: 56, bits: thr56 },
            "THR[56] 2.5848527e-17 (bits 0x23EE691C) decides N_sub and is infinite or below 2^-55",
        );
    }
    // A large gamma_sub gives equal neighbours, which do not rise.
    assert!(
        threshold_bits(&config(0.05, 1e12, l)).is_ok(),
        "equal thresholds are refused"
    );
}

negative_control!(
    nsub_table_host_refusals,
    "a valid sim key checked as refused",
    expected = "is not refused as",
    check_refused(
        NsubConfig::DEFAULT,
        NsubTableError::NMaxBelowOne,
        "N_max is 0"
    )
);

/// A table of `head` then zeros.
fn table_of(head: &[u32]) -> [u32; L] {
    let mut t = [0; L];
    t[..head.len()].copy_from_slice(head);
    t
}

#[test]
fn nsub_table_host_check_table() {
    let least = NSUB_THRESHOLD_LEAST.to_bits(); // 2⁻⁵⁵, the least deciding threshold
    assert_eq!(least, 0x2400_0000);
    let normal = 0x0080_0000; // 2⁻¹²⁶, the least normal, below it
    let max = 0x7F7F_FFFF;
    let inf = 0x7F80_0000;
    assert_eq!(check_table(&table_of(&[least + 1, least]), 3), Ok(()));
    assert_eq!(
        check_table(&table_of(&[least + 1, least]), 4),
        Err(NsubTableError::OutOfRange { n: 3, bits: 0 })
    );
    assert_eq!(
        check_table(&table_of(&[least, least - 1]), 3),
        Err(NsubTableError::OutOfRange {
            n: 2,
            bits: least - 1
        })
    );
    assert_eq!(
        check_table(&table_of(&[least, normal]), 3),
        Err(NsubTableError::OutOfRange { n: 2, bits: normal })
    );
    assert_eq!(check_table(&table_of(&[least, normal]), 2), Ok(()));
    assert_eq!(check_table(&table_of(&[max, max]), 3), Ok(()));
    assert_eq!(
        check_table(&table_of(&[inf, max]), 2),
        Err(NsubTableError::OutOfRange { n: 1, bits: inf })
    );
    assert_eq!(
        check_table(&table_of(&[least]), L as u32),
        Err(NsubTableError::OutOfRange { n: 2, bits: 0 })
    );
    assert_eq!(
        check_table(&table_of(&[least, least + 1]), 1),
        Err(NsubTableError::Rises { n: 2 })
    );
    let mut rise_last = [least; L];
    rise_last[L - 1] = least + 1;
    assert_eq!(
        check_table(&rise_last, L as u32),
        Err(NsubTableError::Rises { n: L as u32 })
    );
    assert_eq!(check_table(&[least; L], L as u32), Ok(()));
    assert!(NsubTableError::Rises { n: 7 }
        .to_string()
        .contains("rise at THR[7]"));
}

negative_control!(
    nsub_table_host_check_table,
    "a rising table checked as accepted",
    expected = "assertion",
    assert_eq!(check_table(&table_of(&[1, 2]), 1), Ok(()))
);

/// `clamp(⌈(r_sub/√d²)^{γ_sub}⌉, 1, N_max)` in f64, clamped before the cast.
fn specification(c: &NsubConfig, d2: f64) -> u32 {
    (c.r_sub / d2.sqrt())
        .powf(c.gamma_sub)
        .ceil()
        .clamp(1.0, f64::from(c.n_max)) as u32
}

/// For every deciding threshold `THR[n]` of the sim key `c` (`n < N_max`), a pair whose y offset squares to
/// `THR[n]·(1 ∓ 2⁻¹⁵)` and whose x offset is the greatest the square's floor sets to 0 (just under `2⁻⁴⁰`): the tree's
/// `N_sub` over `bits` equals the specification at the pair's `d²` (exact from its f32 positions, in f64) wherever
/// that is more than `2⁻²⁰` from every exact edge. Returns the number of pairs within it, not judged.
fn check_floor(c: &NsubConfig, bits: &[u32; L]) -> u32 {
    let table = pack(bits);
    let dx = f32::from_bits((127 - 41) << 23 | 0x007F_FFFF); // 2⁻⁴⁰(1 − 2⁻²⁴), below the floor
    assert_eq!(square(dx), 0.0, "dx is floored");
    let mut near = 0;
    for n in 1..c.n_max {
        let thr = threshold_f64(c.r_sub, c.gamma_sub, n);
        for side in [-1.0, 1.0] {
            let dy = (thr * (1.0 + side / 32768.0)).sqrt() as f32;
            let r = [[0.0f32, 0.0], [dx, dy], [10.0, 10.0]];
            let d2 = f64::from(dx).powi(2) + f64::from(dy).powi(2);
            if (1..=L as u32).any(|m| {
                let edge = threshold_f64(c.r_sub, c.gamma_sub, m);
                (d2 - edge).abs() <= edge / (1u64 << 20) as f64
            }) {
                near += 1;
                continue;
            }
            assert_eq!(
                n_sub(d2_quantised::<f32>(&r), &table, c.n_max),
                specification(c, d2),
                "{c:?}: at THR[{n}] ({side}), d² {d2:e}: the tree differs from the specification"
            );
        }
    }
    near
}

#[test]
fn nsub_table_host_floor_bound() {
    // Just inside the bound (THR[55] ≥ 2⁻⁵⁵ at γ_sub 0.25), the default, and N_max = L_max.
    for c in [
        config(0.05, 0.25, 56),
        NsubConfig::DEFAULT,
        config(0.05, 1.5, L as u32),
    ] {
        assert_eq!(
            check_floor(&c, &threshold_bits(&c).expect("an accepted sim key")),
            0,
            "{c:?}: a pair is within 2⁻²⁰ of an edge"
        );
    }
}

negative_control!(
    nsub_table_host_floor_bound,
    "the physics review's sim key, r_sub 0.05, γ_sub 0.25, N_max 256, its table made without the refusal: the floor \
     decides N_sub away from every edge",
    expected = "the tree differs from the specification",
    {
        let c = config(0.05, 0.25, L as u32);
        let mut bits = [0u32; L];
        for (i, b) in bits.iter_mut().enumerate() {
            *b = (threshold_f64(c.r_sub, c.gamma_sub, i as u32 + 1) as f32).to_bits();
        }
        check_floor(&c, &bits);
    }
);

/// `t` holds `bits` at `SimUniforms`' layout: `THR[n]` at row `(n − 1)/4`, lane `(n − 1) mod 4`.
fn check_pack(t: &NsubThresholds, bits: &[u32; L]) {
    assert_eq!(t.rows.len(), NSUB_TABLE_ROWS, "the rows");
    for n in 1..=L {
        assert_eq!(
            t.rows[(n - 1) / 4][(n - 1) % 4],
            bits[n - 1],
            "THR[{n}] is not at its row and lane"
        );
    }
}

#[test]
fn nsub_table_host_pack() {
    let bits = threshold_bits(&NsubConfig::DEFAULT).expect("generates");
    check_pack(&pack(&bits), &bits);
    check_pack(&default_table(), &bits);
}

negative_control!(
    nsub_table_host_pack,
    "two lanes swapped",
    expected = "is not at its row and lane",
    {
        let bits = threshold_bits(&NsubConfig::DEFAULT).expect("generates");
        let mut t = pack(&bits);
        let r = t.rows[3];
        t.rows[3] = spirv_std::glam::UVec4::new(r.y, r.x, r.z, r.w);
        check_pack(&t, &bits);
    }
);

// ── The default sim key reproduces the build-time table ─────────────────────────────────────────────────────────

fn check_default(build_time: &[u32; L]) {
    let got = threshold_bits(&NsubConfig::DEFAULT).expect("the default sim key generates");
    for n in 1..=L {
        assert_eq!(
            got[n - 1],
            build_time[n - 1],
            "THR[{n}]: the host generator's bits differ from the build-time table's"
        );
    }
}

#[test]
fn nsub_default_table_bitwise() {
    assert_eq!(
        NsubConfig::DEFAULT,
        config(0.05, 1.5, 64),
        "the default sim key"
    );
    assert_eq!(N_MAX_DEFAULT, 64);
    check_default(&DEFAULT_THRESHOLD_BITS);
}

negative_control!(
    nsub_default_table_bitwise,
    "the build-time table with one bit flipped",
    expected = "differ from the build-time table's",
    {
        let mut t = DEFAULT_THRESHOLD_BITS;
        t[17] ^= 1;
        check_default(&t);
    }
);

// ── The tree, the substep law at the unit level ──────────────────────────────────────────────────────────────────

/// The table's own count: `min(1 + #{m : d2 < THR[m]}, n_max)`.
fn count(bits: &[u32; L], d2: f32, n_max: u32) -> u32 {
    let k = bits.iter().filter(|&&b| d2 < f32::from_bits(b)).count() as u32;
    (k + 1).min(n_max)
}

/// At every threshold, its value and its two neighbours, and at `0`, `+∞`, NaN and the least positive f32, the tree's
/// `N_sub` through `table` is `bits`' count.
fn check_tree(table: &NsubThresholds, bits: &[u32; L], n_max: u32) {
    let mut d2s = vec![0.0, f32::INFINITY, f32::NAN, f32::from_bits(1), f32::MAX];
    for &b in bits {
        let t = f32::from_bits(b);
        d2s.extend([below(t), t, above(t)]);
    }
    for d2 in d2s {
        assert_eq!(
            n_sub(d2, table, n_max),
            count(bits, d2, n_max),
            "the tree at d² {d2:e} (N_max {n_max}) is not the table's count"
        );
    }
}

#[test]
fn nsub_bucket_tree() {
    for n_max in [1, 50, 64, L as u32] {
        let c = NsubConfig {
            n_max,
            ..NsubConfig::DEFAULT
        };
        let bits = threshold_bits(&c).expect("generates");
        check_tree(&pack(&bits), &bits, n_max);
    }
    let bits = threshold_bits(&config(0.02, 1.0, 100)).expect("generates");
    check_tree(&pack(&bits), &bits, 100);
    // Exactly at an edge `d² = THR[n]` is bucket `n`; the f32 below is `n + 1` (the default table strictly decreases).
    let t = default_table();
    let l = L as u32;
    for n in 1..=l {
        let thr = f32::from_bits(DEFAULT_THRESHOLD_BITS[n as usize - 1]);
        assert_eq!(t.bucket(thr), n, "d² = THR[{n}]");
        assert_eq!(t.bucket(below(thr)), n + 1, "d² just below THR[{n}]");
    }
    assert_eq!(t.bucket(0.0), l + 1, "d² = 0");
    assert_eq!(t.bucket(f32::INFINITY), 1, "d² = +∞");
    assert_eq!(t.bucket(f32::NAN), 1, "NaN");
    assert_eq!(n_sub(0.0, &t, 64), 64, "the cap");
}

negative_control!(
    nsub_bucket_tree,
    "a table whose lanes the tree reads in the wrong order",
    expected = "is not the table's count",
    {
        let bits = threshold_bits(&NsubConfig::DEFAULT).expect("generates");
        let mut t = pack(&bits);
        let r = t.rows[5];
        t.rows[5] = spirv_std::glam::UVec4::new(r.w, r.z, r.y, r.x);
        check_tree(&t, &bits, L as u32);
    }
);

// ── The quantised d² ────────────────────────────────────────────────────────────────────────────────────────────

/// `square`'s floor and form, and the closest pair of three.
fn check_d2(sq: fn(f32) -> f32) {
    let floor = f32::from_bits(0x2B80_0000); // 2⁻⁴⁰
    assert_eq!(
        sq(floor),
        f32::from_bits(0x1780_0000),
        "2⁻⁴⁰ squared is 2⁻⁸⁰"
    );
    assert_eq!(sq(-floor), sq(floor), "the square is even");
    assert_eq!(sq(below(floor)), 0.0, "below the floor the square is 0");
    assert_eq!(sq(f32::from_bits(1)), 0.0, "a subnormal's square is 0");
    assert_eq!(sq(3.0), 9.0);
    let x = 1.0 + f32::EPSILON;
    assert!(
        (f64::from(sq(x)) - f64::from(x) * f64::from(x)).abs() <= 2.0 * f64::from(f32::EPSILON),
        "the split product is within an ulp or two of x²"
    );
    assert!(sq(f32::NAN).is_nan());
}

#[test]
fn nsub_d2_quantised() {
    check_d2(square);
    // Each pair closest in turn: pair k is the side opposite body k.
    let far = [[0.0_f32, 0.0], [3.0, 0.0], [0.0, 4.0]];
    assert_eq!(
        d2_quantised(&far),
        9.0,
        "pair 2, bodies 0 and 1, the closest"
    );
    assert_eq!(
        d2_quantised(&[[0.0_f32, 0.0], [3.0, 0.0], [3.0, 2.0]]),
        4.0,
        "pair 0"
    );
    assert_eq!(
        d2_quantised(&[[0.0_f32, 0.0], [5.0, 0.0], [1.0, 1.0]]),
        2.0,
        "pair 1"
    );
    // Off the axes, so each subtraction's operands matter: pair 0 is (0, 2) apart, pair 1 (−3, −2), pair 2 (3, 0).
    assert_eq!(
        d2_quantised(&[[0.0_f32, 1.0], [3.0, 1.0], [3.0, 3.0]]),
        4.0,
        "pair 0 off the axes"
    );
    // The f64 kernel's d² is the f32 kernel's on the f32 casts: positions with detail below f32's resolution.
    let r: [[f64; 2]; 3] = [
        [0.1, -0.2 + 1e-12],
        [0.100_123_456_789, -0.2],
        [5.0 + 1e-13, 5.0],
    ];
    let r32 = r.map(|p| p.map(|x| x as f32));
    assert_eq!(
        d2_quantised(&r).to_bits(),
        d2_quantised(&r32).to_bits(),
        "f64 against f32"
    );
    assert_eq!(0.1_f64.quantise(), 0.1_f32);
    assert_eq!(0.1_f32.quantise(), 0.1_f32);
}

negative_control!(
    nsub_d2_quantised,
    "a plain square, with no floor",
    expected = "below the floor the square is 0",
    check_d2(|x| x * x)
);

// ── The live N_sub readout ──────────────────────────────────────────────────────────────────────────────────────

/// Each macro-step's readout equals the bucket value used for it: `(used, read)` per step.
fn check_readout(steps: &[(u32, u32)]) {
    for (i, &(used, read)) in steps.iter().enumerate() {
        assert_eq!(
            read, used,
            "macro-step {i}: the live N_sub {read} is not the bucket value {used} used"
        );
    }
}

/// A `d²` sequence that walks through buckets, up to the cap and back.
fn walk() -> Vec<f32> {
    let thr = |n: usize| f32::from_bits(DEFAULT_THRESHOLD_BITS[n - 1]);
    vec![
        1.0,
        thr(1),
        below(thr(1)),
        below(thr(7)),
        thr(63),
        below(thr(63)),
        0.0,
        below(thr(20)),
        1.0,
    ]
}

/// Runs `walk` through a record, giving each step's bucket value and readout.
fn readouts(n_max: u32) -> Vec<(u32, u32)> {
    let t = default_table();
    let mut s = SubstepState::default();
    walk()
        .into_iter()
        .map(|d2| {
            let used = s.macro_step(d2, &t, n_max);
            assert_eq!(
                used,
                n_sub(d2, &t, n_max),
                "the macro-step's N_sub is not the bucket's"
            );
            (used, s.live_n_sub)
        })
        .collect()
}

#[test]
fn nsub_live_readout() {
    let steps = readouts(64);
    let used: Vec<u32> = steps.iter().map(|s| s.0).collect();
    assert_eq!(used, [1, 1, 2, 8, 63, 64, 64, 21, 1], "the walk's buckets");
    check_readout(&steps);
}

negative_control!(
    nsub_live_readout,
    "a readout one macro-step late",
    expected = "is not the bucket value",
    {
        let steps = readouts(64);
        let late: Vec<(u32, u32)> = steps
            .iter()
            .enumerate()
            .map(|(i, s)| (s.0, if i == 0 { s.1 } else { steps[i - 1].1 }))
            .collect();
        check_readout(&late);
    }
);

// ── Saturated is sticky and set iff N_sub == N_max occurred ─────────────────────────────────────────────────────

/// Per step `(N_sub, saturated)`: the flag is set exactly from the first step at `n_max` on.
fn check_sticky(steps: &[(u32, bool)], n_max: u32) {
    let mut seen = false;
    for (i, &(n, flag)) in steps.iter().enumerate() {
        seen |= n == n_max;
        assert_eq!(
            flag, seen,
            "macro-step {i} (N_sub {n}, N_max {n_max}): saturated is {flag}"
        );
    }
}

/// `d2s` through a record at `n_max`: each step's `N_sub` and `saturated`.
fn flags(d2s: &[f32], n_max: u32) -> Vec<(u32, bool)> {
    let t = default_table();
    let mut s = SubstepState::default();
    d2s.iter()
        .map(|&d2| (s.macro_step(d2, &t, n_max), s.saturated))
        .collect()
}

#[test]
fn saturated_sticky() {
    let thr = |n: usize| f32::from_bits(DEFAULT_THRESHOLD_BITS[n - 1]);
    // Hits the cap of 64 once, then relaxes.
    let once = flags(&[1.0, thr(63), below(thr(63)), thr(10), 1.0], 64);
    assert_eq!(
        once,
        [(1, false), (63, false), (64, true), (10, true), (1, true)]
    );
    check_sticky(&once, 64);
    // N_max = 50, not a power of two: set exactly when N_sub reaches 50, not at 49 nor at a power of two.
    let fifty = flags(&[below(thr(31)), below(thr(48)), below(thr(49)), 1.0], 50);
    assert_eq!(fifty, [(32, false), (49, false), (50, true), (1, true)]);
    check_sticky(&fifty, 50);
    // The descriptor bit: bit 5 of packed_a, every other bit kept.
    let mut s = SubstepState::default();
    let t = default_table();
    assert!(!sd_saturated(s.packed_a(0)));
    assert_eq!(
        s.packed_a(0xFFFF_FFFF),
        0xFFFF_FFDF,
        "an unsaturated run clears bit 5 only"
    );
    s.macro_step(0.0, &t, 50);
    s.macro_step(1.0, &t, 50);
    assert!(sd_saturated(s.packed_a(0)), "a saturated run sets bit 5");
    assert_eq!(s.packed_a(0), 1 << 5, "bit 5 alone");
}

negative_control!(
    saturated_sticky,
    "a flag that clears when the cap relaxes",
    expected = "saturated is false",
    check_sticky(&[(64, true), (1, false)], 64)
);

// ── total_substeps and its log proxy ────────────────────────────────────────────────────────────────────────────

/// `⌊log₂ t⌋` by halving, 0 for `t ≤ 1`.
fn floor_log2(mut t: u32) -> u32 {
    let mut k = 0;
    while t > 1 {
        t /= 2;
        k += 1;
    }
    k
}

/// `proxy` is `⌊log₂⌋` at every power of two and its neighbours, and 0 at 0 and 1.
fn check_proxy(proxy: fn(u32) -> u32) {
    assert_eq!(proxy(0), 0, "the proxy of 0");
    assert_eq!(proxy(1), 0, "the proxy of 1");
    for k in 1..32 {
        let p = 1u32 << k;
        for t in [p - 1, p, p + 1] {
            assert_eq!(proxy(t), floor_log2(t), "the proxy of {t}");
        }
    }
    assert_eq!(proxy(u32::MAX), 31, "the proxy of u32::MAX");
}

/// `n_subs` through a record at `N_max = L_max`, giving the exact total and the checks on it.
fn total_of(d2s: &[f32]) -> (u32, u64) {
    let t = default_table();
    let mut s = SubstepState::default();
    let mut sum = 0u64;
    for &d2 in d2s {
        sum += u64::from(s.macro_step(d2, &t, L as u32));
    }
    (s.total_substeps, sum)
}

#[test]
fn total_substeps_proxy() {
    check_proxy(total_substeps_log2);
    let thr = |n: usize| f32::from_bits(DEFAULT_THRESHOLD_BITS[n - 1]);
    // 4 × 256 = 1024, a power of two, and its neighbours 1023 = 3 × 256 + 255 and 1025 = 1024 + 1.
    for (d2s, want, log) in [
        (vec![0.0; 4], 1024, 10),
        (vec![0.0, 0.0, 0.0, thr(255)], 1023, 9),
        (vec![0.0, 0.0, 0.0, 0.0, 1.0], 1025, 10),
        (vec![], 0, 0),
        (vec![1.0], 1, 0),
    ] {
        let (total, sum) = total_of(&d2s);
        assert_eq!(u64::from(total), sum, "total_substeps is Σ N_sub");
        assert_eq!(total, want);
        assert_eq!(total_substeps_log2(total), log, "the proxy of {total}");
    }
    // The largest run the table allows, 65535 macro-steps at N_max = L_max, fits the u32 exactly.
    let mut s = SubstepState::default();
    let t = default_table();
    for _ in 0..65535 {
        s.macro_step(0.0, &t, L as u32);
    }
    assert_eq!(u64::from(s.total_substeps), 65535 * L as u64);
}

negative_control!(
    total_substeps_proxy,
    "a proxy one above ⌊log₂⌋",
    expected = "the proxy of",
    check_proxy(|t| 32 - t.leading_zeros())
);

/// The substep table and the substep count, written from their specification, not from the
/// implementation:
/// - The host generator (`nsub_table_host_*`): each threshold the host generator emits, for every configuration of
///   `fixtures/gates/nsub-table/tables.json` and for drawn sim keys, is the f32 nearest the exact
///   `(r_sub·n^{−1/γ_sub})²`, decided by an oracle of this file's own in exact rational arithmetic (no f64, no libm, no
///   Python): `γ_sub = a/b` in lowest terms, the exact threshold `x` is the positive root of `x^a = r_sub^{2a}/n^{2b}`, so
///   an f32 `t` is its correct rounding iff the `a`-th powers of the midpoints either side of `t` bracket that rational.
///   The fixture's own bits are checked against the same oracle, so the reference script is checked too. Where the
///   generator's f64 path may legitimately round to the other side (the specification's listed exceptions), only
///   an exact value within a few f64 ulps of an f32 rounding tie is admitted. `N_max = L_max + 1`, `N_max = 0` and
///   `u32::MAX` are refused with the typed error; `N_max = 1` and `N_max = L_max` are taken, and the table is the same
///   for every accepted `N_max` (never truncated).
/// - The default table (`nsub_default_table_bitwise`): at `r_sub = 0.05`, `γ_sub = 1.5`, `N_max = 64` the host
///   generator reproduces the checked-in build-time table bit for bit, and that table is the oracle's.
/// - The substep count (`nsub_bucket_*`): `N_sub` equals the specification
///   `clamp(⌈(r_sub/r_min)^{γ_sub}⌉, 1, N_max)`, evaluated exactly (`⌈y⌉ > n` iff `(r_sub²/d²)^a > n^{2b}`), for every
///   `d²` sampled at and straddling every edge and drawn across the range, at the default sim key and at sim keys with
///   `r_sub`, `γ_sub` and `N_max` each changed (a non-power-of-two `N_max` among them); the only `d²` where it may
///   differ are the edges themselves, an f32 threshold rounded below its exact edge, where the f32 rounding of `THR[n]`
///   decides. The CPU-f64 and CPU-f32 legs take the same `d²`, bit for bit, so the same `N_sub` (0 forks); domain:
///   identical inputs per macro-step (pitfalls §10), not a trajectory. Control: the default table under a changed
///   `r_sub` or `γ_sub` fails the specification.
/// - The substep count at positions under the square's floor (`nsub_bucket_floor_pairs_*`): the specification is on
///   the closest approach of the f32 positions, so a pair one of whose axis offsets the quantised `d²`'s floor sets to
///   0 (an axis square below `2⁻⁸⁰`; dd_integrator §3.3) still takes the specification's `N_sub`, judged in exact
///   arithmetic, at `2⁻¹⁹` either side of every deciding threshold of every sim key the generator accepts, across
///   `r_sub`, `γ_sub` down to 1/4 and `N_max` up to `L_max`. A sim key it refuses is refused with the typed error
///   naming a deciding threshold, never a truncated table. Control: a sim key's correctly rounded table whose deciding
///   thresholds fall far below the floor's reach fails the specification at such a pair.
/// - The maximum length (`nsub_table_max_bounds`): the refusal bound is the table's length, the table takes
///   `4·L_max` bytes in 16-byte rows, and `horizon_steps × N_max ≤ 2³² − 1` holds at `L_max`.
/// - The live readout (`nsub_live_readout`), the sticky saturated bit (`saturated_sticky`), and
///   `total_substeps` with its log proxy (`total_substeps_proxy`).
mod substep_table {
    use num_bigint::BigInt;
    use num_rational::BigRational;

    use kernel::driver::nsub_table::{
        pack, threshold_bits, threshold_f64, thresholds, NsubConfig, NsubTableError,
    };
    use kernel::driver::substep::{d2_quantised, n_sub, NsubThresholds, SubstepState};
    use kernel::generated::nsub_thresholds::{
        DEFAULT_THRESHOLD_BITS, GAMMA_SUB_DEFAULT, NSUB_TABLE_MAX, NSUB_TABLE_ROWS, N_MAX_DEFAULT,
        R_SUB_DEFAULT,
    };
    use kernel::payload::{sd_saturated, total_substeps_log2};
    use validation::negative_control;

    const L: usize = NSUB_TABLE_MAX;

    fn cfg(r_sub: f64, gamma_sub: f64, n_max: u32) -> NsubConfig {
        NsubConfig {
            r_sub,
            gamma_sub,
            n_max,
        }
    }

    // ── Exact arithmetic: the oracle ────────────────────────────────────────────────────────────────────────────────

    /// The exact value of a finite f64.
    fn exact64(x: f64) -> BigRational {
        assert!(x.is_finite());
        let bits = x.to_bits();
        let neg = bits >> 63 == 1;
        let e = ((bits >> 52) & 0x7FF) as i32;
        let f = bits & ((1u64 << 52) - 1);
        let (m, p) = if e == 0 {
            (f, -1074)
        } else {
            (f | (1u64 << 52), e - 1075)
        };
        let m = BigInt::from(if neg { -(m as i128) } else { m as i128 });
        scale2(BigRational::from_integer(m), p)
    }

    /// The exact value of a finite f32.
    fn exact32(x: f32) -> BigRational {
        exact64(f64::from(x))
    }

    /// `v · 2^p`.
    fn scale2(v: BigRational, p: i32) -> BigRational {
        let two = BigInt::from(1) << p.unsigned_abs() as usize;
        if p >= 0 {
            v * BigRational::from_integer(two)
        } else {
            v / BigRational::from_integer(two)
        }
    }

    fn powr(v: &BigRational, k: u32) -> BigRational {
        let mut out = BigRational::from_integer(BigInt::from(1));
        for _ in 0..k {
            out *= v;
        }
        out
    }

    fn int(n: u64) -> BigRational {
        BigRational::from_integer(BigInt::from(n))
    }

    /// `γ_sub` as `a/b` in lowest terms, from its exact f64 value (small `a`, `b` only).
    fn gamma_ratio(gamma_sub: f64) -> (u32, u32) {
        let g = exact64(gamma_sub);
        let (a, b) = (g.numer().clone(), g.denom().clone());
        let a: u32 = a.try_into().expect("γ_sub's numerator is small");
        let b: u32 = b.try_into().expect("γ_sub's denominator is small");
        assert!(a <= 12 && b <= 64, "γ_sub {gamma_sub} is not a small ratio");
        (a, b)
    }

    /// The exact substep law of a sim key, at its f64 inputs as the generator receives them.
    struct Law {
        r2: BigRational,
        a: u32,
        b: u32,
        r_sub: f64,
        gamma_sub: f64,
    }

    impl Law {
        fn new(r_sub: f64, gamma_sub: f64) -> Law {
            let (a, b) = gamma_ratio(gamma_sub);
            let r = exact64(r_sub);
            Law {
                r2: &r * &r,
                a,
                b,
                r_sub,
                gamma_sub,
            }
        }

        /// `R_n = x_n^a`, `x_n = (r_sub·n^{−1/γ_sub})²` the exact edge: `r_sub^{2a}/n^{2b}`.
        fn edge_pow(&self, n: u32) -> BigRational {
            powr(&self.r2, self.a) / powr(&int(u64::from(n)), 2 * self.b)
        }

        /// The f32 nearest the exact edge `n` (ties to even), searched from a rough start by bracketing the root with the
        /// `a`-th powers of the f32 midpoints.
        fn correct_bits(&self, n: u32) -> u32 {
            let target = self.edge_pow(n);
            let rough = (self.r_sub * f64::from(n).powf(-1.0 / self.gamma_sub)).powi(2) as f32;
            let mut c = rough.to_bits();
            for _ in 0..64 {
                let lo = powr(&mid(c - 1, c), self.a);
                let hi = powr(&mid(c, c + 1), self.a);
                if target < lo {
                    c -= 1;
                } else if target > hi {
                    c += 1;
                } else if target == lo {
                    return if c.is_multiple_of(2) { c } else { c - 1 };
                } else if target == hi {
                    return if c.is_multiple_of(2) { c } else { c + 1 };
                } else {
                    return c;
                }
            }
            panic!("the oracle did not converge at n = {n}");
        }

        /// Whether the exact edge `n` is within `ulps64` f64 ulps (relative `ulps64·2⁻⁵²`) of the f32 rounding tie between
        /// `c` and its neighbour `other`: where an f64 evaluation off by that much may round to either f32.
        fn near_tie(&self, n: u32, c: u32, other: u32, ulps64: u32) -> bool {
            let m = mid(c.min(other), c.max(other));
            let eps = BigRational::new(BigInt::from(ulps64), BigInt::from(1u64 << 52));
            let one = int(1);
            let lo = powr(&(&m * (&one - &eps)), self.a);
            let hi = powr(&(&m * (&one + &eps)), self.a);
            let t = self.edge_pow(n);
            lo <= t && t <= hi
        }

        /// The specification at the f32 `d2 > 0`: `clamp(⌈(r_sub/√d²)^{γ_sub}⌉, 1, n_max)`, exactly. With
        /// `y = (r_sub²/d²)^{a/(2b)}`, `⌈y⌉ = 1 + #{n ≥ 1 : y > n}` and `y > n` iff `(r_sub²/d²)^a > n^{2b}`, monotone in `n`.
        fn spec(&self, d2: f32, n_max: u32) -> u32 {
            if d2 == 0.0 {
                return n_max;
            }
            if d2.is_infinite() {
                return 1;
            }
            self.spec_at(&exact32(d2), n_max)
        }

        /// The specification at the exact `d2 > 0`.
        fn spec_at(&self, d2: &BigRational, n_max: u32) -> u32 {
            let ya = powr(&(&self.r2 / d2), self.a);
            let above = |n: u32| ya > powr(&int(u64::from(n)), 2 * self.b);
            // The largest k in 0 … n_max − 1 with y > k (k = 0 always holds), by bisection.
            let (mut lo, mut hi) = (0u32, n_max - 1);
            while lo < hi {
                let m = lo + (hi - lo).div_ceil(2);
                if above(m) {
                    lo = m;
                } else {
                    hi = m - 1;
                }
            }
            (lo + 1).min(n_max)
        }

        /// Whether the f32 `t` lies below the exact edge `n`.
        fn below_edge(&self, t: f32, n: u32) -> bool {
            powr(&exact32(t), self.a) < self.edge_pow(n)
        }
    }

    /// The exact midpoint of the f32s with bits `x` and `y`.
    fn mid(x: u32, y: u32) -> BigRational {
        (exact32(f32::from_bits(x)) + exact32(f32::from_bits(y))) / int(2)
    }

    // ── the host generator against the exact oracle and the fixture ────────────────────────────────────────────────

    struct FixtureConfig {
        config: NsubConfig,
        bits: Vec<u32>,
        listed: Vec<usize>,
    }

    fn fixture() -> Vec<FixtureConfig> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/gates/nsub-table/tables.json"
        );
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("read the fixture"))
                .expect("the fixture is JSON");
        assert_eq!(v["l_max"].as_u64(), Some(L as u64), "the fixture's l_max");
        let hex = |s: &serde_json::Value| {
            u32::from_str_radix(
                s.as_str().expect("a hex string").trim_start_matches("0x"),
                16,
            )
            .expect("hex")
        };
        v["configs"]
            .as_array()
            .expect("configs")
            .iter()
            .map(|c| FixtureConfig {
                config: cfg(
                    c["r_sub"].as_f64().expect("r_sub"),
                    c["gamma_sub"].as_f64().expect("gamma_sub"),
                    c["n_max"].as_u64().expect("n_max") as u32,
                ),
                bits: c["bits"]
                    .as_array()
                    .expect("bits")
                    .iter()
                    .map(hex)
                    .collect(),
                listed: c["exceptions"]
                    .as_array()
                    .expect("exceptions")
                    .iter()
                    .map(|e| e["n"].as_u64().expect("n") as usize)
                    .collect(),
            })
            .collect()
    }

    /// The f64 ulps of the generator's admitted error band: an f64 evaluation of `(r_sub·n^{−1/γ})²` in four rounded
    /// steps errs by at most `ln n/γ + 3.5` f64 ulps (the rounded exponent amplified by `ln n/γ`, `pow`'s sub-ulp error, the
    /// product, the square, its rounding); at `n = L_max = 256` and the least `γ` drawn here, 0.5, that is 14.6, doubled
    /// and rounded up to 32. Only an entry this close to an f32 tie may round to the other side.
    const TIE_BAND_F64_ULPS: u32 = 32;

    /// `bits` (THR[1..=L]) are, entry for entry, the oracle's correctly rounded bits; an entry in `listed` may instead be
    /// the other neighbour, and only where the exact value is within the tie band.
    fn check_against_oracle(what: &str, c: &NsubConfig, bits: &[u32], listed: &[usize]) {
        assert_eq!(bits.len(), L, "{what}: {} entries, not L_max", bits.len());
        let law = Law::new(c.r_sub, c.gamma_sub);
        for (i, &got) in bits.iter().enumerate() {
            let n = i as u32 + 1;
            let want = law.correct_bits(n);
            if got == want {
                continue;
            }
            let neighbour = got == want + 1 || got == want - 1;
            assert!(
            listed.contains(&(i + 1)) && neighbour && law.near_tie(n, want, got, TIE_BAND_F64_ULPS),
            "{what}: THR[{n}] at r_sub {} γ_sub {} is {got:#010X}, not the correctly rounded {want:#010X}",
            c.r_sub,
            c.gamma_sub
        );
        }
    }

    /// The fixture's bits and the generator's both match the oracle for every configuration of the fixture, and the
    /// fixture holds the default and `r_sub`, `γ_sub` and `N_max` each changed, a non-power-of-two `N_max` among them.
    fn check_fixture(configs: &[FixtureConfig]) {
        let d = NsubConfig::DEFAULT;
        let has = |p: &dyn Fn(&NsubConfig) -> bool| configs.iter().any(|f| p(&f.config));
        assert!(has(&|c| *c == d), "the fixture lacks the default sim key");
        assert!(
            has(&|c| c.r_sub != d.r_sub && c.gamma_sub == d.gamma_sub && c.n_max == d.n_max),
            "the fixture lacks r_sub changed alone"
        );
        assert!(
            has(&|c| c.r_sub == d.r_sub && c.gamma_sub != d.gamma_sub && c.n_max == d.n_max),
            "the fixture lacks gamma_sub changed alone"
        );
        assert!(
            has(&|c| c.r_sub == d.r_sub
                && c.gamma_sub == d.gamma_sub
                && c.n_max != d.n_max
                && !c.n_max.is_power_of_two()),
            "the fixture lacks a non-power-of-two N_max changed alone"
        );
        for f in configs {
            check_against_oracle("the fixture", &f.config, &f.bits, &f.listed);
            let got = threshold_bits(&f.config).expect("a fixture configuration generates");
            check_against_oracle("the generator", &f.config, &got, &f.listed);
            // A listed entry is still the generator's own rounding of an f64 value: one of the two neighbours.
            for (i, (&g, &w)) in got.iter().zip(&f.bits).enumerate() {
                if !f.listed.contains(&(i + 1)) {
                    assert_eq!(g, w, "the generator's THR[{}] is not the fixture's", i + 1);
                }
            }
        }
    }

    #[test]
    fn nsub_table_host_correctly_rounded() {
        check_fixture(&fixture());
    }

    negative_control!(
        nsub_table_host_correctly_rounded,
        "a fixture entry one ulp off fails the oracle ('s control)",
        expected = "not the correctly rounded",
        {
            let mut f = fixture();
            f[1].bits[37] += 1;
            check_fixture(&f);
        }
    );

    /// Drawn sim keys beyond the fixture: `r_sub` across four decades and `γ_sub = a/b`, small ratios around the default.
    fn check_drawn(generate: fn(&NsubConfig) -> Result<[u32; L], NsubTableError>) {
        let gammas = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0];
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        for k in 0..24 {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let u = (s >> 11) as f64 / (1u64 << 53) as f64;
            let r_sub = 10f64.powf(-3.0 + 3.0 * u);
            let gamma_sub = gammas[k % gammas.len()];
            let c = cfg(r_sub, gamma_sub, 64);
            let Ok(bits) = generate(&c) else {
                // A sim key whose deciding thresholds the square's floor could reach may be refused; none drawn here is.
                panic!("the drawn sim key r_sub {r_sub} γ_sub {gamma_sub} is refused");
            };
            // Any entry off the correct rounding must be at a tie; admit it as listed and let the band decide.
            let all: Vec<usize> = (1..=L).collect();
            check_against_oracle("the generator (drawn)", &c, &bits, &all);
        }
    }

    #[test]
    fn nsub_table_host_drawn_sim_keys() {
        check_drawn(threshold_bits);
    }

    negative_control!(
    nsub_table_host_drawn_sim_keys,
    "a generator through a single-precision pow, rounding before the square, is not correctly rounded",
    expected = "not the correctly rounded",
    {
        fn f32_path(c: &NsubConfig) -> Result<[u32; L], NsubTableError> {
            let mut out = [0u32; L];
            for (i, b) in out.iter_mut().enumerate() {
                let s = (c.r_sub as f32) * ((i + 1) as f32).powf(-1.0 / c.gamma_sub as f32);
                *b = (s * s).to_bits();
            }
            Ok(out)
        }
        check_drawn(f32_path);
    }
);

    fn check_refusals(at: u32, want: Result<(), NsubTableError>) {
        let got = threshold_bits(&cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, at)).map(|_| ());
        assert_eq!(got, want, "N_max {at}: {got:?}, wanted {want:?}");
    }

    #[test]
    fn nsub_table_host_refusals() {
        let l = L as u32;
        check_refusals(0, Err(NsubTableError::NMaxBelowOne));
        check_refusals(l + 1, Err(NsubTableError::NMaxAboveTable { n_max: l + 1 }));
        check_refusals(
            u32::MAX,
            Err(NsubTableError::NMaxAboveTable { n_max: u32::MAX }),
        );
        check_refusals(1, Ok(()));
        check_refusals(l, Ok(()));
        // Never truncated: every accepted N_max gets the whole table, the same one.
        let full =
            threshold_bits(&cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, l)).expect("L_max is taken");
        for n_max in [1, 2, 7, 50, 64, 100, 255] {
            let t = threshold_bits(&cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, n_max)).expect("taken");
            assert_eq!(
                t, full,
                "the table at N_max {n_max} is not the table at L_max"
            );
        }
    }

    negative_control!(
        nsub_table_host_refusals,
        "N_max = L_max is not refused, so expecting its refusal fails",
        expected = "wanted Err(NMaxAboveTable",
        check_refusals(
            NSUB_TABLE_MAX as u32,
            Err(NsubTableError::NMaxAboveTable {
                n_max: NSUB_TABLE_MAX as u32
            })
        )
    );

    // ── the default sim key reproduces the build-time table ─────────────────────────────────────────────────────────

    fn check_default(build_time: &[u32; L]) {
        assert_eq!(
            (R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, N_MAX_DEFAULT),
            (0.05, 1.5, 64),
            "the default sim key"
        );
        let host = threshold_bits(&cfg(0.05, 1.5, 64)).expect("the default generates");
        for (i, (h, b)) in host.iter().zip(build_time).enumerate() {
            assert_eq!(
                h,
                b,
                "THR[{}]: the host {h:#010X}, the build-time table {b:#010X}",
                i + 1
            );
        }
        check_against_oracle(
            "the build-time table",
            &NsubConfig::DEFAULT,
            build_time,
            &[],
        );
    }

    #[test]
    fn nsub_default_table_bitwise() {
        check_default(&DEFAULT_THRESHOLD_BITS);
    }

    negative_control!(
        nsub_default_table_bitwise,
        "the build-time table with one bit flipped in its first 64 entries fails ('s control)",
        expected = "the build-time table 0x",
        {
            let mut t = DEFAULT_THRESHOLD_BITS;
            t[41] ^= 1 << 3;
            check_default(&t);
        }
    );

    // ── the tree against the exact specification; the two legs ─────────────────────────────────────────────────────

    /// The sim keys: the default, and `r_sub`, `γ_sub` and `N_max` each changed (50 and 7 not powers of two), and all
    /// three changed.
    fn sim_keys() -> Vec<NsubConfig> {
        vec![
            cfg(0.05, 1.5, 64),
            cfg(0.08, 1.5, 64),
            cfg(0.05, 2.0, 64),
            cfg(0.05, 1.5, 50),
            cfg(0.05, 1.5, NSUB_TABLE_MAX as u32),
            cfg(0.02, 1.0, 100),
            cfg(0.1, 3.0, 7),
            cfg(0.3, 1.25, 33),
        ]
    }

    /// `d²` at and either side (±1, ±2 ulps) of every threshold of `bits`, plus 0, `+∞` and a log-uniform spread from a
    /// sixteenth of the least threshold to sixteen times the greatest.
    fn samples(bits: &[u32; L]) -> Vec<f32> {
        let mut out = vec![0.0, f32::INFINITY];
        for &b in bits {
            for d in [-2i64, -1, 0, 1, 2] {
                out.push(f32::from_bits((i64::from(b) + d) as u32));
            }
        }
        let lo = (f64::from(f32::from_bits(bits[L - 1])) / 16.0).log2();
        let hi = (f64::from(f32::from_bits(bits[0])) * 16.0).log2();
        for i in 0..512 {
            out.push((lo + (hi - lo) * (f64::from(i) + 0.5) / 512.0).exp2() as f32);
        }
        out
    }

    /// At every `d2`, the tree over `table` (generated from `table_key`) under the sim key `key` equals the exact
    /// specification of `key`, except at an f32 threshold below its exact edge, the one `d²` where the threshold's
    /// rounding decides.
    fn check_spec(key: &NsubConfig, table: &NsubThresholds, bits: &[u32; L], d2s: &[f32]) {
        let law = Law::new(key.r_sub, key.gamma_sub);
        for &d2 in d2s {
            let got = n_sub(d2, table, key.n_max);
            let want = law.spec(d2, key.n_max);
            if got == want {
                continue;
            }
            let edge = bits
                .iter()
                .take(key.n_max as usize - 1)
                .position(|&b| b == d2.to_bits())
                .map(|i| i as u32 + 1);
            let excused = edge.is_some_and(|n| law.below_edge(d2, n) && got == n && want == n + 1);
            assert!(
                excused,
                "r_sub {} γ_sub {} N_max {}: at d² {d2:e} N_sub is {got}, the specification {want}",
                key.r_sub, key.gamma_sub, key.n_max
            );
        }
    }

    #[test]
    fn nsub_bucket_matches_the_exact_specification() {
        for key in sim_keys() {
            let bits = threshold_bits(&key).expect("the sim key generates");
            let table = thresholds(&key).expect("the sim key generates");
            check_spec(&key, &table, &bits, &samples(&bits));
            validation::prop::run(&proptest::num::f32::POSITIVE, |d2| {
                check_spec(&key, &table, &bits, &[d2]);
                Ok(())
            });
        }
    }

    negative_control!(
        nsub_bucket_matches_the_exact_specification,
        "the default table used under r_sub 0.08 fails the specification ('s control)",
        expected = "the specification",
        {
            let key = cfg(0.08, 1.5, 64);
            let bits = DEFAULT_THRESHOLD_BITS;
            let table = thresholds(&NsubConfig::DEFAULT).expect("default");
            check_spec(&key, &table, &bits, &samples(&bits));
        }
    );

    mod gamma_control {
        use super::*;
        negative_control!(
            nsub_bucket_matches_the_exact_specification,
            "the default table used under gamma_sub 2 fails the specification ('s control)",
            expected = "the specification",
            {
                let key = cfg(0.05, 2.0, 64);
                let bits = DEFAULT_THRESHOLD_BITS;
                let table = thresholds(&NsubConfig::DEFAULT).expect("default");
                check_spec(&key, &table, &bits, &samples(&bits));
            }
        );
    }

    /// The relative error the position-quantised `d²` may carry against the exact squared separation of the f32
    /// positions: one subtraction, one square, one addition, each rounded once (dd_integrator §3.3), `≤ 4·2⁻²⁴` to first
    /// order; doubled for the second-order terms.
    const D2_REL: f64 = 8.0 / (1u64 << 24) as f64;

    /// The positions `r` (f64) and their f32 casts give the same `d²` bits and so the same `N_sub` on the two legs; the
    /// `d²` is the closest pair's (to [`D2_REL`]), and the same under any order of the bodies.
    fn check_legs(
        leg64: fn(&[[f64; 2]; 3]) -> f32,
        r: &[[f64; 2]; 3],
        table: &NsubThresholds,
        n_max: u32,
    ) {
        let r32 = r.map(|p| p.map(|x| x as f32));
        let a = leg64(r);
        let b = d2_quantised::<f32>(&r32);
        assert_eq!(
            a.to_bits(),
            b.to_bits(),
            "fork: d² f64 leg {a:e}, f32 leg {b:e} at {r:?}"
        );
        assert_eq!(
            n_sub(a, table, n_max),
            n_sub(b, table, n_max),
            "fork in N_sub at {r:?}"
        );
        let q = r32.map(|p| p.map(exact32));
        let pair = |i: usize, j: usize| {
            let dx = &q[i][0] - &q[j][0];
            let dy = &q[i][1] - &q[j][1];
            &dx * &dx + &dy * &dy
        };
        let exact = [pair(0, 1), pair(1, 2), pair(2, 0)]
            .into_iter()
            .min()
            .expect("three pairs");
        let diff = (exact32(a) - &exact) / &exact;
        let rel = if diff < int(0) { -diff } else { diff };
        let bound = exact64(D2_REL);
        assert!(rel <= bound, "d² {a:e} is not the closest pair's at {r:?}");
        for p in [[1, 0, 2], [2, 1, 0], [0, 2, 1], [1, 2, 0], [2, 0, 1]] {
            let s = [r32[p[0]], r32[p[1]], r32[p[2]]];
            assert_eq!(
                d2_quantised::<f32>(&s).to_bits(),
                b.to_bits(),
                "d² depends on the bodies' order at {r:?}"
            );
        }
    }

    /// Position triples whose closest pair straddles every threshold of the default table: the pair `√THR[n]·(1 + δ)`
    /// apart for `δ` in a few f32 ulps either side, at drawn origins and angles, the closest pair cycled among the three.
    fn straddling_triples(bits: &[u32; L]) -> Vec<[[f64; 2]; 3]> {
        let mut out = Vec::new();
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        let mut unit = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64
        };
        for (i, &b) in bits.iter().enumerate() {
            for d in [-3.0, -1.0, 0.0, 1.0, 3.0] {
                let sep =
                    f64::from(f32::from_bits(b)).sqrt() * (1.0 + d * f64::EPSILON * 2f64.powi(29));
                let (x0, y0, th) = (
                    2.0 * unit() - 1.0,
                    2.0 * unit() - 1.0,
                    std::f64::consts::TAU * unit(),
                );
                let p = [x0, y0];
                let q = [x0 + sep * th.cos(), y0 + sep * th.sin()];
                let far = [x0 + 3.0, y0 - 2.0];
                out.push(match i % 3 {
                    0 => [p, q, far],
                    1 => [far, p, q],
                    _ => [q, far, p],
                });
            }
        }
        out
    }

    #[test]
    fn nsub_bucket_two_legs_no_fork() {
        for key in sim_keys() {
            let bits = threshold_bits(&key).expect("generates");
            let table = thresholds(&key).expect("generates");
            for r in straddling_triples(&bits) {
                check_legs(d2_quantised::<f64>, &r, &table, key.n_max);
            }
        }
    }

    negative_control!(
    nsub_bucket_two_legs_no_fork,
    "an f64 leg that forms d² from the f64 positions and casts it last, not from f32 positions, forks from the f32 leg",
    expected = "fork: d²",
    {
        fn unquantised(r: &[[f64; 2]; 3]) -> f32 {
            let d = |a: [f64; 2], b: [f64; 2]| (b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2);
            d(r[1], r[2]).min(d(r[2], r[0])).min(d(r[0], r[1])) as f32
        }
        let table = thresholds(&NsubConfig::DEFAULT).expect("default");
        for r in straddling_triples(&DEFAULT_THRESHOLD_BITS) {
            check_legs(unquantised, &r, &table, 64);
        }
    }
);

    // ── pairs under the square's floor ──────────────────────────────────────────────────────────────────────────────

    /// The relative band about an exact edge within which a pair's `N_sub` is not judged: twice the roundings a correct
    /// tree may carry against the exact comparison, `u = 2⁻²⁴` f32's unit roundoff: `THR[n]`'s rounding (`u`), the
    /// quantised `d²`'s (the subtractions from a body at the origin exact; each split-product square `3u`, and the
    /// add `u`: `7u` at most), `8u` in all, doubled.
    const FLOOR_BAND: f64 = 1.0 / (1u64 << 20) as f64;

    /// Each pair's exact `d²` sits this far (relative) either side of the deciding threshold it straddles: outside
    /// [`FLOOR_BAND`] of the exact edge, which is within `u` of the f32 threshold.
    const FLOOR_OFFSET: f64 = 1.0 / (1u64 << 19) as f64;

    /// Axis offsets whose square is below `2⁻⁸⁰`, which the quantised `d²` sets to 0 (dd_integrator §3.3): the f32
    /// just under `2⁻⁴⁰` and `2⁻⁴¹`.
    const FLOOR_DXS: [f32; 2] = [f32::from_bits(0x2B7F_FFFF), f32::from_bits(0x2B00_0000)];

    /// The position triples, as f32, whose closest pair is a floor offset along one axis and, along the other, the rest of
    /// `THR[n]·(1 ± FLOOR_OFFSET)`, for every deciding threshold `n < N_max`, with the pair cycled among the three bodies
    /// and the axes swapped; the third body is 10 away. One body of the pair is at the origin, so each subtraction is exact.
    fn floor_triples(bits: &[u32; L], n_max: u32) -> Vec<(u32, [[f32; 2]; 3])> {
        let mut out = Vec::new();
        for n in 1..n_max {
            let thr = f64::from(f32::from_bits(bits[n as usize - 1]));
            for side in [-1.0, 1.0] {
                let target = thr * (1.0 + side * FLOOR_OFFSET);
                for (k, &dx) in FLOOR_DXS.iter().enumerate() {
                    let dy = (target - f64::from(dx).powi(2)).sqrt() as f32;
                    for swap in [false, true] {
                        let o = [0.0f32, 0.0];
                        let p = if swap { [dy, dx] } else { [dx, dy] };
                        let far = [10.0f32, 10.0];
                        let r = match (n as usize + k + usize::from(swap)) % 3 {
                            0 => [o, p, far],
                            1 => [far, o, p],
                            _ => [p, far, o],
                        };
                        out.push((n, r));
                    }
                }
            }
        }
        out
    }

    /// At every floor triple of `bits`, the tree over `table` under `key` takes the exact specification's `N_sub` at the
    /// closest pair's exact `d²`, and the f64 leg the f32 leg's `d²`, bit for bit.
    fn check_floor(key: &NsubConfig, table: &NsubThresholds, bits: &[u32; L]) {
        let law = Law::new(key.r_sub, key.gamma_sub);
        let band = exact64(FLOOR_BAND);
        let one = int(1);
        for (n, r) in floor_triples(bits, key.n_max) {
            let d2 = d2_quantised::<f32>(&r);
            let d2_64 = d2_quantised::<f64>(&r.map(|p| p.map(f64::from)));
            assert_eq!(d2.to_bits(), d2_64.to_bits(), "fork: d² at {r:?}");
            let q = r.map(|p| p.map(exact32));
            let pair = |i: usize, j: usize| {
                let dx = &q[i][0] - &q[j][0];
                let dy = &q[i][1] - &q[j][1];
                &dx * &dx + &dy * &dy
            };
            let exact = [pair(0, 1), pair(1, 2), pair(2, 0)]
                .into_iter()
                .min()
                .expect("three pairs");
            // The pair is outside the band of every exact edge near the threshold it straddles (the edges are far apart).
            let lo = powr(&(&exact * (&one - &band)), law.a);
            let hi = powr(&(&exact * (&one + &band)), law.a);
            for m in n.saturating_sub(1).max(1)..=(n + 1).min(key.n_max) {
                let e = law.edge_pow(m);
                assert!(
                    !(lo <= e && e <= hi),
                    "the floor pair at THR[{n}] is within the band of edge {m}: {r:?}"
                );
            }
            let got = n_sub(d2, table, key.n_max);
            let want = law.spec_at(&exact, key.n_max);
            assert_eq!(
            got, want,
            "r_sub {} γ_sub {} N_max {}: the floor pair at THR[{n}] {r:?} takes N_sub {got}, the specification {want}",
            key.r_sub, key.gamma_sub, key.n_max
        );
        }
    }

    /// Sim keys from the default's neighbourhood down to deciding thresholds near the floor's reach: `r_sub` over three
    /// decades, `γ_sub` from 1/4 to the default, `N_max` from 7 to `L_max`.
    fn floor_keys() -> Vec<NsubConfig> {
        let mut out = Vec::new();
        for r_sub in [0.001, 0.05, 0.3] {
            for gamma_sub in [0.25, 0.5, 1.0, 1.5] {
                for n_max in [7, 56, 64, L as u32] {
                    out.push(cfg(r_sub, gamma_sub, n_max));
                }
            }
        }
        out
    }

    #[test]
    fn nsub_bucket_floor_pairs_match_the_specification() {
        let (mut taken, mut refused) = (0, 0);
        let mut least = f32::INFINITY;
        for key in floor_keys() {
            match threshold_bits(&key) {
                Ok(bits) => {
                    check_floor(&key, &pack(&bits), &bits);
                    taken += 1;
                    if key.n_max >= 2 {
                        least = least.min(f32::from_bits(bits[key.n_max as usize - 2]));
                    }
                }
                Err(NsubTableError::OutOfRange { n, bits }) => {
                    // Refused, never truncated: the error names a deciding threshold and its generated bits.
                    assert!(
                        (1..key.n_max).contains(&n),
                        "{key:?} is refused at THR[{n}], which does not decide N_sub"
                    );
                    let thr = threshold_f64(key.r_sub, key.gamma_sub, n) as f32;
                    assert_eq!(
                        bits,
                        thr.to_bits(),
                        "{key:?}: the refusal's bits are not THR[{n}]'s"
                    );
                    refused += 1;
                }
                Err(e) => panic!("{key:?} is refused with {e:?}"),
            }
        }
        // The sweep reaches both sides: keys taken with a deciding threshold within 2⁸ of the floor's 2⁻⁸⁰ reach … 2⁻⁵⁰,
        // and keys refused.
        assert!(taken > 0 && refused > 0, "taken {taken}, refused {refused}");
        assert!(
            least < 2f32.powi(-50),
            "no taken sim key decides near the floor: least deciding threshold {least:e}"
        );
    }

    negative_control!(
    nsub_bucket_floor_pairs_match_the_specification,
    "r_sub 0.05 γ_sub 1/4 at N_max L_max, its correctly rounded table taken unchecked: thresholds near 2⁻⁷² let the \
     floor alone decide N_sub, against the specification",
    expected = "the specification",
    {
        let key = cfg(0.05, 0.25, L as u32);
        let law = Law::new(key.r_sub, key.gamma_sub);
        let mut bits = [0u32; L];
        for (i, b) in bits.iter_mut().enumerate() {
            *b = law.correct_bits(i as u32 + 1);
        }
        check_floor(&key, &pack(&bits), &bits);
    }
);

    // ── the maximum length's bounds ─────────────────────────────────────────────────────────────────────────────────

    /// `horizon_steps` at most, from the integrator contract Part 5 (`t_end_step` an exact u16).
    const HORIZON_STEPS: u64 = 65_535;

    fn check_bounds(l_max: usize, rows: usize, uniform_bytes: usize) {
        assert!(
            HORIZON_STEPS * l_max as u64 <= u64::from(u32::MAX),
            "horizon_steps × L_max = {} exceeds 2³² − 1",
            HORIZON_STEPS * l_max as u64
        );
        assert_eq!(
            rows,
            l_max.div_ceil(4),
            "the table's rows are not ⌈L_max/4⌉"
        );
        assert_eq!(
            uniform_bytes,
            16 * rows,
            "the table is not 16-byte rows of four u32"
        );
        assert_eq!(
            uniform_bytes,
            4 * l_max,
            "the table does not take 4·L_max bytes"
        );
    }

    #[test]
    fn nsub_table_max_bounds() {
        check_bounds(L, NSUB_TABLE_ROWS, std::mem::size_of::<NsubThresholds>());
        // The largest N_max taken is L_max, and its run's total fits the u32 exactly.
        let table =
            thresholds(&cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, L as u32)).expect("L_max is taken");
        let mut s = SubstepState::default();
        for _ in 0..HORIZON_STEPS {
            s.macro_step(0.0, &table, L as u32);
        }
        assert_eq!(
            u64::from(s.total_substeps),
            HORIZON_STEPS * L as u64,
            "the exact total at horizon_steps × L_max"
        );
    }

    negative_control!(
        nsub_table_max_bounds,
        "an L_max of 65538 breaks horizon_steps × N_max ≤ 2³² − 1",
        expected = "exceeds 2³² − 1",
        check_bounds(65_538, 65_538 / 4 + 1, 4 * 65_538)
    );

    // ── the live readout ────────────────────────────────────────────────────────────────────────────────────────────

    /// A walk of `d²` down through the table and back, away from the edges (geometric midpoints between thresholds).
    fn walk(bits: &[u32; L], n_max: u32) -> Vec<f32> {
        let top = (n_max as usize + 2).min(L);
        let mut down: Vec<f32> = (1..top)
            .map(|i| (f32::from_bits(bits[i - 1]) * f32::from_bits(bits[i])).sqrt())
            .collect();
        down.insert(0, f32::from_bits(bits[0]) * 4.0);
        down.push(f32::from_bits(bits[L - 1]) / 4.0);
        let up: Vec<f32> = down.iter().rev().copied().collect();
        let mut out = down;
        out.extend(up.into_iter().step_by(3));
        out
    }

    /// After each macro-step the live readout is the `N_sub` that macro-step took, which is the specification's at its
    /// `d²`; `readout` reads it.
    fn check_readout(key: &NsubConfig, readout: fn(&SubstepState, u32) -> u32) {
        let bits = threshold_bits(key).expect("generates");
        let table = thresholds(key).expect("generates");
        let law = Law::new(key.r_sub, key.gamma_sub);
        let mut s = SubstepState::default();
        let mut previous = 0;
        for d2 in walk(&bits, key.n_max) {
            let used = s.macro_step(d2, &table, key.n_max);
            let want = law.spec(d2, key.n_max);
            assert_eq!(
                used, want,
                "the macro-step at d² {d2:e} took {used}, the specification {want}"
            );
            let live = readout(&s, previous);
            assert_eq!(
                live, used,
                "the live readout {live} is not the {used} the macro-step at d² {d2:e} used"
            );
            previous = used;
        }
    }

    #[test]
    fn nsub_live_readout() {
        for key in sim_keys() {
            check_readout(&key, |s, _| s.live_n_sub);
        }
    }

    negative_control!(
        nsub_live_readout,
        "a readout one macro-step behind is not the value the macro-step used",
        expected = "the live readout",
        check_readout(&NsubConfig::DEFAULT, |_, previous| previous)
    );

    // ── the sticky saturated bit ────────────────────────────────────────────────────────────────────────────────────

    /// The run over `d2s`: after each step, the flag as `flag` reads it, against whether `N_sub == N_max` has occurred,
    /// `N_sub` counted from the table; the descriptor's bit 5 carries it and keeps the other bits.
    fn check_sticky(key: &NsubConfig, d2s: &[f32], flag: fn(&SubstepState, u32, u32) -> bool) {
        let bits = threshold_bits(key).expect("generates");
        let table = thresholds(key).expect("generates");
        let mut s = SubstepState::default();
        let mut occurred = false;
        for &d2 in d2s {
            let n = s.macro_step(d2, &table, key.n_max);
            // N_sub from the table by counting, `min(1 + #{m : d² < THR[m]}, N_max)`, apart from the tree.
            let counted = (1 + bits.iter().filter(|&&b| d2 < f32::from_bits(b)).count() as u32)
                .min(key.n_max);
            occurred |= counted == key.n_max;
            let got = flag(&s, n, key.n_max);
            assert_eq!(
            got, occurred,
            "N_max {}: after d² {d2:e} (N_sub {n}) saturated is {got}, N_sub == N_max occurred: {occurred}",
            key.n_max
        );
            let word = s.packed_a(0xA5A5_A5A5 & !(1 << 5));
            assert_eq!(sd_saturated(word), occurred, "descriptor bit 5");
            assert_eq!(
                word & !(1 << 5),
                0xA5A5_A5A5 & !(1 << 5),
                "the other descriptor bits"
            );
        }
    }

    /// `d²` for `N_sub = N_max − 1` (at `THR[N_max − 1]` exactly), then `N_max` (one ulp below it), then a power-of-two
    /// bucket below `N_max`, then far past the cap, then relaxed to 1.
    fn cap_sequence(key: &NsubConfig) -> Vec<f32> {
        let bits = threshold_bits(key).expect("generates");
        let m = key.n_max as usize;
        let mut v = vec![f32::from_bits(bits[0]) * 4.0];
        if m >= 2 {
            let p2 = 1usize << (usize::BITS - 1 - (m - 1).leading_zeros());
            if p2 >= 2 && p2 < m {
                v.push(f32::from_bits(bits[p2 - 1]));
            }
            v.push(f32::from_bits(bits[m - 2]));
            v.push(f32::from_bits(bits[m - 2] - 1));
        }
        v.extend([
            f32::from_bits(bits[0]) * 4.0,
            0.0,
            f32::from_bits(bits[0]) * 4.0,
        ]);
        v
    }

    #[test]
    fn saturated_sticky() {
        for n_max in [1, 2, 7, 33, 50, 64, 100, NSUB_TABLE_MAX as u32] {
            let key = cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, n_max);
            check_sticky(&key, &cap_sequence(&key), |s, _, _| s.saturated);
        }
    }

    negative_control!(
        saturated_sticky,
        "a flag that is the last step's N_sub == N_max, not sticky, clears on relaxing",
        expected = "saturated is false",
        {
            let key = cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, 50);
            check_sticky(&key, &cap_sequence(&key), |_, n, m| n == m);
        }
    );

    mod power_of_two_control {
        use super::*;
        negative_control!(
        saturated_sticky,
        "a flag set when N_sub reaches the power of two below a non-power-of-two N_max sets too early",
        expected = "saturated is true",
        {
            let key = cfg(R_SUB_DEFAULT, GAMMA_SUB_DEFAULT, 50);
            check_sticky(&key, &cap_sequence(&key), |s, _, _| {
                s.saturated || s.live_n_sub >= 32
            });
        }
    );
    }

    // ── total_substeps and its log proxy ────────────────────────────────────────────────────────────────────────────

    /// `⌊log₂ t⌋` by shifting, 0 for `t ≤ 1`.
    fn floor_log2(t: u32) -> u32 {
        let mut k = 0;
        let mut v = t;
        while v > 1 {
            v >>= 1;
            k += 1;
        }
        k
    }

    fn check_proxy(proxy: fn(u32) -> u32) {
        let mut at = vec![0u32, 1, 2, 3, u32::MAX];
        for k in 1..32 {
            let p = 1u32 << k;
            at.extend([p - 1, p, p + 1]);
        }
        for t in at {
            assert_eq!(proxy(t), floor_log2(t), "the proxy at total {t}");
        }
    }

    /// `total_substeps` is `Σ N_sub` exactly, over a run of `d²` across the buckets; the proxy at the run's total agrees.
    fn check_total(key: &NsubConfig) {
        let bits = threshold_bits(key).expect("generates");
        let table = thresholds(key).expect("generates");
        let mut s = SubstepState::default();
        let mut sum = 0u64;
        for d2 in walk(&bits, key.n_max).into_iter().cycle().take(5000) {
            sum += u64::from(s.macro_step(d2, &table, key.n_max));
            assert_eq!(
                u64::from(s.total_substeps),
                sum,
                "total_substeps is not Σ N_sub"
            );
        }
        assert_eq!(
            total_substeps_log2(s.total_substeps),
            floor_log2(s.total_substeps),
            "the proxy at the run's total"
        );
    }

    #[test]
    fn total_substeps_proxy() {
        check_proxy(total_substeps_log2);
        for key in sim_keys() {
            check_total(&key);
        }
    }

    negative_control!(
        total_substeps_proxy,
        "a proxy taken as 32 − clz, ⌈log₂⌉ at a power of two, fails",
        expected = "the proxy at total",
        check_proxy(|t| if t > 1 { 32 - t.leading_zeros() } else { 0 })
    );
}
