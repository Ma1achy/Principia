//! `mock_legend_keys` (REQ-GUI-157's Legend frame; render_gui_spec §G2, §G6; R-399; R-444, R-446, R-467): the mock
//! evaluates its fake stain into the legend's keys, walking back from OUT, one key per dimension in order; the outcome
//! key is the nine classes, each a flat swatch, the black one `#141418`, with no "forbidden region" key (R-467) and no
//! "degenerate", "collision @ t=0", "running" or `sim_failed` key and no "not yet" swatch; the mock's fake samples take
//! only classes of the nine; the GUI draws exactly the keys it receives, in order, and an empty list as an empty frame;
//! adding a dimension or removing brightness changes the keys drawn; a `running` class, which another field's key may
//! show, is drawn as the "not yet" style, its grey with the dot stipple of `debug_not_yet`'s CPU mirror, never one flat
//! colour. Each check also runs on an input it must reject (R-176, through `rejects`).

use std::sync::Arc;

use eframe::egui::{self, pos2, vec2, Rect};
use engine::contract::display;
use engine::contract::legend::{
    not_yet_dot_at, Legend, LegendEntry, LegendKey, SwatchStyle, NOT_YET_DOT_SRGB8, NOT_YET_SRGB8,
    SWATCHES,
};

use super::support::{frame_texts, headless, mock_app, rejects};
use crate::app::App;
use crate::capture::{render_frame, FORMAT, PIXELS_PER_POINT};
use crate::explore::legend::{
    entry_rect, key_height, key_rects, not_yet_mesh, ramp_mesh, share, COLUMNS, MARGIN, ROW_H,
    SWATCH, TITLE,
};
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::canvas::MockCanvas;
use crate::mock::legend::{
    brightness, default_stain, evaluate, Class, Dimension, FakeStain, DARKEST, RAMP_SAMPLES,
};
use crate::mock::sample::FATES;
use crate::mock::MockEngine;
use crate::side::{EngineSide, MockSide};

/// The key R-467 took out of the outcome legend.
const FORBIDDEN: &str = "forbidden region";

/// The label of the outcome swatch `param`.
fn label(param: &str) -> String {
    SWATCHES
        .iter()
        .find(|s| s.param == param)
        .unwrap()
        .label
        .to_owned()
}

/// The keys' titles and, for a categorical key, its labels, in order.
fn outline(legend: &Legend) -> Vec<(String, Vec<String>)> {
    legend
        .keys
        .iter()
        .map(|k| match k {
            LegendKey::Categorical { title, entries } => (
                title.clone(),
                entries.iter().map(|e| e.label.clone()).collect(),
            ),
            LegendKey::Ramp { title, .. }
            | LegendKey::Number { title, .. }
            | LegendKey::Values { title, .. }
            | LegendKey::Chart { title, .. } => (title.clone(), Vec::new()),
        })
        .collect()
}

#[test]
fn mock_legend_keys_exact_keys_in_order() {
    let legend = evaluate(&default_stain());
    let classes = [
        "bounded",
        "collision_pair_2",
        "collision_pair_1",
        "collision_pair_0",
        "triple_collision",
        "escape_body_0",
        "escape_body_1",
        "escape_body_2",
        "triple_ejection",
    ];
    assert_eq!(
        classes,
        SWATCHES.map(|s| s.param),
        "the nine, in §1.4's order"
    );
    let labels: Vec<String> = classes.iter().map(|c| label(c)).collect();
    let want = vec![
        ("outcome".to_owned(), labels),
        ("brightness · t_end".to_owned(), Vec::new()),
    ];
    assert_eq!(outline(&legend), want);
    rejects("the keys in another order", || {
        let mut other = want.clone();
        other.reverse();
        assert_eq!(outline(&legend), other)
    });
    rejects("a legend that keeps the forbidden key", || {
        let mut kept = want.clone();
        kept[0].1.push(FORBIDDEN.to_owned());
        assert_eq!(outline(&legend), kept)
    });
    let LegendKey::Categorical { entries, .. } = &legend.keys[0] else {
        panic!("the first key is the outcome class")
    };
    // The shares are the weights over their sum, in percent, the nine's, a pixel that is not part of the chart having
    // none; every swatch is its palette colour, flat, and none is the hatch.
    let total: f64 = entries.iter().map(|e| e.share).sum();
    assert!((total - 100.0).abs() < 1e-9, "{total}");
    let weights: f64 = [31.2, 6.4, 5.9, 6.3, 0.9, 11.0, 24.8, 12.1, 1.4]
        .iter()
        .sum();
    assert!(
        (entries[0].share - 100.0 * 31.2 / weights).abs() < 1e-9,
        "{}",
        entries[0].share
    );
    for (entry, class) in entries.iter().zip(classes) {
        let srgb = SWATCHES.iter().find(|s| s.param == class).unwrap().srgb8;
        assert_eq!(entry.swatch, SwatchStyle::Flat(srgb), "{class}");
    }
    assert_eq!(
        (entries[0].label.as_str(), entries[0].swatch),
        (
            "bounded / nothing yet",
            SwatchStyle::Flat([0x14, 0x14, 0x18])
        ),
        "the black one"
    );
    assert_eq!(entries.len(), 9, "the nine and nothing else");
    assert!(!entries.iter().any(|e| e.swatch == SwatchStyle::Hatch));
    assert!(entries.iter().all(|e| e.count.is_none()), "shares only");
    for gone in ["degenerate", "collision @ t=0", "running", "sim_failed"] {
        assert!(!entries.iter().any(|e| e.label == gone), "a \"{gone}\" key");
    }
    assert!(
        !entries.iter().any(|e| e.swatch == SwatchStyle::NotYet),
        "a \"not yet\" swatch"
    );
    rejects("a running key beside the nine", || {
        let mut stain = default_stain();
        let Dimension::Categorical { classes, .. } = &mut stain.out[0] else {
            panic!()
        };
        classes.push((Class::Running, 0.6));
        let LegendKey::Categorical { entries, .. } = &evaluate(&stain).keys[0] else {
            panic!()
        };
        assert!(!entries.iter().any(|e| e.swatch == SwatchStyle::NotYet));
    });
    // The bar: full at 0, darkest at 50, its samples falling between; its ends read as their numbers alone.
    let LegendKey::Ramp {
        lo,
        hi,
        lo_note,
        hi_note,
        samples,
        ..
    } = &legend.keys[1]
    else {
        panic!("the second key is the bar")
    };
    assert_eq!(
        (*lo, *hi, lo_note.as_str(), hi_note.as_str()),
        (0.0, 50.0, "", "")
    );
    assert_eq!(samples.len(), RAMP_SAMPLES);
    assert_eq!(samples[0], [255; 3]);
    let dark = (DARKEST * 255.0).round() as u8;
    assert_eq!(*samples.last().unwrap(), [dark; 3]);
    assert!(
        samples.windows(2).all(|w| w[1][0] <= w[0][0]),
        "darker to the right"
    );
}

/// Checks that every fate in `fates` is a class of the nine (colour_composition §1.4; R-444).
fn check_fates(fates: &[&str]) {
    for fate in fates {
        assert!(
            SWATCHES.iter().any(|s| s.param == *fate),
            "the fake samples' fate `{fate}`"
        );
    }
}

#[test]
fn mock_legend_keys_fake_samples_take_the_nine() {
    check_fates(&FATES);
    rejects("a fate removed by R-445 and R-446", || {
        check_fates(&["degenerate", "collision_at_start"])
    });
}

#[test]
fn mock_legend_keys_brightness_and_shares_at_their_edges() {
    assert_eq!(brightness(0.0, 0.0, 50.0), 1.0);
    assert!((brightness(50.0, 0.0, 50.0) - DARKEST).abs() < 1e-12);
    assert!((brightness(25.0, 0.0, 50.0) - (1.0 - 0.5 * (1.0 - DARKEST))).abs() < 1e-12);
    assert_eq!(brightness(-1.0, 0.0, 50.0), 1.0, "clamped below");
    assert!(
        (brightness(51.0, 0.0, 50.0) - DARKEST).abs() < 1e-12,
        "clamped above"
    );
    rejects("a channel brightest at the end", || {
        assert_eq!(brightness(50.0, 0.0, 50.0), 1.0)
    });
    // No weight at all: every share 0.
    let empty = FakeStain {
        out: vec![Dimension::Categorical {
            title: "nothing",
            classes: vec![(Class::Swatch("bounded"), 0.0), (Class::Running, 0.0)],
        }],
    };
    let LegendKey::Categorical { entries, .. } = &evaluate(&empty).keys[0] else {
        panic!()
    };
    assert!(entries.iter().all(|e| e.share == 0.0));
    // A one-sample bar and an empty one draw.
    let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 10.0));
    assert!(ramp_mesh(bar, &[]).is_empty());
    assert_eq!(ramp_mesh(bar, &[[9; 3]]).vertices.len(), 2);
    let mesh = ramp_mesh(bar, &[[0; 3], [128; 3], [255; 3]]);
    assert_eq!(mesh.vertices.len(), 6);
    assert_eq!(mesh.indices.len(), 12);
    assert_eq!(
        mesh.vertices[4].pos.x, 100.0,
        "the last sample at the bar's right end"
    );
    assert_eq!(share(31.24), "31.2");
}

/// The app with the mock's stain `stain`, after a frame that reads it.
fn with_stain(stain: FakeStain) -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    app.side().engine().set_stain(stain);
    let mut h = headless();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    (app, h)
}

#[test]
fn mock_legend_keys_the_gui_draws_what_it_receives() {
    let (mut app, mut h) = with_stain(default_stain());
    let texts = frame_texts(&mut h, &mut app);
    assert!(texts.iter().any(|t| t == TITLE));
    assert!(texts.iter().any(|t| t == "outcome"), "{texts:?}");
    assert!(!texts.iter().any(|t| t == FORBIDDEN));
    assert!(
        texts.iter().any(|t| t == "31.2"),
        "bounded's share: {texts:?}"
    );
    assert!(
        !texts.iter().any(|t| t.contains("Fate")),
        "called Legend, never Fate"
    );
    // Another dimension, added: drawn after the others.
    let mut more = default_stain();
    more.out.push(Dimension::Categorical {
        title: "colour · stability",
        classes: vec![(Class::Swatch("bounded"), 1.0)],
    });
    assert_eq!(evaluate(&more).keys.len(), 3);
    let (mut app, mut h) = with_stain(more);
    let texts = frame_texts(&mut h, &mut app);
    let at = |t: &str| texts.iter().position(|x| x == t);
    assert!(at("colour · stability").is_some(), "the new key: {texts:?}");
    assert!(at("outcome") < at("colour · stability"), "in OUT's order");
    // Brightness removed: no bar.
    let mut fewer = default_stain();
    fewer.out.pop();
    let (mut app, mut h) = with_stain(fewer.clone());
    let texts = frame_texts(&mut h, &mut app);
    assert_eq!(app.snapshot().legend, evaluate(&fewer));
    assert_eq!(app.snapshot().legend.keys.len(), 1);
    assert!(!texts.iter().any(|t| t.contains("brightness")), "{texts:?}");
    rejects("a legend that keeps its own bar", || {
        assert!(texts.iter().any(|t| t.contains("brightness")))
    });
    // None: an empty frame, its title only.
    let (mut app, mut h) = with_stain(FakeStain { out: Vec::new() });
    let texts = frame_texts(&mut h, &mut app);
    assert!(app.snapshot().legend.keys.is_empty());
    assert!(texts.iter().any(|t| t == TITLE));
    assert!(!texts.iter().any(|t| t == FORBIDDEN || t == "outcome"));
}

#[test]
fn mock_legend_keys_layout() {
    let body = Rect::from_min_size(pos2(10.0, 20.0), vec2(400.0, 300.0));
    let legend = evaluate(&default_stain());
    let rects = key_rects(&legend, body);
    assert_eq!(rects.len(), 2);
    assert!(rects[0].max.y < rects[1].min.y, "top to bottom");
    assert_eq!(rects[0].height(), key_height(&legend.keys[0]));
    // Nine entries in two columns: five rows and the title's.
    assert_eq!(key_height(&legend.keys[0]), ROW_H * 6.0);
    let odd = LegendKey::Categorical {
        title: String::new(),
        entries: vec![
            LegendEntry {
                label: String::new(),
                swatch: SwatchStyle::NotYet,
                share: 0.0,
                count: None,
            };
            3
        ],
    };
    assert_eq!(key_height(&odd), ROW_H * 3.0, "three entries take two rows");
    assert!(key_rects(&Legend::default(), body).is_empty());
    let origin = pos2(0.0, 0.0);
    assert_eq!(entry_rect(400.0, origin, 0).min, origin);
    assert_eq!(entry_rect(400.0, origin, 1).min, pos2(200.0, 0.0));
    assert_eq!(entry_rect(400.0, origin, COLUMNS).min, pos2(0.0, ROW_H));
    rejects("entries in one column", || {
        assert_eq!(entry_rect(400.0, origin, 1).min, pos2(0.0, ROW_H))
    });
}

// --- The "not yet" style: running, never one flat colour (R-399), in a key of another field (R-446) ----------------------

#[test]
fn mock_legend_keys_running_is_the_not_yet_stipple() {
    // The mesh: the grey, and a dot on each pixel the mirror dots.
    let rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(SWATCH, SWATCH));
    let mesh = not_yet_mesh(rect, PIXELS_PER_POINT);
    let px = |v: f32| (v * PIXELS_PER_POINT).round() as i64;
    let mut dots = 0;
    for y in px(rect.min.y)..px(rect.max.y) {
        for x in px(rect.min.x)..px(rect.max.x) {
            dots += usize::from(not_yet_dot_at([x as f64 + 0.5, y as f64 + 0.5]));
        }
    }
    assert!(dots > 0);
    assert_eq!(
        mesh.vertices.len(),
        4 * (1 + dots),
        "the grey and one quad per dot"
    );
    let grey = egui::Color32::from_rgb(NOT_YET_SRGB8[0], NOT_YET_SRGB8[1], NOT_YET_SRGB8[2]);
    let dot = egui::Color32::from_rgb(
        NOT_YET_DOT_SRGB8[0],
        NOT_YET_DOT_SRGB8[1],
        NOT_YET_DOT_SRGB8[2],
    );
    assert!(mesh.vertices[..4].iter().all(|v| v.color == grey));
    assert!(mesh.vertices[4..].iter().all(|v| v.color == dot));
    rejects("a flat swatch", || assert_eq!(mesh.vertices.len(), 4));
    // On the screen: the running swatch's pixels are the grey and the dot, both, as the mirror places them.
    let canvas = Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"));
    let mut app = App::new(
        MockSide::new(MockEngine::frozen(), Some(canvas.clone())),
        FORMAT,
    );
    // The outcome key has no running class since R-446; a key of another field, set first, shows it. The bar is left
    // out, so the keys fit the panel and are drawn where `key_rects` puts them, not scrolled.
    let mut stain = default_stain();
    stain.out.pop();
    stain.out.insert(
        0,
        Dimension::Categorical {
            title: "colour · d_min",
            classes: vec![(Class::Swatch("bounded"), 1.0), (Class::Running, 1.0)],
        },
    );
    app.side().engine().set_stain(stain);
    let mut h = headless();
    for _ in 0..2 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let shot = render_frame(&canvas, &mut app, &mut h);
    let legend = app.snapshot().legend.clone();
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    let body = layout.legend.shrink(MARGIN);
    let area = key_rects(&legend, body)[0];
    let LegendKey::Categorical { entries, .. } = &legend.keys[0] else {
        panic!()
    };
    let i = entries
        .iter()
        .position(|e| e.swatch == SwatchStyle::NotYet)
        .unwrap();
    let cell = entry_rect(area.width(), area.min + vec2(0.0, ROW_H), i);
    let square = Rect::from_center_size(
        pos2(cell.min.x + SWATCH / 2.0, cell.center().y),
        vec2(SWATCH, SWATCH),
    )
    .shrink(2.0);
    let (mut seen_grey, mut seen_dot, mut wrong) = (0, 0, 0);
    for y in px(square.min.y)..px(square.max.y) {
        for x in px(square.min.x)..px(square.max.x) {
            let i = (y as usize * shot.size[0] as usize + x as usize) * 4;
            let p = [shot.rgba[i], shot.rgba[i + 1], shot.rgba[i + 2]];
            let want = if not_yet_dot_at([x as f64 + 0.5, y as f64 + 0.5]) {
                NOT_YET_DOT_SRGB8
            } else {
                NOT_YET_SRGB8
            };
            if p == NOT_YET_SRGB8 {
                seen_grey += 1;
            } else if p == NOT_YET_DOT_SRGB8 {
                seen_dot += 1;
            }
            if p != want {
                wrong += 1;
            }
        }
    }
    assert!(
        seen_grey > 0 && seen_dot > 0,
        "grey {seen_grey}, dots {seen_dot}"
    );
    assert_eq!(wrong, 0, "every pixel as the mirror places it");
    rejects("one flat colour", || assert_eq!(seen_dot, 0));
}

/// Checks that every key of `legend` reads the display module's names (R-449; REQ-GUI-188): an outcome swatch its
/// class name, the black one "bounded / nothing yet", and that no label shows an internal id.
fn check_keys_read_the_module(legend: &Legend) {
    for key in &legend.keys {
        let LegendKey::Categorical { entries, .. } = key else {
            continue;
        };
        for e in entries {
            assert!(
                !display::shows_an_internal_id(&e.label),
                "the key `{}` shows an internal id",
                e.label
            );
            if let SwatchStyle::Flat(srgb) = e.swatch {
                let s = SWATCHES
                    .iter()
                    .find(|s| s.srgb8 == srgb)
                    .unwrap_or_else(|| panic!("no swatch of `{}`", e.label));
                assert_eq!(
                    Some(e.label.as_str()),
                    display::class_name_of(s.state, s.detail),
                    "the key of `{}`",
                    s.param
                );
            }
        }
    }
}

#[test]
fn mock_legend_keys_read_the_display_names() {
    let legend = evaluate(&default_stain());
    check_keys_read_the_module(&legend);
    let LegendKey::Categorical { entries, .. } = &legend.keys[0] else {
        panic!("the first key is the outcome class")
    };
    let labels: Vec<&str> = entries.iter().map(|e| e.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "bounded / nothing yet",
            "collision 1–2",
            "collision 1–3",
            "collision 2–3",
            "triple collision",
            "escape body 1",
            "escape body 2",
            "escape body 3",
            "triple ejection",
        ]
    );
    // A running key, which another field's legend may show, reads the function's name too.
    let running = evaluate(&FakeStain {
        out: vec![Dimension::Categorical {
            title: "colour · d_min",
            classes: vec![(Class::Running, 1.0)],
        }],
    });
    assert_eq!(outline(&running)[0].1, ["running"]);
    // The legend the GUI draws: none of its texts shows an internal id.
    let mut h = headless();
    let mut app = mock_app();
    for t in frame_texts(&mut h, &mut app) {
        assert!(!display::shows_an_internal_id(&t), "the frame draws `{t}`");
    }
    rejects("a key written 0-based", || {
        let mut l = legend.clone();
        if let LegendKey::Categorical { entries, .. } = &mut l.keys[0] {
            entries[5].label = "escape body 0".to_owned();
        }
        check_keys_read_the_module(&l)
    });
    rejects("a key named by its pair id", || {
        let mut l = legend.clone();
        if let LegendKey::Categorical { entries, .. } = &mut l.keys[0] {
            entries[1].label = "collision pair 2".to_owned();
        }
        check_keys_read_the_module(&l)
    });
}

mod drawn_legend_key {
    use std::sync::Arc;

    use crate::app::App;
    use crate::capture::{render_frame, Shot, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::canvas::MockCanvas;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{self, Event, Rect};
    use engine::contract::interface::EngineInterface;
    use engine::contract::legend::debug_invalid;
    use engine::contract::set_field::{Edit, RenderField, SetField};

    /// Nine classes as shown, in §1.4's order, with their sRGB swatches.
    const CLASSES: [(&str, u32); 9] = [
        ("bounded / nothing yet", 0x141418),
        ("collision 1–2", 0xDE2D2D),
        ("collision 1–3", 0x2EBC4E),
        ("collision 2–3", 0x3462E0),
        ("triple collision", 0xF29620),
        ("escape body 1", 0xF0DE32),
        ("escape body 2", 0xE034C6),
        ("escape body 3", 0x30C8DC),
        ("triple ejection", 0x611597),
    ];

    /// The forbidden-region key's label, which the presentation legend lacks (render_gui_spec §G6).
    const FORBIDDEN: &str = "forbidden region";

    /// The debug view's "Debug" key's entry for the pixels the chart classifies as not a system, in the hatch style
    ///.
    const DEBUG_FORBIDDEN: &str = "forbidden (chart)";

    /// The keys the outcome legend lacks.
    const REMOVED: [&str; 6] = [
        "degenerate",
        "collision @ t=0",
        "running",
        "sim_failed",
        "not yet",
        "body 0",
    ];

    /// The hatch's two colours, 8-bit sRGB.
    const HATCH: [[u8; 3]; 2] = [[0x9B, 0x00, 0xFF], [0x48, 0xFF, 0xFF]];

    fn rgb8(h: u32) -> [u8; 3] {
        [(h >> 16) as u8, (h >> 8) as u8, h as u8]
    }

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    struct Rig {
        app: App<MockSide>,
        h: Headless,
    }

    impl Rig {
        /// The app on the frozen mock, View › Debug view `debug`.
        fn new(canvas: Option<Arc<MockCanvas>>, debug: bool) -> Self {
            let mut engine = MockEngine::frozen();
            if debug {
                engine.set_field(SetField {
                    edit: Edit::Render(RenderField::DebugView(true)),
                    no_history: false,
                });
            }
            let mut rig = Rig {
                app: App::new(MockSide::new(engine, canvas), FORMAT),
                h: Headless::new(SIZE, PIXELS_PER_POINT),
            };
            for _ in 0..2 {
                let _ = rig.h.frame(&mut rig.app, Vec::new());
            }
            let _ = rig.h.frame(&mut rig.app, vec![Event::PointerGone]);
            for _ in 0..2 {
                let _ = rig.h.frame(&mut rig.app, Vec::new());
            }
            rig
        }

        /// The texts drawn inside the legend, top to bottom then left to right, with their rects in points.
        fn legend_texts(&mut self) -> Vec<(String, Rect)> {
            let legend = layout().legend;
            let out = self.h.frame(&mut self.app, Vec::new());
            let mut flat = Vec::new();
            for clipped in &out.shapes {
                flatten(&clipped.shape, &mut flat);
            }
            let mut t: Vec<(String, Rect)> = flat
                .into_iter()
                .filter_map(|s| match &s {
                    egui::Shape::Text(t) => {
                        Some((t.galley.text().to_owned(), s.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .filter(|(_, r)| legend.expand(1.0).contains_rect(*r))
                .collect();
            t.sort_by(|a, b| {
                (a.1.min.y.round() as i64, a.1.min.x as i64)
                    .cmp(&(b.1.min.y.round() as i64, b.1.min.x as i64))
            });
            t
        }
    }

    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }

    fn layout() -> Layout {
        Layout::new(
            Headless::new(SIZE, PIXELS_PER_POINT).screen(),
            PIXELS_PER_POINT,
        )
    }

    /// The legend's texts hold the nine classes in order, and none of the removed keys, "forbidden region" among them
    ///.
    fn check_outcome_key(texts: &[String]) {
        let mut at = 0;
        for name in CLASSES.iter().map(|c| c.0) {
            at += texts[at..]
                .iter()
                .position(|t| t == name)
                .unwrap_or_else(|| panic!("the legend has no `{name}` in order: {texts:?}"))
                + 1;
        }
        for gone in REMOVED {
            assert!(
                !texts.iter().any(|t| t.to_lowercase().contains(gone)),
                "the legend draws `{gone}`, which / removed: {texts:?}"
            );
        }
        assert!(
            !texts.iter().any(|t| t.to_lowercase().contains(FORBIDDEN)),
            "the legend draws `{FORBIDDEN}`, which removed: {texts:?}"
        );
    }

    #[test]
    fn legend_outcome_key() {
        let mut rig = Rig::new(None, false);
        let texts: Vec<String> = rig.legend_texts().into_iter().map(|(t, _)| t).collect();
        check_outcome_key(&texts);
        rejects("a legend with the degenerate key", || {
            let mut t = texts.clone();
            t.push("degenerate".to_owned());
            check_outcome_key(&t)
        });
        rejects("a legend that keeps the forbidden region", || {
            let mut t = texts.clone();
            t.push(FORBIDDEN.to_owned());
            check_outcome_key(&t)
        });
        rejects("a legend without a class", || {
            let t: Vec<String> = texts
                .iter()
                .filter(|t| *t != "triple ejection")
                .cloned()
                .collect();
            check_outcome_key(&t)
        });
        rejects("a legend with two classes swapped", || {
            let mut t = texts.clone();
            let a = t.iter().position(|x| x == "escape body 1").unwrap();
            let b = t.iter().position(|x| x == "escape body 3").unwrap();
            t.swap(a, b);
            check_outcome_key(&t)
        });
    }

    fn px(shot: &Shot, x: usize, y: usize) -> [u8; 3] {
        let i = (y * shot.size[0] as usize + x) * 4;
        [shot.rgba[i], shot.rgba[i + 1], shot.rgba[i + 2]]
    }

    fn near(a: [u8; 3], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 1)
    }

    /// IEC 61966-2-1's sRGB encode of a linear channel, to 8 bits.
    fn encode8(c: f64) -> u8 {
        let c = c.clamp(0.0, 1.0);
        let v = if c <= 0.003_130_8 {
            12.92 * c
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0).round() as u8
    }

    /// The hatch's colour at physical pixel `(x, y)`: `debug_invalid` at its centre, encoded.
    fn hatch(x: usize, y: usize) -> [u8; 3] {
        debug_invalid([x as f64 + 0.5, y as f64 + 0.5]).map(encode8)
    }

    /// The bounding box, in physical pixels, of the pixels `is` picks left of `label` on its row: the swatch beside it,
    /// searched within four label heights, inset two pixels from its outline.
    fn swatch_box(shot: &Shot, label: Rect, is: impl Fn([u8; 3]) -> bool) -> [usize; 4] {
        let p = PIXELS_PER_POINT;
        let half = label.height() / 2.0;
        let (ya, yb) = (
            ((label.min.y - half) * p) as usize,
            ((label.max.y + half) * p).ceil() as usize,
        );
        let xb = (label.min.x * p) as usize;
        let xa = xb.saturating_sub((4.0 * label.height() * p) as usize);
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in ya..yb {
            for x in xa..xb {
                if is(px(shot, x, y)) {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        assert!(
            x1 >= x0 + 8 && y1 >= y0 + 8,
            "no swatch beside the label at {label:?}"
        );
        [x0 + 2, y0 + 2, x1 - 2, y1 - 2]
    }

    /// Every pixel of `[x0, x1) × [y0, y1)` is `want(x, y)`, within 8-bit rounding.
    fn check_box(
        shot: &Shot,
        [x0, y0, x1, y1]: [usize; 4],
        what: &str,
        want: impl Fn(usize, usize) -> [u8; 3],
    ) {
        for y in y0..y1 {
            for x in x0..x1 {
                let (got, w) = (px(shot, x, y), want(x, y));
                assert!(
                    near(got, w),
                    "{what}: pixel ({x}, {y}) is {got:02X?}, not {w:02X?}"
                );
            }
        }
    }

    #[test]
    fn legend_swatches_drawn() {
        let canvas = Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"));
        // The presentation legend, the debug view off: the nine classes.
        let mut rig = Rig::new(Some(canvas.clone()), false);
        let texts = rig.legend_texts();
        let shot = render_frame(&canvas, &mut rig.app, &mut rig.h);
        let label = |name: &str| {
            texts
                .iter()
                .find(|(t, _)| t == name)
                .unwrap_or_else(|| panic!("no `{name}` in the legend"))
                .1
        };
        // The nine classes: each swatch one flat colour.
        for (name, hex) in CLASSES {
            let c = rgb8(hex);
            let b = swatch_box(&shot, label(name), |p| near(p, c));
            check_box(&shot, b, name, |_, _| c);
        }
        let (classes, class_texts) = (shot, texts);
        let label_of = |name: &str| {
            class_texts
                .iter()
                .find(|(t, _)| t == name)
                .unwrap_or_else(|| panic!("no `{name}` in the legend"))
                .1
        };
        // The debug view on, so the legend draws the "Debug" key, whose "forbidden (chart)" entry is the hatch.
        let mut rig = Rig::new(Some(canvas.clone()), true);
        let texts = rig.legend_texts();
        let shot = render_frame(&canvas, &mut rig.app, &mut rig.h);
        let label = |name: &str| {
            texts
                .iter()
                .find(|(t, _)| t == name)
                .unwrap_or_else(|| panic!("no `{name}` in the legend"))
                .1
        };
        // The debug view's forbidden (chart) entry: the hatch at each physical pixel, both colours present.
        let is_hatch = |p: [u8; 3]| HATCH.iter().any(|h| near(p, *h));
        let b = swatch_box(&shot, label(DEBUG_FORBIDDEN), is_hatch);
        check_box(&shot, b, DEBUG_FORBIDDEN, hatch);
        let [x0, y0, x1, y1] = b;
        let seen: Vec<[u8; 3]> = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .map(|(x, y)| px(&shot, x, y))
            .collect();
        assert!(
            HATCH.iter().all(|h| seen.iter().any(|p| near(*p, *h))),
            "the forbidden (chart) swatch is not both of the hatch's colours"
        );
        // Controls: the hatch read one pixel off its position; a hatch key painted as one flat colour; a class's swatch
        // read as its neighbour's.
        rejects("the hatch one pixel off its position", || {
            check_box(&shot, b, DEBUG_FORBIDDEN, |x, y| hatch(x + 1, y))
        });
        let flat = Shot {
            size: shot.size,
            rgba: shot
                .rgba
                .chunks(4)
                .flat_map(|_| [0x9B, 0x00, 0xFF, 255])
                .collect(),
            names: Vec::new(),
        };
        rejects("a flat violet hatch key", || {
            check_box(&flat, b, DEBUG_FORBIDDEN, hatch)
        });
        rejects("escape body 1's swatch read as escape body 2's", || {
            let c = rgb8(CLASSES[5].1);
            let b5 = swatch_box(&classes, label_of(CLASSES[5].0), |p| near(p, c));
            check_box(&classes, b5, "escape body 1", |_, _| rgb8(CLASSES[6].1))
        });
    }
}

mod shown_names {
    use crate::app::App;
    use crate::capture::{hover_point, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::{hover_label, trajectory};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::legend::{default_stain, evaluate, Class, Dimension, FakeStain};
    use crate::mock::sample::sample;
    use crate::mock::{MockEngine, MOCK_T_MAX};
    use crate::side::MockSide;
    use eframe::egui::{self, Event};
    use engine::contract::legend::LegendKey;
    use engine::contract::render_state::Playhead;
    use engine::contract::sample::Sample;
    use engine::contract::set_field::{Edit, RenderField, SetField};
    use engine::contract::view_ui::Window;

    /// The outcome key's labels, names in colour_composition §1.4's order, and no forbidden-region key (§G6;
    /// "The legend's 'forbidden region' key and its share leave the presentation legends").
    const KEYS: [&str; 9] = [
        "bounded / nothing yet",
        "collision 1–2",
        "collision 1–3",
        "collision 2–3",
        "triple collision",
        "escape body 1",
        "escape body 2",
        "escape body 3",
        "triple ejection",
    ];

    /// A decided sample's fate, name of its `state` and `detail` (payload §2 "What a person reads").
    const FATES: [&str; 9] = [
        "bounded",
        "collision 1–2",
        "collision 1–3",
        "collision 2–3",
        "triple collision",
        "escape body 1",
        "escape body 2",
        "escape body 3",
        "triple ejection",
    ];

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    /// QA's scan for an internal id where a person reads: "body 0", or "pair " followed by a digit, in any case.
    fn internal_id(text: &str) -> bool {
        let l = text.to_lowercase();
        l.contains("body 0")
            || l.match_indices("pair ")
                .any(|(i, _)| l[i + 5..].starts_with(|c: char| c.is_ascii_digit()))
    }

    // ── The legend's keys ───────────────────────────────────────────────────────────────────────────────────────────────

    fn outcome_labels(stain: &FakeStain) -> Vec<String> {
        match &evaluate(stain).keys[0] {
            LegendKey::Categorical { entries, .. } => {
                entries.iter().map(|e| e.label.clone()).collect()
            }
            other => panic!("the first key is not categorical: {other:?}"),
        }
    }

    fn check_keys(labels: &[String]) {
        assert_eq!(
            labels,
            KEYS.map(str::to_owned).as_slice(),
            "the outcome key's labels"
        );
        for l in labels {
            assert!(!internal_id(l), "the key `{l}` shows an internal id");
        }
    }

    #[test]
    fn legend_keys_read_the_shown_names() {
        let labels = outcome_labels(&default_stain());
        check_keys(&labels);
        // A running class, where a field holds no value for it, is keyed by its state's name.
        let running = FakeStain {
            out: vec![Dimension::Categorical {
                title: "colour · outcome class",
                classes: vec![(Class::Swatch("escape_body_0"), 1.0), (Class::Running, 1.0)],
            }],
        };
        assert_eq!(
            outcome_labels(&running),
            ["escape body 1", "running"],
            "a running class's key"
        );
        rejects("a legend that keeps the forbidden region key", || {
            let mut labels = labels.clone();
            labels.push("forbidden region".to_owned());
            check_keys(&labels)
        });
        rejects("a key written 0-based", || {
            let mut labels = labels.clone();
            labels[5] = "escape body 0".to_owned();
            check_keys(&labels)
        });
        rejects("a key naming its pair by id, in the right place", || {
            let mut labels = labels.clone();
            labels[1] = "collision 1–2 (pair 2)".to_owned();
            for l in &labels {
                assert!(!internal_id(l), "the key `{l}` shows an internal id");
            }
        });
    }

    // ── The fates the mock decides, and the labels that carry them ──────────────────────────────────────────────────────

    /// The decided samples of a 24 × 24 grid of the default chart at the horizon.
    fn decided() -> Vec<Sample> {
        let app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        let plane = app.snapshot().sim.plane.clone();
        (0..24)
            .flat_map(|i| (0..24).map(move |j| [(i as f64 + 0.5) / 24.0, (j as f64 + 0.5) / 24.0]))
            .map(|at| sample(&plane, at, MOCK_T_MAX, MOCK_T_MAX))
            .collect()
    }

    fn check_fates(samples: &[Sample]) {
        let mut seen = Vec::new();
        for s in samples {
            let fate = s
                .fate
                .as_deref()
                .expect("at the horizon every sample is decided");
            assert!(
                FATES.contains(&fate),
                "the fate `{fate}` is not an outcome's name"
            );
            if !seen.contains(&fate) {
                seen.push(fate);
            }
            for (what, label) in [
                ("hover label", hover_label::text(s, MOCK_T_MAX, MOCK_T_MAX)),
                ("Trajectory summary", trajectory::summary(s)),
                ("kept orbit's row", trajectory::kept_row(1, s)),
            ] {
                assert!(
                    label.starts_with(fate) || label.contains(&format!(" {fate} ")),
                    "the {what} `{label}` does not carry the fate `{fate}`"
                );
                assert!(
                    !internal_id(&label),
                    "the {what} `{label}` shows an internal id"
                );
            }
        }
        assert_eq!(seen.len(), FATES.len(), "the fates reached: {seen:?}");
    }

    #[test]
    fn fates_are_the_shown_names() {
        let samples = decided();
        check_fates(&samples);
        rejects("a sample whose fate is written 0-based", || {
            let mut samples = samples.clone();
            let i = samples
                .iter()
                .position(|s| s.fate.as_deref() == Some("escape body 1"))
                .unwrap();
            samples[i].fate = Some("escape body 0".to_owned());
            check_fates(&samples)
        });
        rejects("a sample whose fate is its legend class's name", || {
            let mut samples = samples.clone();
            for s in &mut samples {
                if s.fate.as_deref() == Some("bounded") {
                    s.fate = Some("bounded / nothing yet".to_owned());
                }
            }
            check_fates(&samples)
        });
    }

    // ── The app as drawn ────────────────────────────────────────────────────────────────────────────────────────────────

    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }

    /// The texts one frame paints, with their rects.
    fn painted(h: &mut Headless, app: &mut App<MockSide>) -> Vec<(String, egui::Rect)> {
        let out = h.frame(app, Vec::new());
        let mut flat = Vec::new();
        for c in &out.shapes {
            flatten(&c.shape, &mut flat);
        }
        flat.into_iter()
            .filter_map(|s| match &s {
                egui::Shape::Text(t) => {
                    Some((t.galley.text().to_owned(), s.visual_bounding_rect()))
                }
                _ => None,
            })
            .collect()
    }

    /// The app at the horizon with the pointer on the figure, the orbit under it pinned and the Inspector open on it: the
    /// texts the frame paints, those inside the Inspector, and the sample under the pointer.
    fn drawn() -> (Vec<String>, Vec<String>, Sample) {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        let _ = h.frame(&mut app, Vec::new());
        app.set_field(SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t: MOCK_T_MAX })),
            no_history: false,
        });
        let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
        let at = hover_point(layout.field);
        for _ in 0..4 {
            let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        }
        let sample = app
            .snapshot()
            .sample
            .clone()
            .expect("a sample under the pointer");
        app.pin_at(sample.at);
        let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Inspector, None);
        let mut texts = Vec::new();
        for _ in 0..4 {
            texts = painted(&mut h, &mut app);
        }
        assert!(app.is_open(Window::Inspector), "the Inspector did not open");
        let rect = app
            .keyboard
            .place_of(crate::windows::entry(Window::Inspector).scope)
            .expect("the Inspector placed")
            .rect;
        let inside = texts
            .iter()
            .filter(|(_, r)| rect.expand(1.0).contains_rect(*r))
            .map(|(t, _)| t.clone())
            .collect();
        (texts.into_iter().map(|(t, _)| t).collect(), inside, sample)
    }

    fn check_drawn(all: &[String], inspector: &[String], sample: &Sample) {
        for t in all {
            assert!(!internal_id(t), "the frame paints `{t}`, an internal id");
        }
        let fate = sample
            .fate
            .as_deref()
            .expect("the sample is decided at the horizon");
        assert!(FATES.contains(&fate), "the fate `{fate}`");
        assert!(
            all.iter()
                .any(|t| t.starts_with(&format!("{fate} · t_end"))),
            "no hover label with the fate `{fate}` in {all:?}"
        );
        // §G8 pane 1: the three bodies labelled 1, 2, 3, and no body labelled 0.
        let digits: Vec<&str> = inspector
            .iter()
            .map(String::as_str)
            .filter(|t| t.len() == 1 && t.chars().all(|c| c.is_ascii_digit()))
            .collect();
        for b in ["1", "2", "3"] {
            assert!(
                digits.contains(&b),
                "the Inspector labels no body {b}: its one-digit labels are {digits:?}"
            );
        }
        assert!(
            !digits.contains(&"0"),
            "the Inspector labels a body 0: its one-digit labels are {digits:?}"
        );
    }

    #[test]
    fn drawn_frame_shows_no_internal_id() {
        let (all, inspector, sample) = drawn();
        check_drawn(&all, &inspector, &sample);
        rejects("an Inspector labelling its bodies 0, 1, 2", || {
            let inspector: Vec<String> = inspector
                .iter()
                .filter(|t| t.as_str() != "3")
                .cloned()
                .chain(["0".to_owned()])
                .collect();
            check_drawn(&all, &inspector, &sample)
        });
        rejects("a frame painting a pair id", || {
            let mut all = all.clone();
            all.push("dmin_pair: pair 2".to_owned());
            check_drawn(&all, &inspector, &sample)
        });
    }
}
