//! Chart position, the state map's source (state map SM1, SM5, SM5a, SM7): per sample, where its system is now on a
//! target chart, `fold_T(P_T(E(x(t))))`, with the four results of a projection, the edge a left system is drawn at and
//! the colour frame. Its colour, `C_T`, is the colour slot's ([`slot`]).
//!
//! **What the fragment reads** (SM2). The live state `r, p` at the playhead (`ctx.sample`), the masses (`ctx.ic`), the
//! `state` lane, and the target chart's projection, generated to WGSL from the one Rust source (`kernel::encode::project`
//! through `kernel::stage::fragment`, [`PROJECT_WGSL`]); nothing is stored. The assembler places [`block`] once, before
//! the nodes, where a node calls `chart_position_place`, and binds the target chart's decode uniform at
//! [`UNIFORM_GROUP`] / [`UNIFORM_BINDING`]. A stain holds one target: the binding is the target's.
//!
//! **The targets.** The view's own chart where the fragment has its projection ([`Target`]: the latent plane, `(L_z, E)`,
//! `(L_z, K)` and the mass simplex), and the shape sphere, read from the signed `n̂` the read side derives (payload §5's
//! `n`), over the whole sphere, with no mirror fold: its quotient is the sphere via `n̂` (SM4), so the field is `n̂`.
//!
//! **The four results** ([`Status`]). On the chart; left, where a shown axis read a control the encode clamped, or
//! placed nothing; past a bounded edge, which no target with a fragment projection has; undetermined, a `sim_failed`
//! run. A `decode_failed` sample and a sample the chart classifies as not a system are blank, never projected.
//!
//! **The field.** On a flat target `x` and `y` are the point in chart units and `z` the frame (0 the chart frame, 1 the
//! View frame); the colour node compacts them. Don't carry the compacted `s` instead: f32 `tanh(2u − 1)` is exactly 1
//! from about four squares past the home square, so a tiling or the Torus could not be laid in chart units there. A
//! left axis is [`EDGE`] signed by its side, `±∞` in chart units, kept finite so the field stays a value. On the sphere
//! `xyz` is `n̂`.
//!
//! **The edge it left by** (SM5a). A left axis is drawn at `±∞` in chart units, the compacted edge `s = ±1`, never at
//! the encode's clamped `z ≈ ±13.8`, whose compacted value is a finite point inside the edge. The side is the clamped
//! control's own: for each shown axis, `sign(Σ q_axis[k]·z_k)` over the controls `k` it reads that were clamped, `z_k`
//! the clamped control's encode, `q_axis` the chart's direction. The other axis keeps its value now.
//!
//! **The frame** (SM7). Chart, the default: absolute, `s = tanh(2u − 1)` on an affine axis (its home square `[0, 1]`
//! to about `±0.76`) and `2u − 1` on the simplex; View, the view's own chart only: `s = tanh((u − c)/h)` with `h` the
//! view's half-width signed so that up on the screen is `+s_y`.

pub mod legend;
pub mod slot;

use crate::presets::section;

/// The fragment projection: the translation's `frag_project`, one section per chart.
pub const PROJECT_WGSL: &str = include_str!("../wgsl/project.wgsl");

/// The bind group and binding the target chart's decode uniform is placed at: the frame's group, after its block.
pub const UNIFORM_GROUP: u32 = 2;
pub const UNIFORM_BINDING: u32 = crate::bind::PROJECTION_BINDING;

/// The decode uniform's size in words: the chart's six rows, the flags row and the energy row.
pub const UNIFORM_WORDS: usize = 32;

/// The binding the translation gives every section's uniform.
const GENERATED_BINDING: &str = "@group(2) @binding(3)";

/// The function Chart position's colour node defines for its colour slot, the one name that marks the node.
pub const SLOT_FN: &str = "cps_slot";

/// The function a node calls for the target's projection, the one name that makes the assembler place [`block`].
pub const PLACE_FN: &str = "chart_position_place";

/// A chart the fragment projects onto, by its section of [`PROJECT_WGSL`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// The latent affine plane.
    Latent,
    /// `(L_z, E)`.
    InvariantLE,
    /// `(L_z, K)`.
    InvariantLK,
    /// The ternary mass plot.
    MassSimplex,
}

impl Target {
    /// Every target, by its code less one.
    pub const ALL: [Target; 4] = [
        Target::Latent,
        Target::InvariantLE,
        Target::InvariantLK,
        Target::MassSimplex,
    ];

    /// Its section's name in [`PROJECT_WGSL`].
    pub const fn section(self) -> &'static str {
        match self {
            Target::Latent => "latent",
            Target::InvariantLE => "invariant_le",
            Target::InvariantLK => "invariant_lk",
            Target::MassSimplex => "mass_simplex",
        }
    }

    /// The code the source's `view` parameter holds for it: 0 is a view chart with no fragment projection.
    pub const fn code(self) -> u32 {
        match self {
            Target::Latent => 1,
            Target::InvariantLE => 2,
            Target::InvariantLK => 3,
            Target::MassSimplex => 4,
        }
    }

    /// The target of `code`, none for 0 or a code past the last.
    pub fn of_code(code: u32) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.code() == code)
    }

    /// Whether its axes are bounded intervals, linear in the frame, rather than lines, compacted.
    pub const fn bounded(self) -> bool {
        matches!(self, Target::MassSimplex)
    }
}

/// The source's `target` choice: the view's own chart, or the shape sphere.
pub const TARGET_VIEW: u32 = 0;
pub const TARGET_SPHERE: u32 = 1;

/// What the source's `target` and `view` parameters resolve to: the target chart's projection, the sphere's `n̂`, or
/// nothing the fragment can project onto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolved {
    Chart(Target),
    Sphere,
    None,
}

/// `target` and `view` resolved.
pub fn resolve(target: u32, view: u32) -> Resolved {
    match target {
        TARGET_SPHERE => Resolved::Sphere,
        _ => Target::of_code(view).map_or(Resolved::None, Resolved::Chart),
    }
}

/// One of a projection's results (SM5), as the field's `w` carries it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The projection exists.
    On = 0,
    /// A shown axis read a clamped control, or placed nothing.
    Left = 1,
    /// The nearest point lies past a bounded axis's end.
    PastEdge = 2,
    /// The run failed.
    Undetermined = 3,
    /// Not a system, a `decode_failed` sample, or a target the fragment cannot project onto: drawn blank.
    Blank = 4,
    /// The run has ended and "after its end" paints its outcome.
    Ended = 5,
    /// Left, drawn as no value: under "No value", or where no axis left by a side.
    LeftNone = 6,
    /// Past a bounded edge, drawn as no value.
    PastEdgeNone = 7,
}

/// The quotient a field's point lies on, the field's `w` over 16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quotient {
    /// A plane: the frame's `s` in `x` and `y`.
    Plane = 0,
    /// The shape sphere: `n̂` in `xyz`.
    Sphere = 1,
    /// The mass simplex, its axes bounded.
    Simplex = 2,
}

/// The field's `w` of `status` on `quotient`.
pub fn code(status: Status, quotient: Quotient) -> f32 {
    (status as u32 + 16 * quotient as u32) as f32
}

/// The status and quotient of the field's `w`.
pub fn decode(w: f32) -> Option<(Status, Quotient)> {
    if !(0.0..256.0).contains(&w) || w.fract() != 0.0 {
        return None;
    }
    let c = w as u32;
    let q = match c / 16 {
        0 => Quotient::Plane,
        1 => Quotient::Sphere,
        2 => Quotient::Simplex,
        _ => return None,
    };
    Status::of((c % 16) as f32).map(|s| (s, q))
}

impl Status {
    /// The status of the field's `w`.
    pub fn of(w: f32) -> Option<Status> {
        [
            Status::On,
            Status::Left,
            Status::PastEdge,
            Status::Undetermined,
            Status::Blank,
            Status::Ended,
            Status::LeftNone,
            Status::PastEdgeNone,
        ]
        .into_iter()
        .find(|s| *s as u32 as f32 == w)
    }
}

/// When a system leaves the chart (SM5a): drawn at the edge it left by, or as no value, its own grey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    Clamp = 0,
    None = 1,
}

/// The colour frame (SM7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Frame {
    Chart = 0,
    View = 1,
}

/// The view's window in chart units, for the View frame: its centre and its half-widths, each signed so that up and
/// right on the screen are `+s`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub centre: [f32; 2],
    pub half: [f32; 2],
}

/// The frame a node of `target` draws in when `frame` is asked for: the View frame is the view's own chart's only, so
/// any other target draws in the chart frame.
pub fn effective(frame: Frame, target: u32) -> Frame {
    match (frame, target) {
        (Frame::View, TARGET_VIEW) => Frame::View,
        _ => Frame::Chart,
    }
}

/// `x`'s bits are not finite.
fn non_finite(x: f32) -> bool {
    x.to_bits() & 0x7f80_0000 == 0x7f80_0000
}

/// Axis `u` in the chart frame: `tanh(2u − 1)`, or `2u − 1` on a bounded axis; a left axis's `±∞` is the edge `±1`.
pub fn chart_frame(u: f32, bounded: bool) -> f32 {
    if bounded {
        2.0 * u - 1.0
    } else {
        libm::tanhf(2.0 * u - 1.0)
    }
}

/// Axis `u` in the View frame of centre `c` and signed half-width `h`.
pub fn view_frame(u: f32, c: f32, h: f32) -> f32 {
    libm::tanhf((u - c) / h)
}

/// The side each shown axis left by, −1, 0 or +1: `sign(Σ q[k]·z[k])` over the controls `k` axis reads (`q[k] ≠ 0`)
/// that the encode clamped (`clamped`'s bit `k`), 0 where it read none.
pub fn sides(clamped: u32, z: &[f32; 8], q1: &[f32; 8], q2: &[f32; 8]) -> [f32; 2] {
    let side = |q: &[f32; 8]| {
        let mut sum = 0.0f32;
        let mut read = false;
        for k in 0..8 {
            if clamped & (1 << k) != 0 && q[k] != 0.0 {
                sum += q[k] * z[k];
                read = true;
            }
        }
        match (read, sum) {
            (false, _) => 0.0,
            (true, s) if s > 0.0 => 1.0,
            (true, s) if s < 0.0 => -1.0,
            // A clamped control read with a zero sum: the encode's clamped z is never 0.
            _ => 0.0,
        }
    };
    [side(q1), side(q2)]
}

/// A sample as the source reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    /// The `state` lane.
    pub state: u32,
    /// The chart classifies it as not a system.
    pub forbidden: bool,
    /// The read side's `n̂`.
    pub n: [f32; 3],
}

/// The fragment projection's answer for a sample, and the encode's clamp read beside it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    /// The chart point, 0 where an axis placed nothing.
    pub point: [f32; 2],
    /// The state leaves the chart.
    pub leaves: bool,
    /// The side each axis left by ([`sides`]).
    pub sides: [f32; 2],
}

/// The source's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub target: u32,
    pub view: u32,
    pub leaving: Leaving,
    pub after_end: bool,
    pub frame: Frame,
    pub window: Window,
    /// The mirror-identified view: `n̂` folded onto `n₃ ≥ 0`, labelled in the node, off by default.
    pub mirror: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            target: TARGET_VIEW,
            view: 0,
            leaving: Leaving::Clamp,
            after_end: false,
            frame: Frame::Chart,
            window: Window {
                centre: [0.5, 0.5],
                half: [0.5, 0.5],
            },
            mirror: false,
        }
    }
}

/// The `state` codes the source reads (payload §2).
pub const STATE_ESCAPE: u32 = 0;
pub const STATE_COLLISION: u32 = 2;
pub const STATE_SIM_FAILED: u32 = 4;
pub const STATE_DECODE_FAILED: u32 = 5;

/// The source's field for `sample`, `placed` the target's projection of it, of the state [`mirrored`] reads (unread for
/// the sphere): the CPU twin of `chart_position.wgsl`. On a flat target `x`, `y` are the point in chart units (`±EDGE`
/// on an axis that left) and `z` the frame (0 the chart's, 1 the View's); on the sphere `xyz` is `n̂`. `w` is the
/// [`Status`] and [`Quotient`] ([`code`]).
pub fn field(s: &Settings, sample: &Sample, placed: &Placed) -> [f32; 4] {
    let blank = [0.0, 0.0, 0.0, code(Status::Blank, Quotient::Plane)];
    if sample.forbidden || sample.state == STATE_DECODE_FAILED {
        return blank;
    }
    if sample.state == STATE_SIM_FAILED || sample.state > STATE_DECODE_FAILED {
        return [0.0, 0.0, 0.0, code(Status::Undetermined, Quotient::Plane)];
    }
    let ended = s.after_end && (sample.state == STATE_ESCAPE || sample.state == STATE_COLLISION);
    let status = |on: Status| if ended { Status::Ended } else { on };
    match resolve(s.target, s.view) {
        Resolved::None => blank,
        Resolved::Sphere => {
            let [x, y, z] = sample.n;
            if non_finite(x) || non_finite(y) || non_finite(z) {
                return blank;
            }
            let z = if flips(s, sample) { -z } else { z };
            [x, y, z, code(status(Status::On), Quotient::Sphere)]
        }
        Resolved::Chart(t) => {
            let frame = effective(s.frame, s.target);
            let at_edge = placed.leaves && s.leaving == Leaving::Clamp;
            let axis = |k: usize| {
                let side = placed.sides[k];
                if at_edge && side != 0.0 {
                    // ±∞ in chart units: the edge ±1 once compacted.
                    return side * EDGE;
                }
                placed.point[k]
            };
            let drawn = at_edge && (placed.sides[0] != 0.0 || placed.sides[1] != 0.0);
            let on = match (placed.leaves, drawn) {
                (false, _) => Status::On,
                (true, true) => Status::Left,
                (true, false) => Status::LeftNone,
            };
            let quotient = if t.bounded() {
                Quotient::Simplex
            } else {
                Quotient::Plane
            };
            let view = if frame == Frame::View { 1.0 } else { 0.0 };
            [axis(0), axis(1), view, code(status(on), quotient)]
        }
    }
}

/// A left axis's value in the field: `±EDGE` is `±∞` in chart units, the edge `s = ±1`. Chart units never reach it.
pub const EDGE: f32 = 1.0e38;

/// Axis `k` of a flat field `f` compacted in its frame, as the colour node does: in the chart frame `tanh(2u − 1)`, or
/// `2u − 1` on a bounded axis, `±1` at [`EDGE`]; in the View frame (`f.z = 1`) `tanh((u − c)/h)` of `window`, at
/// [`EDGE`] its limit `sign(u)·sign(h)` (a half-width is signed, so a left axis can land on the screen's other side).
pub fn compact(f: [f32; 4], k: usize, bounded: bool, window: &Window) -> f32 {
    let u = f[k];
    if u.abs() >= EDGE {
        let side = if u > 0.0 { 1.0 } else { -1.0 };
        let flip = if f[2] == 1.0 && window.half[k] < 0.0 {
            -1.0
        } else {
            1.0
        };
        return side * flip;
    }
    if f[2] == 1.0 {
        view_frame(u, window.centre[k], window.half[k])
    } else {
        chart_frame(u, bounded)
    }
}

/// A simplex field's `u` or `v`, a left axis taking the edge on its side inset by [`slot::EDGE_INSET`]: don't form the
/// masses from the raw field, whose `±EDGE` would put them near `±10³⁸`.
pub fn simplex_edge(x: f32) -> f64 {
    if x >= EDGE {
        1.0 - slot::EDGE_INSET
    } else if x <= -EDGE {
        slot::EDGE_INSET
    } else {
        f64::from(x)
    }
}

/// A flat field's axis in chart units: `±∞` at [`EDGE`].
pub fn units(x: f32) -> f64 {
    if x >= EDGE {
        f64::INFINITY
    } else if x <= -EDGE {
        f64::NEG_INFINITY
    } else {
        f64::from(x)
    }
}

/// The point on its quotient the colour slot reads from a field `f` on the chart: `None` for a status with no point.
pub fn point(f: [f32; 4], window: &Window) -> Option<slot::Point> {
    let (status, quotient) = decode(f[3])?;
    if !matches!(status, Status::On | Status::Left | Status::PastEdge) {
        return None;
    }
    Some(match quotient {
        Quotient::Sphere => slot::Point::Sphere([f[0], f[1], f[2]].map(f64::from)),
        Quotient::Plane => slot::Point::Plane {
            u: [units(f[0]), units(f[1])],
            s: [0, 1].map(|k| f64::from(compact(f, k, false, window))),
        },
        Quotient::Simplex => slot::Point::simplex_uv([f[0], f[1]].map(simplex_edge)),
    })
}

/// Whether the mirror-identified view reads `sample` as its mirror image: on, and its shape on the lower hemisphere.
pub fn flips(s: &Settings, sample: &Sample) -> bool {
    s.mirror && sample.n[2] < 0.0
}

/// The state the source projects: `(r, p)`, or its mirror image (`y → −y`) where the mirror-identified view
/// [`flips`] it.
pub fn mirrored(
    s: &Settings,
    sample: &Sample,
    r: [[f32; 2]; 3],
    p: [[f32; 2]; 3],
) -> ([[f32; 2]; 3], [[f32; 2]; 3]) {
    if !flips(s, sample) {
        return (r, p);
    }
    let reflect = |v: [[f32; 2]; 3]| v.map(|[x, y]| [x, -y]);
    (reflect(r), reflect(p))
}

/// The colour `chart_position_result.wgsl` draws a field `f` at its defaults, linear RGB, `background` the canvas's and
/// `ended` the node's "After its end" colour: [`result_colour_with`] at [`slot::NodeParams::default`] and the chart frame.
pub fn result_colour(f: [f32; 4], background: [f32; 3], ended: [f32; 3]) -> Option<[f32; 3]> {
    result_colour_with(
        f,
        &slot::NodeParams::default(),
        &Settings::default().window,
        background,
        ended,
    )
}

/// The colour `chart_position_result.wgsl` draws a field `f` under the node's `params`, `window` the view's for the View
/// frame: the CPU twin, `None` where it draws the invalid colour for a field with no value. The default base on a plane
/// and the sphere is the f32 map the shader computes, to the bit; every other base is the slot's f64 map, narrowed.
pub fn result_colour_with(
    f: [f32; 4],
    params: &slot::NodeParams,
    window: &Window,
    background: [f32; 3],
    ended: [f32; 3],
) -> Option<[f32; 3]> {
    let (status, quotient) = decode(f[3])?;
    if f[..3].iter().any(|&x| non_finite(x)) {
        return None;
    }
    let srgb8 = |c: [u8; 3]| c.map(|v| crate::colour::space::srgb_to_linear(f32::from(v) / 255.0));
    Some(match status {
        Status::Blank => background,
        Status::Undetermined => srgb8(UNDETERMINED_SRGB8),
        Status::LeftNone => srgb8(LEFT_SRGB8),
        Status::PastEdgeNone => srgb8(PAST_EDGE_SRGB8),
        Status::Ended => ended,
        Status::On | Status::Left | Status::PastEdge => {
            if params.is_default_gradient() && quotient != Quotient::Simplex {
                let k = |b: ledger::constants::ConstantBuilder| b.number() as f32;
                use ledger::constants as c;
                return Some(match quotient {
                    Quotient::Sphere => crate::colour::space::oklab_to_linear([
                        k(c::CHART_SLOT_SPHERE_L0) + k(c::CHART_SLOT_SPHERE_L_SLOPE) * f[2],
                        k(c::CHART_SLOT_SPHERE_C) * f[0],
                        k(c::CHART_SLOT_SPHERE_C) * f[1],
                    ]),
                    _ => crate::colour::space::oklab_to_linear([
                        k(c::CHART_SLOT_PLANE_L),
                        k(c::CHART_SLOT_PLANE_C) * compact(f, 0, false, window),
                        k(c::CHART_SLOT_PLANE_C) * compact(f, 1, false, window),
                    ]),
                });
            }
            let p = point(f, window)?;
            let slot = params.slot(p.quotient());
            slot.colour(&p).ok()?.linear().map(|x| x as f32)
        }
    })
}

/// The point in chart units the field's projection gives a left axis: `±∞` on the side it left by, never the clamped
/// finite coordinate, and the axis's own value where it did not leave.
pub fn chart_units(placed: &Placed) -> [f32; 2] {
    let at = |k: usize| match (placed.leaves, placed.sides[k]) {
        (true, s) if s > 0.0 => f32::INFINITY,
        (true, s) if s < 0.0 => f32::NEG_INFINITY,
        _ => placed.point[k],
    };
    [at(0), at(1)]
}

/// A tiling's cell of the point `p` in chart units (SM5a's `smTileXY`): `n` cells across the navigation rectangle
/// `[lo, hi]` on each axis, a `±∞` coordinate taking the rectangle's edge on its side, inset by `10⁻⁹` of the range.
pub fn tile(p: [f32; 2], lo: [f64; 2], hi: [f64; 2], n: [u32; 2]) -> [i64; 2] {
    let cell = |k: usize| {
        let range = hi[k] - lo[k];
        let inset = 1e-9 * range;
        let x = match p[k] {
            x if x == f32::INFINITY => hi[k] - inset,
            x if x == f32::NEG_INFINITY => lo[k] + inset,
            x => f64::from(x),
        };
        ((x - lo[k]) / range * f64::from(n[k])).floor() as i64
    };
    [cell(0), cell(1)]
}

/// The status colours, 8-bit sRGB (SM5, the prototype's `smPaint`): a left system under "none", a past-edge one under
/// "none", and the undetermined run's, the presentation black.
pub const LEFT_SRGB8: [u8; 3] = [62, 58, 66];
pub const PAST_EDGE_SRGB8: [u8; 3] = [44, 50, 58];
pub const UNDETERMINED_SRGB8: [u8; 3] = crate::present::PRESENT_INVALID_SRGB8;

/// The share of its outcome colour an ended run draws "after its end" (the prototype's 0.78).
pub const ENDED_SHARE: f32 = 0.78;

/// The WGSL the assembler places before the nodes of a stain whose target resolves to `resolved`: the projection's
/// section with its uniform at [`UNIFORM_GROUP`] / [`UNIFORM_BINDING`], the encode where the target can leave by a
/// clamp, and `chart_position_place(m, r, p)`. Where nothing is projected onto, `chart_position_place` says so and no
/// uniform is declared.
pub fn block(resolved: Resolved) -> Result<String, String> {
    let types = section(PROJECT_WGSL, "types")?;
    let mut out = String::from(
        "\n// ── Chart position: the target chart's projection, generated from the one Rust source ──\n",
    );
    out.push_str(types);
    out.push_str(
        "
// The target's projection of (m, r, p): the chart point, whether it leaves, the side each axis left by (−1, 0, +1),
// and whether the target has a projection at all.
struct ChartPositionPlaced {
    point: vec2<f32>,
    leaves: bool,
    sides: vec2<f32>,
    projected: bool,
}
",
    );
    let Resolved::Chart(target) = resolved else {
        out.push_str(
            "
fn chart_position_place(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> ChartPositionPlaced {
    return ChartPositionPlaced(vec2<f32>(0.0), false, vec2<f32>(0.0), false);
}
",
        );
        return Ok(out);
    };
    let name = target.section();
    let body = section(PROJECT_WGSL, name)?;
    if body.matches(GENERATED_BINDING).count() != 1 {
        return Err(format!(
            "section `{name}` of the generated projection binds its uniform other than once at `{GENERATED_BINDING}`"
        ));
    }
    let body = body
        .replace(
            GENERATED_BINDING,
            &format!("@group({UNIFORM_GROUP}) @binding({UNIFORM_BINDING})"),
        )
        .replace("fn frag_project(", "fn chart_position_frag_project(");
    out.push_str(&body);
    if target == Target::Latent {
        // The latent chart leaves by a clamp: the encode's clamped controls and their z, with the chart's directions,
        // give the side (the module's note). The other targets leave only by placing nothing, with no side.
        out.push_str(crate::presets::ENCODE_WGSL);
        out.push_str(&format!(
            "
// Row `i` of the target chart's uniform: the latent chart's z₀, q₁ and q₂ are rows 0 to 5, two each.
fn chart_position_row(i: u32) -> vec4<f32> {{ return fp_{name}_uniforms.member.member[i]; }}

// Control `k` of the direction whose first row is `first`.
fn chart_position_q(first: u32, k: u32) -> f32 {{ return chart_position_row(first + k / 4u)[k % 4u]; }}

// The side axis `first` left by: sign(Σ q[k]·z[k]) over the clamped controls it reads, 0 where it read none.
fn chart_position_side(first: u32, clamped: u32, z: array<f32, 8>) -> f32 {{
    var sum = 0.0;
    var read = false;
    for (var k = 0u; k < 8u; k++) {{
        let q = chart_position_q(first, k);
        if ((clamped & (1u << k)) != 0u && q != 0.0) {{
            sum += q * z[k];
            read = true;
        }}
    }}
    return select(0.0, sign(sum), read);
}}

fn chart_position_place(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> ChartPositionPlaced {{
    let o = chart_position_frag_project(m, r, p);
    let e = frag_encode(m, r, p);
    let clamped = (e.notices >> 8u) & 0xffu;
    let sides = vec2<f32>(chart_position_side(2u, clamped, e.z), chart_position_side(4u, clamped, e.z));
    return ChartPositionPlaced(o.point, o.leaves, sides, true);
}}
"
        ));
    } else {
        out.push_str(
            "
fn chart_position_place(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> ChartPositionPlaced {
    let o = chart_position_frag_project(m, r, p);
    return ChartPositionPlaced(o.point, o.leaves, vec2<f32>(0.0), true);
}
",
        );
    }
    Ok(out)
}

/// [`block`] for the source's `target` and `view`, with the constants the source reads: whether it reads the sphere,
/// whether its target is the view's own chart (the View frame's), and whether the target's axes are bounded.
pub fn block_for(target: u32, view: u32) -> Result<String, String> {
    let resolved = resolve(target, view);
    let bounded = matches!(resolved, Resolved::Chart(t) if t.bounded());
    Ok(format!(
        "{}\nconst CHART_POSITION_SPHERE: bool = {};\nconst CHART_POSITION_VIEW_OWN: bool = {};\nconst CHART_POSITION_BOUNDED: bool = {bounded};\n",
        block(resolved)?,
        resolved == Resolved::Sphere,
        target == TARGET_VIEW,
    ))
}

/// Whether the assembled `source` binds the target chart's uniform, which the pipeline then binds at
/// [`UNIFORM_GROUP`] / [`UNIFORM_BINDING`].
pub fn binds(source: &str) -> bool {
    source.contains(&format!(
        "@group({UNIFORM_GROUP}) @binding({UNIFORM_BINDING}) "
    ))
}

/// Whether the node code `text` is Chart position's colour node: it defines the colour slot ([`SLOT_FN`]).
pub fn slots(text: &str) -> bool {
    text.contains(&format!("fn {SLOT_FN}("))
}

/// Whether the node code `text` calls the target's projection, so the assembler places [`block`] for it.
pub fn projects(text: &str) -> bool {
    text.contains(PLACE_FN)
}

/// The baked uniforms that choose the projection the assembler places for a node ([`block_for`]).
pub const CHOOSERS: [&str; 2] = ["target", "view"];

/// `text` with each of [`CHOOSERS`]' `// @uniform` lines given `chosen`'s value as its default, for a node `text` that
/// [`projects`]; any other text as it is. The code reads neither uniform: the choice reaches the assembler only through
/// the declaration it reads [`block_for`]'s arguments from. Don't drop this for "the code bakes its reads": a choice
/// nothing reads would leave every node on the declared default's chart.
pub fn bake(text: &str, chosen: &dyn Fn(&str) -> Option<u32>) -> String {
    if !projects(text) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let rest = line.trim_start().strip_prefix("// @uniform ");
        let named = rest.and_then(|r| {
            CHOOSERS
                .iter()
                .find(|n| r.starts_with(&format!("{n}: u32 = ")))
                .map(|n| (*n, r))
        });
        match named.and_then(|(n, r)| chosen(n).map(|v| (n, r, v))) {
            Some((n, r, v)) => {
                let head = &line[..line.len() - line.trim_start().len()];
                let after = &r[format!("{n}: u32 = ").len()..];
                let tail = after.find(' ').map_or("", |at| &after[at..]);
                let end = if line.ends_with('\n') && !tail.ends_with('\n') {
                    "\n"
                } else {
                    ""
                };
                out.push_str(&format!("{head}// @uniform {n}: u32 = {v}{tail}{end}"));
            }
            None => out.push_str(line),
        }
    }
    out
}

/// The target's decode uniform as bytes, `words` little-endian.
pub fn uniform_bytes(words: &[u32; UNIFORM_WORDS]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The latent chart's home half-range in `z` (SM6's κ for the latent chart): its target plane's `u ∈ [0, 1]` spans
/// `±κ` about the plane's point nearest the origin.
pub const LATENT_HOME_HALF: f64 = 3.0;
