//! The legend of the stain the frame draws (`engine::contract::legend::drawn`): its swatches are the colours the
//! shader reads, the node's own params over its source's defaults; its shares are the pixels drawn in each class over
//! the pixels drawn in any; and a different colouring gives different keys.
//!
//! Pass criteria, fixed before the run:
//! - the outcome key's nine swatches equal the outcome palette's declared 8-bit codes exactly, and a swatch param
//!   edited on the node, or the other set chosen, is what its entry shows, code for code;
//! - each share equals `100 · count / total` to 1e-12, `total` the pixels of the samples drawn in a class (a failed
//!   decode drawn the background leaves it), and the shares sum to 100 to 1e-9;
//! - the outcome stain gives one categorical key; Outcome × t_end and Outcome × FTLE add the lightness bar and the
//!   ramp's styles; a colour field ramp gives its bar and its styles;
//! - the uniform echo gives two keys of values, the march's and the read side's: each label with the config's own value
//!   as text, a value or a threshold received otherwise than sent the two of them, marked; records that hold no echo
//!   give neither;
//! - Outcome × t_end's bar runs from `t_end_step = 0` to the horizon, white at 0 (low is bright), black at the horizon.

use std::collections::BTreeMap;
use std::sync::Arc;

use engine::contract::legend::drawn::{legend, Frame, NOT_YET, NO_VALUE, OUTCOME};
use engine::contract::legend::{Legend, LegendKey, SwatchStyle, SWATCHES};
use engine::contract::stain::graph::{NodeId, NodeKind, Occupant, StainGraph};
use engine::field::{Cpu, Field, FieldBackend, Outcome, Stored};
use engine::uniform_echo::Echo;
use render::colour::outcome::{self, OKLAB_UNIFORM};
use render::presets::file::Section;
use validation::negative_control;

/// The outcome palette's node in the outcome preset.
const PALETTE: NodeId = NodeId(3);

/// A field of every `state` code with every `detail`, 8 × 4.
fn every_class() -> Field {
    let outcomes = (0..32u32)
        .map(|i| Outcome {
            state: i % 8,
            detail: (i / 8 + i) % 4,
        })
        .collect();
    Field {
        size: [8, 4],
        outcomes,
    }
}

/// How many samples the bars are drawn from.
const BAR: usize = 16;

/// `g`'s legend over `field`, sample `i` drawn on `weights[i]` pixels, no records, no measured range.
fn legend_of(g: &StainGraph, field: &Field, weights: &[u64], horizon_steps: u32) -> Legend {
    legend(
        &Frame {
            graph: g,
            field,
            records: None,
            ranges: &BTreeMap::new(),
            horizon_steps,
            bar_samples: BAR,
        },
        weights,
    )
}

/// The categorical key's entries as label and flat colour.
fn flat(key: &LegendKey) -> Vec<(String, [u8; 3])> {
    let LegendKey::Categorical { entries, .. } = key else {
        panic!("not a categorical key: {key:?}");
    };
    entries
        .iter()
        .map(|e| match e.swatch {
            SwatchStyle::Flat(c) => (e.label.clone(), c),
            other => panic!("`{}` drawn {other:?}, not flat", e.label),
        })
        .collect()
}

/// Asserts the outcome key of `l` shows `swatches`, label and colour, in order.
fn check_swatches(l: &Legend, swatches: &[outcome::Swatch; outcome::K]) {
    let want: Vec<(String, [u8; 3])> = swatches
        .iter()
        .map(|s| (s.label.to_owned(), s.srgb8))
        .collect();
    assert_eq!(flat(&l.keys[0]), want, "a swatch is not the drawn colour");
}

fn outcome_graph() -> StainGraph {
    engine::presets::outcome().expect("the outcome stain")
}

/// The outcome stain with swatch `param` set to linear red.
fn edited(param: &str) -> StainGraph {
    let mut g = outcome_graph();
    g.set_param(PALETTE, param, vec![1.0, 0.0, 0.0])
        .expect("a colour");
    g
}

#[test]
fn drawn_outcome_swatches_are_the_shaders() {
    let field = every_class();
    let ones = vec![1; 32];
    let l = legend_of(&outcome_graph(), &field, &ones, 0);
    assert_eq!(l.keys.len(), 1, "{l:?}");
    let LegendKey::Categorical { title, .. } = &l.keys[0] else {
        panic!("{l:?}")
    };
    assert_eq!(title, OUTCOME);
    check_swatches(&l, &SWATCHES);
    // An edited swatch is drawn as edited, and the others as declared.
    let param = SWATCHES[6].param;
    let l = legend_of(&edited(param), &field, &ones, 0);
    let mut want = *SWATCHES;
    want[6].srgb8 = [255, 0, 0];
    check_swatches(&l, &want);
    // The other set.
    let mut g = outcome_graph();
    g.set_param(PALETTE, outcome::set_param(), vec![1.0])
        .expect("a set");
    check_swatches(&legend_of(&g, &field, &ones, 0), &OKLAB_UNIFORM);
}

negative_control!(
    drawn_outcome_swatches_are_the_shaders,
    "a palette edited on the node, held to the declared palette, fails",
    expected = "a swatch is not the drawn colour",
    check_swatches(
        &legend_of(&edited(SWATCHES[6].param), &every_class(), &[1; 32], 0),
        &SWATCHES
    )
);

/// Asserts the outcome key's shares are the weighted counts of `field`'s classes over the pixels drawn in a class.
fn check_shares(l: &Legend, field: &Field, weights: &[u64]) {
    let mut counts = [0u64; outcome::K];
    for (o, &w) in field.outcomes.iter().zip(weights) {
        if let outcome::Shown::Swatch(k) = outcome::shown(o.state, o.detail, false) {
            counts[k] += w;
        }
    }
    let total: u64 = counts.iter().sum();
    let LegendKey::Categorical { entries, .. } = &l.keys[0] else {
        panic!("{l:?}")
    };
    for (e, &c) in entries.iter().zip(&counts) {
        let want = 100.0 * c as f64 / total as f64;
        assert!(
            (e.share - want).abs() < 1e-12,
            "`{}`'s share {} is not its pixels' {want}",
            e.label,
            e.share
        );
    }
    let sum: f64 = entries.iter().map(|e| e.share).sum();
    assert!((sum - 100.0).abs() < 1e-9, "the shares sum to {sum}");
}

/// Weights all different, so a share read off the wrong sample is caught.
fn weights() -> Vec<u64> {
    (1..=32).map(|i| i * i).collect()
}

#[test]
fn drawn_outcome_shares_are_pixel_counts() {
    let field = every_class();
    let w = weights();
    let l = legend_of(&outcome_graph(), &field, &w, 0);
    check_shares(&l, &field, &w);
    // A failed decode is drawn the background: it is in no share.
    let failed = outcome::code("decode_failed");
    assert!(field.outcomes.iter().any(|o| o.state == failed));
    // No pixel drawn in a class: every share undefined, never 0.
    let blank = Field {
        size: [2, 1],
        outcomes: vec![
            Outcome {
                state: failed,
                detail: 0
            };
            2
        ],
    };
    let l = legend_of(&outcome_graph(), &blank, &[4, 4], 0);
    let LegendKey::Categorical { entries, .. } = &l.keys[0] else {
        panic!("{l:?}")
    };
    assert!(entries.iter().all(|e| e.share.is_nan()), "{entries:?}");
}

negative_control!(
    drawn_outcome_shares_are_pixel_counts,
    "shares held to the samples' weights in another order fail",
    expected = "is not its pixels'",
    {
        let field = every_class();
        let w = weights();
        let mut reversed = w.clone();
        reversed.reverse();
        check_shares(
            &legend_of(&outcome_graph(), &field, &w, 0),
            &field,
            &reversed,
        )
    }
);

/// Each key's kind and title, in order.
fn kinds(l: &Legend) -> Vec<(&'static str, String)> {
    l.keys
        .iter()
        .map(|k| match k {
            LegendKey::Categorical { title, entries } => (
                "categorical",
                format!(
                    "{title}: {}",
                    entries
                        .iter()
                        .map(|e| e.label.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            ),
            LegendKey::Ramp { title, .. } => ("ramp", title.clone()),
            LegendKey::Number { title, .. } => ("number", title.clone()),
            LegendKey::Values { title, .. } => ("values", title.clone()),
            LegendKey::Chart { title, .. } => ("chart", title.clone()),
        })
        .collect()
}

/// A colour field ramp on its default field, straight into OUT.
fn field_ramp() -> StainGraph {
    let mut g = StainGraph::new();
    let ramp = g
        .add(
            NodeKind::Map,
            Occupant::Named(render::registry::FIELD_RAMP.to_owned()),
        )
        .expect("a ramp");
    g.connect(ramp, NodeId(0), 0).expect("into OUT");
    g
}

fn outcome_keys() -> Vec<(&'static str, String)> {
    let labels: Vec<&str> = SWATCHES.iter().map(|s| s.label).collect();
    vec![("categorical", format!("{OUTCOME}: {}", labels.join(", ")))]
}

fn with_lightness(field: &str) -> Vec<(&'static str, String)> {
    let mut keys = outcome_keys();
    keys.push(("ramp", format!("lightness · {field}")));
    keys.push((
        "categorical",
        format!("{field} · styles: {NOT_YET}, {NO_VALUE}"),
    ));
    keys
}

fn check_kinds(g: &StainGraph, want: &[(&'static str, String)]) {
    let l = legend_of(g, &every_class(), &[1; 32], 400);
    assert_eq!(kinds(&l), want, "the keys are not the colouring's");
}

#[test]
fn drawn_switching_colouring_changes_the_keys() {
    check_kinds(&outcome_graph(), &outcome_keys());
    check_kinds(
        &engine::presets::outcome_t_end().expect("a graph"),
        &with_lightness("t_end_step"),
    );
    let ftle = engine::contract::stain::preset::graph(Section::Production, "outcome_ftle")
        .expect("Outcome × FTLE");
    check_kinds(&ftle, &with_lightness("ftle"));
    check_kinds(
        &field_ramp(),
        &[
            ("ramp", "ftle".to_owned()),
            (
                "categorical",
                format!("ftle · styles: {NOT_YET}, {NO_VALUE}"),
            ),
        ],
    );
}

negative_control!(
    drawn_switching_colouring_changes_the_keys,
    "Outcome × t_end held to the outcome stain's keys fails",
    expected = "the keys are not the colouring's",
    check_kinds(
        &engine::presets::outcome_t_end().expect("a graph"),
        &outcome_keys()
    )
);

/// Asserts Outcome × t_end's bar spans `[0, horizon]`, white at 0 and black at the horizon.
fn check_t_end_bar(g: &StainGraph) {
    let l = legend_of(g, &every_class(), &[1; 32], 400);
    let Some(LegendKey::Ramp {
        lo,
        hi,
        lo_note,
        hi_note,
        samples,
        ..
    }) = l.keys.get(1)
    else {
        panic!("no bar: {l:?}");
    };
    assert_eq!((*lo, *hi), (0.0, 400.0), "the bar's ends");
    assert_eq!(samples.len(), BAR, "the bar's samples");
    assert_eq!(
        (samples[0], *samples.last().expect("samples")),
        ([255; 3], [0; 3]),
        "the bar does not run white to black"
    );
    assert_eq!((lo_note.as_str(), hi_note.as_str()), ("light", "dark"));
}

#[test]
fn drawn_lightness_bar_is_the_combiners() {
    check_t_end_bar(&engine::presets::outcome_t_end().expect("a graph"));
}

negative_control!(
    drawn_lightness_bar_is_the_combiners,
    "the polarity flipped on the node runs the bar the other way and fails",
    expected = "the bar does not run white to black",
    {
        let mut g = engine::presets::outcome_t_end().expect("a graph");
        g.set_param(NodeId(4), "polarity", vec![0.0])
            .expect("a polarity");
        check_t_end_bar(&g)
    }
);

/// Marches a picture to 1, breaks its echo by `edit`, and checks the uniform echo's keys: `blocks` and `thresholds` are
/// what those two entries must read, and whether each is marked.
fn check_echo(edit: fn(&mut Echo), blocks: (&str, bool), thresholds: (&str, bool)) {
    let sim = validation::three_arm::zero_view(1.0);
    let mut stored = Cpu.stored(&sim, [2, 2]).expect("the records");
    edit(Arc::make_mut(stored.echo.as_mut().expect("an echo")));
    let graph = engine::presets::named_view(render::registry::UNIFORM_ECHO).expect("the view");
    let keys = |stored: &Stored| {
        let frame = Frame {
            graph: &graph,
            field: &stored.field,
            records: Some(stored),
            ranges: &BTreeMap::new(),
            horizon_steps: stored.read.horizon_steps,
            bar_samples: BAR,
        };
        legend(&frame, &[1; 4])
    };
    let l = keys(&stored);
    let titles = [
        ("values", "march".to_owned()),
        ("values", "read side".to_owned()),
    ];
    assert_eq!(kinds(&l), titles);
    let entry = |key: usize, label: &str| {
        let LegendKey::Values { entries, .. } = &l.keys[key] else {
            unreachable!("both keys are values");
        };
        let e = entries.iter().find(|e| e.label == label);
        let e = e.unwrap_or_else(|| panic!("no `{label}`: {entries:?}"));
        (e.value.clone(), e.differs)
    };
    let read = |value: &str, differs: bool| (value.to_owned(), differs);
    assert_eq!(entry(0, "tick"), read("0.001", false));
    assert_eq!(entry(0, "landings"), read("8", false));
    assert_eq!(entry(0, "horizon tick"), read("1000", false));
    assert_eq!(entry(0, "Δ_sync"), read("0.125", false));
    assert_eq!(entry(0, "blocks"), read(blocks.0, blocks.1), "the blocks");
    assert_eq!(
        entry(0, "N_sub thresholds"),
        read(thresholds.0, thresholds.1),
        "the thresholds"
    );
    assert_eq!(entry(1, "dt_macro"), read("0.001", false));
    assert_eq!(entry(1, "horizon steps"), read("1000", false));
    assert_eq!(entry(1, "ensemble"), read("off", false));
    stored.echo = None;
    assert!(
        !kinds(&keys(&stored))
            .iter()
            .any(|(kind, _)| *kind == "values"),
        "values of no echo"
    );
}

#[test]
fn the_uniform_echos_keys_are_the_marchs_values() {
    let sent = kernel_blocks().to_string();
    check_echo(|_| (), (&sent, false), ("256", false));
    check_echo(
        |e| {
            e.received.march[6] += 1;
            e.received.thresholds[40] ^= 1;
        },
        (&format!("{sent} ≠ {}", kernel_blocks() + 1), true),
        ("256 ≠ 255", true),
    );
}

/// The blocks a march of [`check_echo`]'s config is sent.
fn kernel_blocks() -> u32 {
    let sim = validation::three_arm::zero_view(1.0);
    let echo = Cpu.stored(&sim, [2, 2]).expect("the records").echo;
    echo.expect("an echo").sent.march[6]
}

negative_control!(
    the_uniform_echos_keys_are_the_marchs_values,
    "a threshold received otherwise than sent",
    expected = "the thresholds",
    check_echo(
        |e| e.received.thresholds[40] ^= 1,
        (&kernel_blocks().to_string(), false),
        ("256", false)
    )
);
