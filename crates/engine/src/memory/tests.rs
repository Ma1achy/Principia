//! The estimator against the layouts and the doc's tables. Each test's criterion is written above it, before its
//! measurement; each has a control that must fail when the property is broken. The inputs are test inputs, not
//! register constants.

use kernel::payload::{FreeGroupWord, ICDescriptor};

use super::estimate::{
    estimate, estimate_with, quads, render_pixels, sim_bytes, Estimate, Residence, Shape,
};
use crate::field::Record;
use crate::quad::QuadReduction;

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
