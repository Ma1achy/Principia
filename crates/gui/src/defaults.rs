//! What the app starts on and shows before the engine does: the start view, and the placeholder data (the Profiler's
//! substep histogram, the Inspector's round trip) the real windows draw until the engine supplies it. The mock engine
//! starts from the same values.

use engine::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use engine::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Latent, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Window, Z_Q3,
};

/// The initial `z₀`: 01_main.png's eight values, its `z_β` converted from `sigmoid_beta`, `π·σ(0.410) − π/2`, the
/// periodic link's control (`fixtures/mirror_step_baseline/gui_converted.json`).
pub const Z0: Latent = [
    0.180,
    0.31757693755701344,
    0.0,
    -0.227,
    0.0,
    0.312,
    0.333,
    0.333,
];

/// The initial basis: `q₁ = 1·z_α`, `q₂ = 1·z_β`, the chart "z_α × z_β" at zoom 0, as 01_main.png's Chart rows read.
pub const Q1: Latent = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
/// See [`Q1`].
pub const Q2: Latent = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];

/// The horizon `T`, 01_main.png's scrubber's end, "of 50".
pub const T_MAX: f64 = 50.0;

/// The start state: the chart "z_α × z_β" at 01_main.png's `z₀`, unlocked, the horizon [`T_MAX`], every overlay off, no
/// hover, `stain_graph`, the other groups empty, the physics kernel and the playhead at `t`.
pub fn state(t: f64, stain_graph: StainGraph) -> (SimConfig, RenderState) {
    (
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                id: Default::default(),
                mapping: Default::default(),
                lz_star: None,
            },
            plane: Plane {
                z0: Z0,
                q1: Q1,
                q2: Q2,
            },
            slice: Slice {
                frame: SliceFrame::along(Z_Q3),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links: Links::defaults(),
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            fast_math: Default::default(),
            horizon: Horizon::at(T_MAX),
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality::default(),
        },
        RenderState {
            stain_graph,
            overlays: Overlays::default(),
            palette: Palette {},
            playhead: Playhead { t },
            hover: Hover::default(),
            debug_view: false,
            time_axis: None,
        },
    )
}

/// A fixed number in `[0, 1)` from `x`: the fractional part of a large sine, a fixed hash for placeholder values.
pub fn hash(x: f64) -> f64 {
    let h = (libm::sin(x) * 43_758.545_3).fract();
    if h < 0.0 {
        h + 1.0
    } else {
        h
    }
}

/// The substeps-per-pixel histogram's bin width, in substeps: bins 1–4, 5–8, …, 61–64.
pub const SUBSTEP_BIN: u32 = 4;
/// The substeps-per-pixel histogram, placeholder data: schema v1's frame record has no per-pixel substep field. Pixels
/// per bin of [`SUBSTEP_BIN`] substeps up to `N_max` 64: most pixels cheap, the long tail near close encounters, and
/// the last bin swollen by the pixels at the cap.
pub const SUBSTEPS_PER_PIXEL: [u64; 16] = [
    182_000, 64_000, 21_000, 9_400, 4_100, 2_300, 1_400, 900, 620, 430, 310, 240, 180, 150, 130,
    1_900,
];
