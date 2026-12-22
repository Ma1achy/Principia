//! The memory estimate (`engine::memory::estimate`) against the design documents' tables and the compositor's own
//! allocation. Pass criteria, written before the runs:
//!
//! - `render_target_bytes`: at 3 displays × 5 render scales, one of them giving no whole pixels, the render-sized term
//!   equals to the byte what `Compositor::layers` allocates at that render size, and the display-sized term is three
//!   8-bit RGBA surfaces of the display, whatever the scale. Control: the render-sized layers counted at display size.
//! - `payload_estimate_table`: each row of the payload note's §7 table equals the estimate's state, word and summed bytes
//!   to its three decimals (within 0.0005 GB and the float's rounding), at the row's own render size; and the
//!   checkerboard changes no term. Controls: the shadow counted twice, as `2(E + 1)` states; a checkerboard credited
//!   with half the states.
//! - `memory_tiers_table`: each of memory_tiers §4's 18 totals, for the tier's own row of settings read from the same
//!   document, equals the estimate's total to its two decimals (within 0.005 GB). Control: a total without targets.
//! - `reduction_counts_at_small_n`: the reduction term is one `QuadReduction` for each leaf and ancestor, counted here
//!   level by level; at N = 4 it is over 5 % of the states at E = 0, and at N = 64 under 0.1 %. Control: the term
//!   left out.
//! - `fit_sums_every_term`: with every option on, the view fits in the memory of all eight terms with the margin and not
//!   in a byte less, and making any term a gigabyte larger stops it fitting. Control: a fit on the total alone.

use engine::memory::estimate::{Estimate, Settings};
use engine::quadtree::QUAD_REDUCTION_SIZE;
use ledger::constants::MEMORY_FIT_MARGIN;
use render::compositor::Compositor;
use validation::gpu::GpuHarness;
use validation::negative_control;

const DISPLAYS: [[u32; 2]; 3] = [[1920, 1080], [2560, 1440], [3840, 2160]];

fn settings(display: [u32; 2], render_scale: f64, copies: u32, ftle: bool, word: bool) -> Settings {
    Settings {
        display,
        render_scale,
        copies,
        ftle,
        word,
        carried: false,
        n: 64,
        checkerboard: false,
    }
}

type Estimator<'a> = dyn Fn(&Settings) -> Estimate + 'a;

fn check_targets(estimate: &Estimator) {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let compositor = Compositor::new(h.device(), wgpu::TextureFormat::Rgba8Unorm)
        .unwrap_or_else(|e| panic!("{e}"));
    for display in DISPLAYS {
        for scale in [0.25, 0.3, 0.5, 0.75, 1.0] {
            let s = settings(display, scale, 0, false, false);
            let [w, h_px] = s.render_size();
            let layers = compositor.layers(h.device(), w, h_px);
            let e = estimate(&s);
            assert_eq!(
                e.render_targets,
                layers.bytes(),
                "the render-sized targets are not the compositor's at {display:?} × {scale}"
            );
            let surface = 4 * u64::from(display[0]) * u64::from(display[1]);
            assert_eq!(e.display_targets, 3 * surface, "{display:?} × {scale}");
        }
    }
}

#[test]
fn render_target_bytes() {
    check_targets(&Settings::estimate);
}

negative_control!(
    render_target_bytes,
    "the render-sized layers counted at display size",
    expected = "the render-sized targets are not the compositor's",
    check_targets(&|s| Estimate {
        render_targets: s.estimate().display_targets,
        ..s.estimate()
    })
);

fn doc(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/design")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The cells of the table whose header row starts with `header`, below its rule, bold and notes on a name taken off.
fn table(text: &str, header: &str) -> Vec<Vec<String>> {
    text.lines()
        .skip_while(|l| !l.starts_with(header))
        .skip(2)
        .take_while(|l| l.starts_with('|'))
        .map(|l| {
            l.trim_matches('|')
                .split('|')
                .map(|c| c.replace(['*', '`'], "").trim().to_owned())
                .collect()
        })
        .collect()
}

/// A cell's leading number.
fn number(cell: &str) -> f64 {
    let end = cell
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(cell.len());
    cell[..end]
        .parse()
        .unwrap_or_else(|_| panic!("no number leads {cell:?}"))
}

fn gb(bytes: u64) -> f64 {
    bytes as f64 / 1e9
}

fn check_payload(estimate: &Estimator) {
    let rows = table(
        &doc("principia_dd_simstate_payload.md"),
        "| Config (at the stated *render* resolution)",
    );
    assert_eq!(rows.len(), 5, "payload §7's rows");
    for row in rows {
        let display = match row[0].split_whitespace().next() {
            Some("1080p") => DISPLAYS[0],
            Some("4K") => DISPLAYS[2],
            other => panic!("a row at {other:?}"),
        };
        let copies = row[0].split("E=").nth(1).map(number).unwrap_or(0.0) as u32;
        let s = settings(display, 1.0, copies, row[0].contains("FTLE-on"), true);
        let e = estimate(&s);
        let got = [e.state, e.word, e.state + e.word];
        for (cell, got) in row[1..].iter().zip(got) {
            assert!(
                (gb(got) - number(cell)).abs() <= 0.0005 + 1e-9,
                "payload §7's {}: {cell} against {:.4} GB",
                row[0],
                gb(got)
            );
        }
        let checkered = Settings {
            checkerboard: true,
            ..s
        };
        assert_eq!(e, estimate(&checkered), "the checkerboard changed a term");
    }
}

#[test]
fn payload_estimate_table() {
    check_payload(&Settings::estimate);
}

negative_control!(
    payload_estimate_table,
    "the shadow counted as copies of its own",
    expected = "payload §7's",
    check_payload(&|s| {
        let e = s.estimate();
        Estimate {
            state: if s.ftle { 2 * e.state } else { e.state },
            ..e
        }
    })
);

mod checkerboard_saves_nothing {
    use super::*;

    negative_control!(
        payload_estimate_table,
        "a checkerboard credited with half the states",
        expected = "the checkerboard changed a term",
        check_payload(&|s| {
            let e = s.estimate();
            Estimate {
                state: if s.checkerboard { e.state / 2 } else { e.state },
                ..e
            }
        })
    );
}

/// memory_tiers §4's tiers: each one's name, and its settings on a display.
fn tiers(text: &str) -> Vec<(String, impl Fn([u32; 2]) -> Settings)> {
    table(text, "| Tier | render_scale")
        .into_iter()
        .map(|row| {
            let name = row[0].split_whitespace().next().unwrap_or("").to_owned();
            // The word is on from Low up; the document says so of the bottom two in words.
            let word = !row[7].contains("no AA/FTLE/word");
            let (scale, copies) = (number(&row[1]), number(&row[2]) as u32);
            let ftle = row[4] == "on";
            (name, move |d| settings(d, scale, copies, ftle, word))
        })
        .collect()
}

fn check_tiers(total: &dyn Fn(&Settings) -> u64) {
    let text = doc("principia_memory_tiers.md");
    let tiers = tiers(&text);
    let totals = table(&text, "| Tier | 1080p display");
    assert_eq!((tiers.len(), totals.len()), (6, 6), "§4's tiers");
    for ((name, at), row) in tiers.iter().zip(&totals) {
        assert!(row[0].starts_with(name.as_str()), "{name} against {row:?}");
        for (display, cell) in DISPLAYS.into_iter().zip(&row[1..]) {
            let got = gb(total(&at(display)));
            assert!(
                (got - number(cell)).abs() <= 0.005 + 1e-9,
                "memory_tiers §4's {name} at {display:?}: {cell} against {got:.4} GB"
            );
        }
    }
}

#[test]
fn memory_tiers_table() {
    check_tiers(&|s| s.estimate().total());
}

negative_control!(
    memory_tiers_table,
    "a total without its render targets",
    expected = "memory_tiers §4's Potato",
    check_tiers(&|s| {
        let e = s.estimate();
        e.total() - e.display_targets - e.render_targets
    })
);

fn check_reduction(estimate: &Estimator) {
    let share = |n: u32| {
        // 1024 × 1024 pixels: whole levels at every N here, so the levels can be counted one by one.
        let s = Settings {
            n,
            ..settings([1024; 2], 1.0, 0, false, false)
        };
        let mut side = u64::from(1024 / n);
        let mut quads = 0;
        while side > 0 {
            quads += side * side;
            side /= 2;
        }
        let e = estimate(&s);
        assert_eq!(
            e.reduction,
            quads * QUAD_REDUCTION_SIZE as u64,
            "not one reduction a quad at N = {n}"
        );
        e.reduction as f64 / e.state as f64
    };
    let (small, large) = (share(4), share(64));
    assert!(small > 0.05, "{small} of the states at N = 4");
    assert!(large < 0.001, "{large} of the states at N = 64");
}

#[test]
fn reduction_counts_at_small_n() {
    check_reduction(&Settings::estimate);
}

negative_control!(
    reduction_counts_at_small_n,
    "the reductions left out",
    expected = "not one reduction a quad",
    check_reduction(&|s| Estimate {
        reduction: 0,
        ..s.estimate()
    })
);

fn check_fit(fits: &dyn Fn(&Estimate, u64) -> bool) {
    let e = Settings {
        carried: true,
        ..settings(DISPLAYS[0], 1.0, 3, true, true)
    }
    .estimate();
    let sum = e.state
        + e.word
        + e.reduction
        + e.display_targets
        + e.render_targets
        + e.carried
        + e.descriptor
        + e.fixed;
    let need = (sum as f64 * (1.0 + MEMORY_FIT_MARGIN.number())).ceil() as u64;
    assert!(fits(&e, need), "refused the memory it asks for");
    assert!(!fits(&e, need - 1), "fitted in less than its terms ask for");
    let terms: [fn(&mut Estimate) -> &mut u64; 8] = [
        |e| &mut e.state,
        |e| &mut e.word,
        |e| &mut e.reduction,
        |e| &mut e.display_targets,
        |e| &mut e.render_targets,
        |e| &mut e.carried,
        |e| &mut e.descriptor,
        |e| &mut e.fixed,
    ];
    for (k, term) in terms.iter().enumerate() {
        let mut larger = e;
        *term(&mut larger) += 1_000_000_000;
        assert!(!fits(&larger, need), "term {k} is not in the fit");
    }
}

#[test]
fn fit_sums_every_term() {
    check_fit(&Estimate::fits);
}

negative_control!(
    fit_sums_every_term,
    "a fit on the payload and targets alone",
    expected = "fitted in less than its terms ask for",
    check_fit(&|e, available| e.total() <= available)
);
