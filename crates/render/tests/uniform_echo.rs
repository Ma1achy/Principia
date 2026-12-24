//! The uniform echo's view (render contract Part 6, "Uniform echo") through the stain view the app draws with, on a
//! 64 × 64 picture, read back from its pixels: each value's 32 bits, whether its row is red, and each threshold's cell.
//!
//! Pass criteria, written before the runs; the bits are exact, a colour is its 8-bit code to within one:
//!
//! - `uniform_echo_rebinds`: each value of `MARCH` and `READ` changed and bound again is what its row shows, not red, and
//!   no other row changes; so with a threshold's cell. Control: the change not bound, so that the row shows the old
//!   value.
//! - `uniform_echo_unbound_is_red`: each value changed and not bound turns its row red, the old value in it, and no other
//!   row; a threshold, its cell. Control: the change bound.
//! - `uniform_echo_copies`: a picture of three copies is the picture of one, pixel for pixel. Control: a copy a row
//!   short, as the picture's height counted over the copies would place it.
//! - `uniform_echo_unknown`: a march whose uniforms are not known is the hatch at every pixel, before any echo and after
//!   the records change under one. Control: the values set.

use render::assemble::Tier;
use render::colour::outcome::encode8;
use render::pipeline_cache::FrameInputs;
use render::present;
use render::registry::{UNIFORM_ECHO, ZERO_SOURCE};
use render::stain_view::{Records, StainView};
use render::uniform_echo::{read_words, Values, MARCH, READ, THRESHOLDS};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::stain::{NodeId, NodeKind, Occupant, StainGraph};
use validation::synthetic;

const SIDE: usize = 64;
const ROWS: usize = 11;

const INPUTS: FrameInputs = FrameInputs {
    ensemble: 0,
    ensemble_spread: 0.0,
    masses: [1.0 / 3.0; 3],
    dt_macro: 0.001,
    delta_0: 1e-6,
    n_renorm: 16,
    horizon_steps: 1000,
    delta_sync: 0.125,
};

/// Values that share no word: every bit is set in some and clear in another.
fn values() -> Values {
    Values {
        march: core::array::from_fn(|k| [0x9E37_79B9u32.wrapping_mul(k as u32 + 1); 2]),
        thresholds: Box::new(core::array::from_fn(|k| {
            [(0.0025 / (k as f32 + 1.0)).to_bits(); 2]
        })),
    }
}

/// What the picture shows.
#[derive(Clone, Debug, PartialEq)]
struct Shown {
    /// `MARCH`'s rows, then `READ`'s: the bits, and whether the row is red.
    rows: Vec<(u32, bool)>,
    thresholds: Vec<[u8; 3]>,
}

struct Rig {
    view: StainView,
    bytes: synthetic::Bytes,
}

impl Rig {
    fn new(copies: u32) -> Rig {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let grid = synthetic::row((SIDE * SIDE) as u32 * copies).unwrap_or_else(|e| panic!("{e}"));
        let bytes = synthetic::Synthetic::flat(grid, 0).bytes();
        let mut view = StainView::with_copies(
            h.device(),
            h.queue(),
            wgpu::TextureFormat::Rgba8UnormSrgb,
            [SIDE as u32; 2],
            copies,
            records(&bytes),
            Tier::FULL,
            INPUTS,
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let mut g = StainGraph::new();
        let echo = g
            .add(NodeKind::Map, Occupant::Named(UNIFORM_ECHO.to_owned()))
            .unwrap_or_else(|e| panic!("{e}"));
        let zero = g
            .add(NodeKind::Source, Occupant::Custom(ZERO_SOURCE.to_owned()))
            .unwrap_or_else(|e| panic!("{e}"));
        g.connect(zero, echo, 0).unwrap_or_else(|e| panic!("{e}"));
        g.connect(echo, NodeId(0), 0)
            .unwrap_or_else(|e| panic!("{e}"));
        let canonical = g.canonical().unwrap_or_else(|e| panic!("{e}"));
        view.set_stain(canonical.stain(), &[0, 1, 2][..canonical.nodes.len()])
            .unwrap_or_else(|e| panic!("{e}"));
        view.wait();
        assert!(view.errors().is_empty(), "{:?}", view.errors());
        Rig { view, bytes }
    }

    /// The picture's pixels, row by row from the top.
    fn pixels(&mut self) -> Vec<[u8; 3]> {
        self.view.prepare().unwrap_or_else(|e| panic!("{e}"));
        let image = self
            .view
            .render(SIDE as u32, SIDE as u32)
            .unwrap_or_else(|e| panic!("{e}"));
        image
            .bytes
            .chunks_exact(4)
            .map(|p| [p[0], p[1], p[2]])
            .collect()
    }

    fn shown(&mut self) -> Shown {
        let pixels = self.pixels();
        let at = |x: usize, y: usize| pixels[y * SIDE + x];
        let row = |column: usize, k: usize| {
            let y = (2 * k + 1) * SIDE / (4 * ROWS);
            let read = |b: usize| cell(at(32 * column + b, y));
            let red = read(0).1;
            let bits = (0..32).fold(0u32, |w, b| {
                assert_eq!(read(b).1, red, "row {k} is red in part");
                w << 1 | u32::from(read(b).0)
            });
            (bits, red)
        };
        Shown {
            rows: (0..MARCH.len())
                .map(|k| row(0, k))
                .chain((0..READ.len()).map(|k| row(1, k)))
                .collect(),
            thresholds: (0..THRESHOLDS)
                .map(|k| at(2 * (k % 32), SIDE / 2 + 4 * (k / 32) + 1))
                .collect(),
        }
    }
}

fn records(b: &synthetic::Bytes) -> Records<'_> {
    Records {
        simstate: &b.simstate,
        word: &b.word,
        ic: &b.ic,
        steps: None,
    }
}

fn near(a: [u8; 3], b: [u8; 3]) -> bool {
    a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 1)
}

/// Whether a bit's cell is set, and whether it is red.
fn cell(c: [u8; 3]) -> (bool, bool) {
    let drawn = [
        ([190, 221, 245], (true, false)),
        ([24, 32, 46], (false, false)),
        ([38, 50, 70], (false, false)),
        ([255, 120, 60], (true, true)),
        ([110, 20, 0], (false, true)),
    ];
    let found = drawn.into_iter().find(|(d, _)| near(*d, c));
    found
        .unwrap_or_else(|| panic!("{c:?} is no bit's colour"))
        .1
}

fn viridis(t: f32) -> [u8; 3] {
    present::dbg_lin(f64::from(t).log2(), -24.0, -8.0).map(encode8)
}

const RED: [u8; 3] = [213, 94, 0];

/// What `v` drawn under `inputs` shows where every value was bound.
fn bound(v: &Values, inputs: &FrameInputs) -> Shown {
    let march = v.march.iter().map(|p| (p[1], false));
    Shown {
        rows: march
            .chain(read_words(inputs).map(|w| (w, false)))
            .collect(),
        thresholds: v
            .thresholds
            .iter()
            .map(|p| viridis(f32::from_bits(p[1])))
            .collect(),
    }
}

/// A value of [`INPUTS`] changed: `READ`'s `k`th.
fn changed(k: usize) -> FrameInputs {
    let mut i = INPUTS;
    match k {
        0 => i.dt_macro = 0.002,
        1 => i.delta_0 = 3e-7,
        2 => i.n_renorm = 5,
        3 => i.horizon_steps = 1001,
        4 => i.delta_sync = 0.25,
        _ => i.ensemble = 4,
    }
    i
}

/// Each value changed in turn, `bind` whether the change reaches the device, and the picture then checked against what
/// `want(row, old, new)` says the changed row is; every other row and cell is as it was.
fn each_changed(bind: bool, want: fn((u32, bool), (u32, bool)) -> (u32, bool), red: bool) {
    let mut rig = Rig::new(1);
    let base = values();
    let before = bound(&base, &INPUTS);
    let check = |shown: Shown, row: usize, new: u32| {
        for (k, (got, old)) in shown.rows.iter().zip(&before.rows).enumerate() {
            let want = if k == row {
                want(*old, (new, false))
            } else {
                *old
            };
            let name = MARCH.iter().chain(&READ).nth(k).map_or("", |s| s.name);
            assert_eq!(*got, want, "{name}: {row} was changed");
        }
        for (k, (got, old)) in shown.thresholds.iter().zip(&before.thresholds).enumerate() {
            assert!(near(*got, *old), "threshold {k}: {got:?}, not {old:?}");
        }
    };
    for k in 0..MARCH.len() {
        let mut v = base.clone();
        let new = v.march[k][0] ^ 0x0040_1001;
        v.march[k] = [new, if bind { new } else { v.march[k][1] }];
        rig.view.set_echo(Some(v));
        check(rig.shown(), k, new);
    }
    rig.view.set_echo(Some(base.clone()));
    for k in 0..READ.len() {
        rig.view.set_inputs(INPUTS);
        assert_eq!(rig.shown().rows, before.rows, "the first values");
        #[cfg(feature = "controls")]
        rig.view.set_inputs_unbound(!bind);
        rig.view.set_inputs(changed(k));
        check(rig.shown(), MARCH.len() + k, read_words(&changed(k))[k]);
        #[cfg(feature = "controls")]
        rig.view.set_inputs_unbound(false);
    }
    rig.view.set_inputs(INPUTS);
    let mut v = base.clone();
    let new = 1.0e-6f32;
    v.thresholds[37] = [
        new.to_bits(),
        if bind {
            new.to_bits()
        } else {
            v.thresholds[37][1]
        },
    ];
    rig.view.set_echo(Some(v));
    let mut cells = before.thresholds.clone();
    cells[37] = if red { RED } else { viridis(new) };
    for (k, (got, want)) in rig.shown().thresholds.iter().zip(&cells).enumerate() {
        assert!(near(*got, *want), "threshold {k}: {got:?}, not {want:?}");
    }
}

#[test]
fn uniform_echo_rebinds() {
    each_changed(true, |_, new| new, false);
}

negative_control!(
    uniform_echo_rebinds,
    "each change never bound",
    expected = "tick: 0 was changed",
    each_changed(false, |_, new| new, false)
);

/// The read side's half needs the frame's uniforms left unwritten, which only a build with the controls can do.
#[cfg(feature = "controls")]
#[test]
fn uniform_echo_unbound_is_red() {
    each_changed(false, |old, _| (old.0, true), true);
}

negative_control!(
    uniform_echo_unbound_is_red,
    "each change bound",
    expected = "tick: 0 was changed",
    each_changed(true, |old, _| (old.0, true), true)
);

/// The pixels of a picture of `copies` copies.
fn copied(copies: u32) -> Vec<[u8; 3]> {
    let mut rig = Rig::new(copies);
    rig.view.set_echo(Some(values()));
    rig.pixels()
}

fn check_copies(of: impl Fn(Vec<[u8; 3]>) -> Vec<[u8; 3]>) {
    let differ = copied(1)
        .into_iter()
        .zip(of(copied(3)))
        .filter(|(a, b)| !near(*a, *b))
        .count();
    assert_eq!(differ, 0, "{differ} pixels of the copies' picture differ");
}

#[test]
fn uniform_echo_copies() {
    check_copies(|p| p);
}

negative_control!(
    uniform_echo_copies,
    "the picture a row down",
    expected = "pixels of the copies' picture differ",
    check_copies(|mut p| {
        p.rotate_right(SIDE);
        p
    })
);

fn check_unknown(set: bool) {
    let mut rig = Rig::new(1);
    let hatch = |rig: &mut Rig| {
        for (i, c) in rig.pixels().into_iter().enumerate() {
            // The layer's rows run up from the bottom, as the samples do.
            let at = [(i % SIDE) as f64 + 0.5, (SIDE - 1 - i / SIDE) as f64 + 0.5];
            let want = present::debug_invalid(at).map(encode8);
            assert!(near(c, want), "pixel {i} is not the hatch");
        }
    };
    if set {
        rig.view.set_echo(Some(values()));
    }
    hatch(&mut rig);
    rig.view.set_echo(Some(values()));
    assert_eq!(rig.shown().rows, bound(&values(), &INPUTS).rows);
    let bytes = rig.bytes.clone();
    rig.view
        .set_records(records(&bytes))
        .unwrap_or_else(|e| panic!("{e}"));
    hatch(&mut rig);
}

#[test]
fn uniform_echo_unknown() {
    check_unknown(false);
}

negative_control!(
    uniform_echo_unknown,
    "the values set",
    expected = "is not the hatch",
    check_unknown(true)
);
