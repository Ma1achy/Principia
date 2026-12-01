//! The decode entries baked beyond the gallery and the axis cap (composition design § 11; `engine::variants`), on the
//! CPU. The GPU arms, the pipeline made on a real device and V1's decode time, are `baked_cap_gpu.rs`.
//!
//! **The criteria**, each written before the first run:
//! - `baked_cap`: the decode entries the kernel source emits, less the gallery's twelve, number at most the register's
//!   `baked_cap` (4), and are `variants::BAKED`, the virial pair's among them.
//! - `baked_cap_table_is_the_kernels`: the kernel's decode entries are exactly the gallery and `BAKED`, and every
//!   registered pair lowers to one of them.
//! - `baked_cap_created_once`: a chart switch to a baked pair makes its pipeline on that first use and never again;
//!   nothing is made before it, and a uniform chart makes none.
//! - `baked_cap_v1_verdict`: V1's rule: a warped arm past +2% of linear bakes the warp, within it keeps the word, and
//!   a noise floor past 2%, or a dispatch's time or a warped ratio not finite and positive, reads unresolved.
//! - `baked_cap_v1_verdict_ratios`: a warped ratio of 0, −0.2 or NaN reads unresolved, never `Uniform`.
//!
//! **Controls**, each of which must fail: entries one over the cap; the table missing the virial entry; the pipeline
//! cache made anew at each switch; a verdict that ignores the noise floor; one that skips the warped ratios' positivity.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::path::Path;

use engine::chart_authoring::lowering::{resolve_spec, Lowering};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry, PAIRS};
use engine::chart_authoring::validate::validate_spec;
use engine::variants::{beyond_gallery, cap, Lazy, BAKED, GALLERY};
use kernel::stage::decode::{DecodeVariant, MixedAlphaVirialDefaults};
use validation::negative_control;
use validation::warp_time::{read, verdict, Reading, Times, Verdict, BAKE_RATIO};

/// The decode entries `kernel::stage::decode` emits: each `DecodeVariant`'s `ENTRY` whose variant a compute wrapper
/// instantiates (`entry::<V>(…)`), read from the source, so an entry added to the kernel shows here without a list
/// kept by hand.
fn kernel_entries() -> BTreeSet<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../kernel/src/stage/decode.rs");
    let source = std::fs::read_to_string(&path).expect("the kernel's decode stage");
    let mut entries = BTreeSet::new();
    for block in source.split("impl DecodeVariant for ").skip(1) {
        let name: String = block
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let entry = block
            .split("const ENTRY: &'static str = \"")
            .nth(1)
            .and_then(|s| s.split('"').next())
            .expect("an ENTRY in the impl");
        if source.contains(&format!("entry::<{name}>(")) {
            entries.insert(entry.to_owned());
        }
    }
    assert!(
        entries.len() >= GALLERY.len(),
        "the source read finds the gallery: {entries:?}"
    );
    entries
}

// ── baked_cap ────────────────────────────────────────────────────────────────────────────────────────────────────

/// The kernel's entries, with `extra` more named beyond the gallery, against the cap.
fn check_cap(extra: usize) {
    let mut entries: Vec<String> = kernel_entries().into_iter().collect();
    entries.extend((0..extra).map(|k| format!("stage_decode_extra_{k}")));
    let beyond = beyond_gallery(entries.iter().map(String::as_str), cap()).unwrap_or_else(|e| {
        panic!(
            "over the cap: {} entries beyond the gallery, cap {}",
            e.count, e.cap
        )
    });
    let mut baked = BAKED.to_vec();
    baked.sort_unstable();
    assert_eq!(beyond, baked, "the entries beyond the gallery are BAKED");
    assert!(beyond.contains(&MixedAlphaVirialDefaults::ENTRY));
}

#[test]
fn baked_cap() {
    assert_eq!(cap(), 4, "the register's cap");
    check_cap(0);
}

negative_control!(
    baked_cap,
    "one entry over the cap",
    expected = "over the cap",
    check_cap(cap() + 1 - BAKED.len())
);

// ── baked_cap_table_is_the_kernels ───────────────────────────────────────────────────────────────────────────────

fn check_table(baked: &[&str]) {
    let table: BTreeSet<String> = GALLERY.iter().chain(baked).map(|e| e.to_string()).collect();
    let kernel = kernel_entries();
    assert_eq!(
        kernel, table,
        "the kernel's entries are not the table's: kernel {kernel:?}, table {table:?}"
    );
    for (h, v, chart, entry) in PAIRS {
        assert!(
            table.contains(entry),
            "the pair ({h}, {v}) of {chart} lowers to {entry}, not in the table"
        );
    }
}

#[test]
fn baked_cap_table_is_the_kernels() {
    check_table(&BAKED);
}

negative_control!(
    baked_cap_table_is_the_kernels,
    "the table missing the virial pair's entry",
    expected = "the kernel's entries are not the table's",
    check_table(&[])
);

// ── baked_cap_created_once ───────────────────────────────────────────────────────────────────────────────────────

fn lowering(h: &str, v: &str) -> Lowering {
    let spec = ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("a registered pair validates");
    resolve_spec(&valid).lowering
}

/// Switches to the virial pair twice, then to the latent plane, counting the pipelines made; `fresh` makes the cache
/// anew at each switch.
fn check_created_once(fresh: bool) {
    let virial = lowering("α", "Q");
    assert!(
        matches!(virial, Lowering::Baked { entry, .. } if entry == MixedAlphaVirialDefaults::ENTRY),
        "the virial pair lowers to its baked entry: {virial:?}"
    );
    let latent = lowering("z_α", "z_β");
    assert!(matches!(latent, Lowering::Uniform { .. }));

    let made = Cell::new(0usize);
    let create = |entry: &'static str| -> Result<&'static str, ()> {
        made.set(made.get() + 1);
        Ok(entry)
    };
    let mut cache = Lazy::default();
    assert_eq!(cache.made().count(), 0, "nothing made before first use");
    for _ in 0..2 {
        if fresh {
            cache = Lazy::default();
        }
        let got = cache.apply(&virial, create).expect("made");
        assert_eq!(got, Some(&MixedAlphaVirialDefaults::ENTRY));
    }
    assert_eq!(
        cache.apply(&latent, create).expect("no entry"),
        None,
        "a uniform chart has no entry"
    );
    assert_eq!(
        made.get(),
        1,
        "the baked pair's pipeline made {} times, not once",
        made.get()
    );
    assert_eq!(
        cache.made().collect::<Vec<_>>(),
        [MixedAlphaVirialDefaults::ENTRY]
    );
}

#[test]
fn baked_cap_created_once() {
    check_created_once(false);
}

negative_control!(
    baked_cap_created_once,
    "the pipeline cache made anew at each chart switch",
    expected = "not once",
    check_created_once(true)
);

// ── baked_cap_v1_verdict ─────────────────────────────────────────────────────────────────────────────────────────

/// A reading at `noise`, `power` and `log` over a linear median of 1.
fn reading(noise: f64, power: f64, log: f64) -> Reading {
    Reading {
        linear: 1.0,
        noise,
        power,
        log,
    }
}

fn check_verdicts(verdict: fn(&Reading) -> Verdict) {
    let times = Times {
        linear: vec![1.0, 3.0, 2.0],
        linear_again: vec![2.02, 2.02, 1.0],
        power: vec![2.1, 9.0, 1.0],
        log: vec![2.0, 2.0, 2.0],
        overhead: vec![0.1],
    };
    let r = read(&times);
    assert_eq!((r.linear, r.noise, r.power, r.log), (2.0, 1.01, 1.05, 1.0));
    let cases = [
        (reading(1.005, 1.03, 1.0), Verdict::Bake),
        (reading(0.995, 1.0, 1.021), Verdict::Bake),
        (reading(1.005, 1.015, 0.99), Verdict::Uniform),
        (reading(1.0, BAKE_RATIO, 1.0), Verdict::Uniform),
        (reading(1.03, 1.10, 1.0), Verdict::Unresolved),
        (reading(0.97, 1.0, 1.0), Verdict::Unresolved),
        (reading(f64::NAN, 1.0, 1.0), Verdict::Unresolved),
        (
            Reading {
                linear: 0.0,
                ..reading(1.0, 1.03, 1.0)
            },
            Verdict::Unresolved,
        ),
    ];
    for (r, want) in cases {
        assert_eq!(verdict(&r), want, "V1's verdict on {r:?}");
    }
    check_unread_ratios(verdict);
}

/// A warped ratio of zero, below zero or NaN was read from nothing, so the verdict is unresolved, never `Uniform`.
fn check_unread_ratios(verdict: fn(&Reading) -> Verdict) {
    for r in [
        reading(1.0, 0.0, 1.0),
        reading(1.0, -0.2, 1.0),
        reading(1.0, 1.0, f64::NAN),
    ] {
        assert_eq!(
            verdict(&r),
            Verdict::Unresolved,
            "a ratio read from nothing decided: {r:?}"
        );
    }
}

#[test]
fn baked_cap_v1_verdict() {
    check_verdicts(verdict);
}

#[cfg(feature = "controls")]
fn ignores_noise(r: &Reading) -> Verdict {
    if r.power > BAKE_RATIO || r.log > BAKE_RATIO {
        Verdict::Bake
    } else {
        Verdict::Uniform
    }
}

negative_control!(
    baked_cap_v1_verdict,
    "a verdict that ignores the noise floor",
    expected = "V1's verdict on",
    check_verdicts(ignores_noise)
);

#[test]
fn baked_cap_v1_verdict_ratios() {
    check_unread_ratios(verdict);
}

/// The verdict's noise and linear checks with the warped ratios' positivity skipped.
#[cfg(feature = "controls")]
fn skips_positivity(r: &Reading) -> Verdict {
    if !(r.linear > 0.0 && (r.noise - 1.0).abs() <= BAKE_RATIO - 1.0) {
        Verdict::Unresolved
    } else if r.power > BAKE_RATIO || r.log > BAKE_RATIO {
        Verdict::Bake
    } else {
        Verdict::Uniform
    }
}

negative_control!(
    baked_cap_v1_verdict_ratios,
    "a verdict that skips the warped ratios' positivity",
    expected = "a ratio read from nothing decided",
    check_unread_ratios(skips_positivity)
);
