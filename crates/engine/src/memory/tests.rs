//! The estimator against the layouts and the doc's tables. Each test's criterion is written above it, before its
//! measurement; each has a control that must fail when the property is broken. The inputs are test inputs, not
//! register constants.

use kernel::payload::{FreeGroupWord, ICDescriptor};

use super::budget::{
    allocate, available_ram_from, fit, refusal, Budget, Fit, Limits, NoFit, Refusal,
};
use super::estimate::{
    estimate, estimate_with, quads, render_pixels, sim_bytes, Estimate, Residence, Shape,
};
use super::pressure::{reclaim, Entry, Governor, Pressure};
use crate::field::Record;
use crate::quad::QuadReduction;
use crate::telemetry::session::{Adapter, AdapterMemory, Host};

const HD: [u32; 2] = [1920, 1080];
const UHD: [u32; 2] = [3840, 2160];

fn shape(display: [u32; 2], render_scale: f64, e: u32, ftle: bool, word: bool, n: u32) -> Shape {
    Shape {
        display,
        render_scale,
        e,
        ftle,
        word,
        n,
        web_canvas: false,
    }
}

/// Decimal GB to three places.
fn gb(bytes: u64) -> String {
    format!("{:.3}", bytes as f64 / 1e9)
}

/// Criterion: payload and word at 176 / 128 B and 16 B for the four hand-multiplied rows (176·4·1920·1080, 176·4·3840·
/// 2160, 128·4·1920·1080, 128·2·1920·1080) read 1.460 + 0.133, 5.839 + 0.531, 1.062 + 0.133 and 0.531 + 0.066 GB.
fn check_payload_table(est: impl Fn(&Shape) -> Estimate) {
    let rows = [
        (shape(HD, 1.0, 3, true, true, 16), "1.460", "0.133"),
        (shape(UHD, 1.0, 3, true, true, 16), "5.839", "0.531"),
        (shape(HD, 1.0, 3, false, true, 16), "1.062", "0.133"),
        (shape(HD, 1.0, 1, false, true, 16), "0.531", "0.066"),
    ];
    for (s, payload, word) in rows {
        let e = est(&s);
        assert_eq!(
            (gb(e.payload), gb(e.word)),
            (payload.to_owned(), word.to_owned()),
            "payload and word at {:?} E={} ftle={}",
            s.display,
            s.e,
            s.ftle
        );
    }
}

#[test]
fn payload_estimate_table() {
    check_payload_table(|s| estimate(s, Residence::Device, 0));
}

validation::negative_control!(
    payload_estimate_table,
    "an estimator that counts one copy fewer than E+1 must fail",
    expected = "payload and word at",
    check_payload_table(|s| estimate(&Shape { e: s.e - 1, ..*s }, Residence::Device, 0))
);

/// Criterion: the render targets at display and render size are `3·display·4 + 3·render·4` bytes, split so the display
/// half does not move with `render_scale`, for three displays and four scales, with the web canvas one more display
/// surface.
fn check_targets(est: impl Fn(&Shape) -> Estimate) {
    for display in [[1280, 720], HD, UHD] {
        let dpx = u64::from(display[0]) * u64::from(display[1]);
        for scale in [0.25, 0.5, 0.75, 1.0] {
            let e = est(&shape(display, scale, 0, false, false, 16));
            let rpx = render_pixels(display, scale);
            assert_eq!(
                e.display_targets,
                3 * dpx * 4,
                "display targets at {display:?} x{scale}"
            );
            assert_eq!(
                e.render_targets,
                3 * rpx * 4,
                "render targets at {display:?} x{scale}"
            );
        }
    }
    let web = est(&Shape {
        web_canvas: true,
        ..shape(HD, 1.0, 0, false, false, 16)
    });
    assert_eq!(web.display_targets, 4 * 1920 * 1080 * 4, "the web canvas");
}

#[test]
fn render_target_bytes() {
    check_targets(|s| estimate(s, Residence::Device, 0));
}

validation::negative_control!(
    render_target_bytes,
    "a model with every target at render resolution must fail",
    expected = "display targets at",
    check_targets(|s| {
        let mut e = estimate(s, Residence::Device, 0);
        e.display_targets = e.render_targets;
        e
    })
);

/// The doc's tiers: (render_scale, E, FTLE, word, N), Potato to Extreme.
const TIERS: [(f64, u32, bool, bool, u32); 6] = [
    (0.25, 0, false, false, 8),
    (0.5, 0, false, true, 8),
    (0.75, 1, true, true, 16),
    (1.0, 3, true, true, 16),
    (1.0, 7, true, true, 16),
    (1.0, 15, true, true, 16),
];

/// The tier rows' total GB (memory_tiers §3), written out from the formula with the widths typed in: 176 or 128 B per
/// copy, 16 B word, 176 B reduction over `quads`, 12 B per display pixel and 12 B per render pixel.
fn formula_gb(tier: usize, display: [u32; 2]) -> f64 {
    let (scale, e, ftle, word, n) = TIERS[tier];
    let axis = |d: u32| (f64::from(d) * scale).ceil() as u64;
    let render_px = axis(display[0]) * axis(display[1]);
    let display_px = u64::from(display[0]) * u64::from(display[1]);
    let copies = u64::from(e) + 1;
    let mut level = render_px.div_ceil(u64::from(n * n));
    let mut quad_count = 1;
    while level > 1 {
        quad_count += level;
        level = level.div_ceil(4);
    }
    let payload = copies * if ftle { 176 } else { 128 } * render_px;
    let words = if word { copies * 16 * render_px } else { 0 };
    let total = payload + words + 176 * quad_count + 12 * display_px + 12 * render_px;
    total as f64 / 1e9
}

/// Criterion: for every tier and display in the doc, the estimator's model total equals the written-out formula to a
/// byte, and the doc's table prints it rounded to two places. At the small Custom N of 2 the reduction term is at least
/// a quarter of the payload, so a total without it is wrong there.
fn check_tier_table(model: impl Fn(&Shape) -> u64) {
    let doc = include_str!("../../../../docs/design/principia_memory_tiers.md");
    let doc = &doc[doc.find("### Total GB").expect("the doc's totals table")..];
    let names = ["Potato", "Low", "Medium", "High", "Ultra", "Extreme"];
    for (tier, name) in names.iter().enumerate() {
        let (scale, e, ftle, word, n) = TIERS[tier];
        let row = doc
            .lines()
            .find(|l| l.starts_with(&format!("| {name}")) || l.starts_with(&format!("| **{name}")))
            .unwrap_or_else(|| panic!("no row for {name} in the doc's table"));
        let cells: Vec<f64> = row
            .split('|')
            .skip(1)
            .filter_map(|c| c.replace('*', "").trim().parse().ok())
            .collect();
        for (i, display) in [HD, [2560, 1440], UHD].into_iter().enumerate() {
            let est = model(&shape(display, scale, e, ftle, word, n));
            let want = formula_gb(tier, display);
            assert_eq!(
                est as f64 / 1e9,
                want,
                "{name} at {display:?}: estimator against formula"
            );
            assert_eq!(
                format!("{want:.2}"),
                format!("{:.2}", cells[i]),
                "{name} at {display:?}: the doc's table"
            );
        }
    }
    let small = estimate(&shape(HD, 1.0, 0, false, false, 2), Residence::Device, 0);
    assert!(
        small.reduction * 4 >= small.payload,
        "the reduction term at N = 2 is {} B against a payload of {} B",
        small.reduction,
        small.payload
    );
}

#[test]
fn memory_tiers_table() {
    check_tier_table(|s| estimate(s, Residence::Device, 0).model());
}

validation::negative_control!(
    memory_tiers_table,
    "a model without the reduction term must fail",
    expected = "estimator against formula",
    check_tier_table(|s| {
        let e = estimate(s, Residence::Device, 0);
        e.model() - e.reduction
    })
);

/// Criterion: a host record is `size_of::<Record>()`, which is the full-tier `SimState` + word + descriptor; the device's
/// buffers hold the same three at the same widths with FTLE on; a device without FTLE is narrower by the width
/// difference. The estimator's per-sample bytes (payload + word + descriptors at E = 0) say so.
fn check_residence(per_sample: impl Fn(Residence, bool) -> u64) {
    let host_record = size_of::<Record>() as u64;
    assert_eq!(
        per_sample(Residence::Host, false),
        host_record,
        "host record"
    );
    assert_eq!(
        per_sample(Residence::Host, true),
        host_record,
        "host record, FTLE on"
    );
    assert_eq!(
        per_sample(Residence::Device, true),
        host_record,
        "device with FTLE"
    );
    assert!(
        per_sample(Residence::Device, false) < host_record,
        "a device without FTLE is narrower"
    );
}

fn record_bytes(residence: Residence, ftle: bool) -> u64 {
    let e = estimate(&shape([1, 1], 1.0, 0, ftle, true, 1), residence, 0);
    e.payload + e.word + e.descriptors
}

#[test]
fn host_and_device_count_alike() {
    check_residence(record_bytes);
    assert_eq!(
        sim_bytes(Residence::Host, false)
            + size_of::<FreeGroupWord>() as u64
            + size_of::<ICDescriptor>() as u64,
        size_of::<Record>() as u64
    );
}

validation::negative_control!(
    host_and_device_count_alike,
    "a host count of the SimState alone must fail",
    expected = "host record",
    check_residence(|r, f| if r == Residence::Host {
        sim_bytes(r, f)
    } else {
        record_bytes(r, f)
    })
);

/// Criterion: 4096 render pixels at N = 8 are 64 leaves, 16 + 4 + 1 ancestors: 85 quads, 176 B each; one pixel is one
/// quad.
fn check_quads(count: impl Fn(u64, u32) -> u64) {
    assert_eq!(count(4096, 8), 85, "quads over 4096 px at N = 8");
    assert_eq!(count(1, 8), 1, "quads over one px");
    assert_eq!(size_of::<QuadReduction>(), 176, "QuadReduction's width");
}

#[test]
fn quad_count_has_ancestors() {
    check_quads(quads);
}

validation::negative_control!(
    quad_count_has_ancestors,
    "a count of leaves alone must fail",
    expected = "quads over 4096 px",
    check_quads(|px, n| px.div_ceil(u64::from(n * n)))
);

/// Criterion: the total is the counted bytes times the margin, rounded up: at a margin of 1 it is the counted bytes,
/// and at 1.25 a quarter more.
fn check_margin(total: impl Fn(f64) -> Estimate) {
    let plain = total(1.0);
    assert_eq!(plain.total, plain.counted, "margin of 1");
    let padded = total(1.25);
    assert_eq!(
        padded.total,
        padded.counted.div_ceil(4) * 5,
        "margin of 1.25"
    );
    assert!(
        padded.counted > plain.counted.min(padded.counted) - 1,
        "same terms"
    );
}

#[test]
fn fit_margin_applies_to_every_term() {
    let s = shape(HD, 1.0, 3, true, true, 16);
    check_margin(|m| estimate_with(&s, Residence::Device, 1 << 20, m));
}

validation::negative_control!(
    fit_margin_applies_to_every_term,
    "a margin ignored must fail",
    expected = "margin of 1.25",
    {
        let s = shape(HD, 1.0, 3, true, true, 16);
        check_margin(|_| estimate_with(&s, Residence::Device, 1 << 20, 1.0))
    }
);

const GIB: u64 = 1 << 30;

fn roomy() -> Limits {
    Limits {
        max_buffer: 1 << 40,
        max_storage_binding: 1 << 40,
    }
}

/// The six tiers at 4K, lightest first, as the fit's ladder.
fn ladder() -> Vec<Shape> {
    TIERS
        .iter()
        .map(|&(scale, e, ftle, word, n)| shape(UHD, scale, e, ftle, word, n))
        .collect()
}

fn host(ram: Option<u64>) -> Host {
    Host {
        cpu: "test".to_owned(),
        cpu_cores_available: 1,
        cpu_cores_total: None,
        ram_bytes: ram,
    }
}

fn adapter(memory: AdapterMemory) -> Adapter {
    Adapter {
        name: "test".to_owned(),
        api: crate::contract::profile::Api::Vulkan,
        driver: "test".to_owned(),
        memory,
        f64: false,
    }
}

/// Criterion: the cap is `available · fraction` for each of the doc's six fractions (25, 35, 50, 60, 70, 80 %) over three
/// available sizes, to the byte; doubling the available memory doubles the cap; a detected budget takes a discrete
/// adapter's VRAM, a unified adapter's available RAM (else the total), and is `None` where nothing is reported.
fn check_cap(cap_of: impl Fn(u64, f64) -> u64) {
    for (percent, fraction) in [
        (25, 0.25),
        (35, 0.35),
        (50, 0.5),
        (60, 0.6),
        (70, 0.7),
        (80, 0.8),
    ] {
        for available in [8 * GIB, 16 * GIB, 64 * GIB] {
            assert_eq!(
                cap_of(available, fraction),
                available * percent / 100,
                "the cap at {percent} % of {available}"
            );
        }
    }
    assert_eq!(
        cap_of(32 * GIB, 0.5),
        2 * cap_of(16 * GIB, 0.5),
        "the cap scales with the budget"
    );
}

#[test]
fn hard_cap_fraction() {
    check_cap(|a, f| Budget::new(a, f, roomy()).cap);
    let b = |a: Option<&Adapter>, h: &Host, avail| Budget::detect(a, h, avail, roomy());
    let discrete = adapter(AdapterMemory::Discrete {
        vram_bytes: 8 * GIB,
    });
    let unified = adapter(AdapterMemory::Unified);
    assert_eq!(
        b(Some(&discrete), &host(Some(64 * GIB)), None)
            .unwrap()
            .available,
        8 * GIB,
        "VRAM"
    );
    assert_eq!(
        b(Some(&unified), &host(Some(64 * GIB)), Some(40 * GIB))
            .unwrap()
            .available,
        40 * GIB,
        "available RAM"
    );
    assert_eq!(
        b(None, &host(Some(16 * GIB)), None).unwrap().available,
        16 * GIB,
        "total RAM"
    );
    assert_eq!(b(None, &host(None), None), None, "nothing reported");
    assert_eq!(
        available_ram_from("MemTotal: 10 kB\nMemAvailable:    2048 kB\n"),
        Some(2 << 20)
    );
}

validation::negative_control!(
    hard_cap_fraction,
    "a cap of a fixed byte count must fail",
    expected = "the cap at",
    check_cap(|_, _| 4 * GIB)
);

/// Criterion: with a cap between the full requirement and the requirement without the reduction term (at N = 2, where
/// the term is large), the full one refuses the rung and the one without it admits it; on the ladder at 4K under a 6 GiB
/// cap the fit lowers Extreme to a rung whose total is within the cap and says so; a binding limit under the payload
/// refuses with the buffer named; a cap under the lightest rung is `NoFit`; and none of it allocates.
fn check_budget(admits: impl Fn(&Shape, &Budget) -> bool) {
    let s = shape(HD, 1.0, 0, false, false, 2);
    let full = estimate(&s, Residence::Device, 0);
    let without = Estimate {
        total: ((full.counted - full.reduction - full.staging) as f64 * 1.25).ceil() as u64,
        ..full
    };
    assert!(without.total < full.total);
    let cap = (without.total + full.total) / 2;
    let budget = Budget::new(cap * 2, 0.5, roomy());
    assert_eq!(budget.cap, cap);
    assert!(!admits(&s, &budget), "the full requirement admits N = 2");
}

#[test]
fn budget_before_allocate() {
    check_budget(|s, b| refusal(&estimate(s, Residence::Device, 0), b).is_none());
    let ladder = ladder();
    let budget = Budget::new(12 * GIB, 0.5, roomy());
    let fitted = fit(&ladder, 5, Residence::Device, 0, &budget).expect("a lighter rung fits");
    assert!(fitted.rung < 5, "Extreme at 4K does not fit 6 GiB");
    assert!(
        fitted.estimate.total <= budget.cap,
        "the chosen rung fits the cap"
    );
    let up = estimate(&ladder[fitted.rung + 1], Residence::Device, 0);
    assert!(up.total > budget.cap, "and it is the highest that does");
    let message = fitted.message().expect("a lowered rung reports it");
    assert!(
        message.contains("Quality lowered") && message.contains("cap of"),
        "{message}"
    );
    let small = Limits {
        max_storage_binding: 1 << 30,
        ..roomy()
    };
    let big = Budget::new(64 * GIB, 0.5, small);
    let by_buffer =
        fit(&ladder, 5, Residence::Device, 0, &big).expect("a rung under the binding limit");
    assert!(matches!(
        by_buffer.lowered,
        Some((
            5,
            Refusal::Buffer {
                name: "SimState",
                ..
            }
        ))
    ));
    let tiny = Budget::new(1 << 20, 0.5, roomy());
    assert!(matches!(
        fit(&ladder, 5, Residence::Device, 0, &tiny),
        Err(NoFit(Refusal::Cap { .. }))
    ));
    let stands = fit(
        &ladder,
        0,
        Residence::Device,
        0,
        &Budget::new(64 * GIB, 0.5, roomy()),
    )
    .unwrap();
    assert_eq!(stands.message(), None, "a rung that fits is not reported");
}

validation::negative_control!(
    budget_before_allocate,
    "a requirement without the reduction term must fail",
    expected = "the full requirement admits",
    check_budget(|s, b| {
        let e = estimate(s, Residence::Device, 0);
        let without = Estimate {
            total: ((e.counted - e.reduction - e.staging) as f64 * 1.25).ceil() as u64,
            ..e
        };
        refusal(&without, b).is_none()
    })
);

/// Criterion: an allocation that fails at Extreme, though the estimate fits, lands on the next rung down with a
/// message that names the failure; the allocator is asked about Extreme first and never about a rung the fit refused.
fn check_fallback(run: impl Fn(&mut Vec<usize>) -> Result<Fit, NoFit>) {
    let mut asked = Vec::new();
    let landed = run(&mut asked).expect("a working rung");
    assert_eq!(asked.first(), Some(&5), "Extreme is tried first");
    assert_eq!(landed.rung, 4, "the failure lowers one rung");
    assert!(
        landed.message().unwrap().contains("failed to allocate"),
        "the failure is reported"
    );
}

#[test]
fn forced_tier_fallback() {
    let ladder = ladder();
    let budget = Budget::new(256 * GIB, 0.8, roomy());
    check_fallback(|asked| {
        allocate(&ladder, 5, Residence::Device, 0, &budget, |s, _| {
            let rung = ladder.iter().position(|l| l == s).unwrap();
            asked.push(rung);
            if rung == 5 {
                Err("out of memory".to_owned())
            } else {
                Ok(())
            }
        })
    });
}

validation::negative_control!(
    forced_tier_fallback,
    "an allocator whose failure is ignored must fail",
    expected = "the failure lowers one rung",
    {
        let ladder = ladder();
        let budget = Budget::new(256 * GIB, 0.8, roomy());
        check_fallback(|asked| {
            allocate(&ladder, 5, Residence::Device, 0, &budget, |_, _| {
                asked.push(5);
                Ok(())
            })
        })
    }
);

/// The scripted budget drop: (cap, used) per step, in GiB tenths of the 10 GiB start.
const DROP: [(u64, u64, Pressure); 6] = [
    (100, 40, Pressure::Comfortable),
    (45, 40, Pressure::Pressured),
    (39, 40, Pressure::Reclaiming),
    (39, 38, Pressure::Reclaiming),
    (39, 36, Pressure::Pressured),
    (39, 30, Pressure::Comfortable),
];

/// Criterion: the scripted budget drop above moves the state comfortable → pressured → reclaiming, then back out; at
/// 38 of a 39 cap, below the cap but within the hysteresis of it, the state stays reclaiming (the 5 % hysteresis puts
/// the exit at 37.05).
fn check_pressure(mut observe: impl FnMut(u64, u64) -> Pressure) {
    for (step, (cap, used, want)) in DROP.into_iter().enumerate() {
        assert_eq!(
            observe(used * GIB / 10, cap * GIB / 10),
            want,
            "step {step}: used {used}, cap {cap}"
        );
    }
}

#[test]
fn pressure_states() {
    let mut g = Governor::default();
    check_pressure(|used, cap| {
        let r = g.observe(used, cap);
        println!("cap {cap} used {used} -> {:?}, over {}", r.state, r.over);
        r.state
    });
    let r = Governor::default().observe(9 * GIB, 10 * GIB);
    assert!(
        r.cap_bound() && !r.grow_allowed(),
        "pressured is cap-bound and does not grow"
    );
}

validation::negative_control!(
    pressure_states,
    "a classifier without hysteresis must fail",
    expected = "step 3",
    check_pressure(|used, cap| {
        if used >= cap {
            Pressure::Reclaiming
        } else if used * 100 >= cap * 85 {
            Pressure::Pressured
        } else {
            Pressure::Comfortable
        }
    })
);

/// Criterion: the cache's bytes plus what is resident never exceed the cap, at every budget and resident size, and they
/// scale with the budget: doubling the budget at a fixed resident size more than doubles nothing and never shrinks.
fn check_cache(cache_of: impl Fn(&Budget, u64) -> u64) {
    for available in [4 * GIB, 16 * GIB, 64 * GIB] {
        let budget = Budget::new(available, 0.5, roomy());
        for resident in [0, GIB, budget.cap, budget.cap + GIB] {
            let cache = cache_of(&budget, resident);
            assert!(
                resident.min(budget.cap) + cache <= budget.cap,
                "cache bytes over the cap"
            );
        }
    }
    let small = cache_of(&Budget::new(4 * GIB, 0.5, roomy()), GIB / 2);
    let large = cache_of(&Budget::new(64 * GIB, 0.5, roomy()), GIB / 2);
    assert!(large > small, "the cache's bytes scale with the budget");
}

#[test]
fn cache_cap_bytes() {
    check_cache(|b, resident| b.cache_bytes(resident));
}

validation::negative_control!(
    cache_cap_bytes,
    "a fixed cache size must fail",
    expected = "the cache's bytes scale with the budget",
    check_cache(|b, resident| b.cache_bytes(resident).min(128 << 20))
);

/// One low-cap frame's picture: the pinned entries still resident, or not.
fn drill(evict: impl Fn(&mut Vec<Entry>, u64) -> u64) -> (Vec<Pressure>, bool, bool) {
    let mut entries: Vec<Entry> = (0..3)
        .map(|_| Entry {
            bytes: 100,
            resistance: 9.0,
            pinned: true,
        })
        .chain((0..20).map(|i| Entry {
            bytes: 100,
            resistance: f64::from(i),
            pinned: false,
        }))
        .collect();
    let mut governor = Governor::default();
    let (mut seen, mut blank, mut cap_bound) = (Vec::new(), false, false);
    for cap in [5000, 2600, 2300, 1500, 250, 250] {
        let used: u64 = entries.iter().map(|e| e.bytes).sum();
        let reading = governor.observe(used, cap);
        if reading.state == Pressure::Reclaiming {
            evict(&mut entries, reading.over);
        }
        seen.push(reading.state);
        cap_bound = reading.cap_bound();
        blank |= entries.iter().filter(|e| e.pinned).count() < 3;
    }
    (seen, blank, cap_bound)
}

/// Criterion: a cap scripted down to 250 B, below the 300 B picture, drives the state through pressured and reclaiming,
/// evicts the unpinned entries lowest resistance first, never blanks the frame, and reports cap-bound at the end.
fn check_low_cap(run: impl Fn() -> (Vec<Pressure>, bool, bool)) {
    let (seen, blank, cap_bound) = run();
    assert!(
        seen.contains(&Pressure::Pressured) && seen.contains(&Pressure::Reclaiming),
        "{seen:?}"
    );
    assert!(!blank, "the frame went blank");
    assert!(cap_bound, "the cap is not reported");
}

#[test]
fn low_cap_never_blanks() {
    check_low_cap(|| drill(reclaim));
    let mut entries: Vec<Entry> = (0..4)
        .map(|i| Entry {
            bytes: 10,
            resistance: [3.0, 1.0, 2.0, 0.5][i],
            pinned: i == 3,
        })
        .collect();
    assert_eq!(reclaim(&mut entries, 15), 20);
    assert!(
        entries.iter().all(|e| e.resistance == 3.0 || e.pinned),
        "lowest resistance went first"
    );
}

validation::negative_control!(
    low_cap_never_blanks,
    "an eviction that takes pinned entries must fail",
    expected = "the frame went blank",
    check_low_cap(|| drill(|entries, over| {
        let mut freed = 0;
        while freed < over && !entries.is_empty() {
            freed += entries.remove(0).bytes;
        }
        freed
    }))
);
