//! The chart-path object (TASK-M2-61; `docs/design/principia_chart_path_sketch.md`; the chart-space model's § 3;
//! chart_composition § 17): a view is a point in chart space and every edit a path through it.
//!
//! - A [`View`] is a [`Map`] seen through the window its `SimConfig` holds: the latent map reads the plane
//!   `(z₀, q₁, q₂)`, a kernel map the chart window `{centre, half}`. The view carries the whole `SimConfig`, so its bytes
//!   and sim key are today's.
//! - An edit is a [`Segment`]: two views, a named [`Family`] and its own [`Timing`]. Each constructor is an operation;
//!   it computes `B` by today's function and records the edits that take `A` to `B` ([`Segment::edits`]). A frame
//!   between the ends calls the very function the operation calls, at its parameter scaled by `s`
//!   ([`Segment::frame`]); the ends are the stored views, `s` compared exactly (§ 17.4).
//! - A [`Path`] is a chain of segments joined bit for bit (Theorem 4).
//! - A frame is recorded by value ([`FrameRecord`]).
//!
//! - Every route that edits a view calls its operation's one leaf ([`leaf`]), which passes the segment through the stop
//!   ([`stop`]; REQ-CHART-060) before its edits are recorded (TASK-M2-64).
//!
//! - A blend is a chart ([`Map::Blend`], [`blend`]; TASK-M2-90): the state blend of two views at a share, its ends
//!   exact, an end itself a blend; its segment ([`Segment::blend`]) runs the share from `A` to `B`, and a pan, zoom
//!   or turn of a blend view reaches both ends.
//!
//! **The arms.** The families are today's operations, the tilt of a latent view, the state blend
//! and, stage 4's, the plane rotation ([`plane`]) and the window ease. A blend's timing and content are
//! stage 4's: its re-timing table ([`retime`]), its alignment ([`align`]) and its frame flags ([`flags`]); the planner's
//! row is [`plan`]. No special case is an if-branch outside a family.

pub mod align;
pub mod anchor;
pub mod blend;
pub mod chain;
pub mod curved;
pub mod family;
pub mod flags;
pub mod leaf;
pub mod lock;
pub mod plan;
mod plane;
pub(crate) mod record;
mod retime;
pub mod saved;
pub mod saved_tilt;
pub mod stop;
mod tilt;
mod timing;

use kernel::chart::nav::Field;
use kernel::chart::parent::ParentParams;
use kernel::chart::{Chart, Latent as LatentChart, REGISTRY};
use kernel::decode::Ic;
use serde::{Deserialize, Serialize};

pub use crate::contract::sim_config::TiltMap;
pub use curved::{centre_u0, held_k, CurvedTilt, Pivot, SliderSpan, LATENT_SPAN, NU0_SPAN};
pub use family::{oblique, tilt_tangent, tilt_vector, Constructor};
pub use lock::{hold_plane, hold_window, ChartLock, Held, Pivoted, Placed};
pub use plane::{geodesic, geodesic_with, AngleRule};
pub use record::{Align, FrameRecord, RECORD_VERSION};
pub use retime::{chord_lengths, probe_grid, spread, Retime, KNOTS, PROBE_SIDE};
pub use saved::Saved;
pub use stop::{Gate, Numbers};
pub use tilt::{latent_basis, share, LatentFrame, Strip, TiltSpec};
pub use timing::{Easing, MonotoneTable, Timing};

use crate::chart_authoring::composed::Composed as ComposedChart;
use crate::contract::set_field::{Edit, SetField, SimField};
use crate::contract::sim_config::{Latent, Plane, SimConfig, Window};
use crate::lock::{point, LockError, Nearest};
use crate::lookup::Tolerances;
use crate::nav::{BasisVector, NavError};

/// A re-timing table on a segment that is not the blend's.
const NOT_THE_BLEND: PathError = PathError::Refused("only the blend takes a re-timing table");

/// Why a path gives no segment or no frame.
#[derive(Clone, Debug, PartialEq)]
pub enum PathError {
    /// The family's own formula refused.
    Nav(NavError),
    /// The lock's own formula refused.
    Lock(LockError),
    /// A family, map or field stage 1 types and does not build (the fence, R-863).
    NotBuilt(&'static str),
    /// The operation does not act on this view's map.
    WrongMap,
    /// Two segments that do not share their join bit for bit (Theorem 4).
    Join,
    /// A record whose `B` its family does not reach from its `A`.
    Rebuilt,
    /// A path parameter or playback fraction that is NaN or outside `[0, 1]`.
    Parameter,
    /// An easing table that is not pinned, monotone and finite.
    Easing,
    /// The kernel refused the operation.
    Refused(&'static str),
    /// A slide's follow failed at the frame `s`: the frame's own solve did not converge (`failure`), so where the
    /// followed minimiser ends is not known. Refused as the solver's failure, never read as the path's end.
    FollowFailed {
        /// The frame whose solve failed.
        s: f64,
        /// How it failed.
        failure: kernel::chart::lock_solve::Failure,
    },
    /// A record's bytes that do not read back.
    Record(String),
}

impl From<NavError> for PathError {
    fn from(e: NavError) -> Self {
        PathError::Nav(e)
    }
}

impl From<LockError> for PathError {
    fn from(e: LockError) -> Self {
        PathError::Lock(e)
    }
}

// ── The view ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A kernel map: which registry chart. The plan is unclear here; chose the registry index alone, the chart's own
/// parameters taken by value where a family needs them (a lock, a save), because today's `SimConfig` holds no chart and
/// its hidden coordinates are `z₀`'s, so storing the chart's words would keep a second copy of `z₀` that a lock or a
/// slider move would leave stale (review 6002173203).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KernelMap {
    /// The chart's index in `kernel::chart::REGISTRY`.
    pub registry: u32,
}

impl KernelMap {
    /// The kernel map of `chart`; [`PathError::WrongMap`] for a chart the registry does not name.
    pub fn of<C: kernel::chart::Chart>(chart: &C) -> Result<Self, PathError> {
        Self::named(chart.name())
    }

    /// The kernel map named `name`; [`PathError::WrongMap`] for a name the registry does not hold.
    pub fn named(name: &str) -> Result<Self, PathError> {
        REGISTRY
            .iter()
            .position(|n| *n == name)
            .map(|i| KernelMap { registry: i as u32 })
            .ok_or(PathError::WrongMap)
    }
}

/// The map: a chart, named coordinates to a signed state. Maps are kernel values; the object never re-implements `Φ`.
/// The composed map is stage 3's and later (sketch § 2).
#[derive(Clone, Debug, PartialEq)]
pub enum Map {
    /// The latent chart, `Φ = z₀ + (2s−1)q₁ + (2t−1)q₂`, its window the plane.
    Latent,
    /// A registry chart, its window `Chart.window`, its hidden coordinates `z₀`'s.
    Kernel(KernelMap),
    /// A saved chart, by value (Save view as chart).
    Saved(Box<Saved>),
    /// The blend chart, by value: two views, a path and a share ([`blend::Blend`]).
    Blend(Box<blend::Blend>),
}

/// The pin (chart_decoder_contract Part 4, "Setting the lock"): the locked pixel, by its screen address in the window's
/// `[0,1]²`, stored (not re-derived), so a slice leaves it where it is on screen, and the point it is held at. Tilt and
/// zoom turn about it.
///
/// The plan is unclear here; chose to hold the pin in the view beside its `SimConfig`, not in `SimConfig`'s lock group,
/// because the sim key must not move with a lock (Part 4, "the lock changes neither") and the lock group's struct is
/// built field by field across the gui; the state store's copy is the gui adapter's (TASK-M8-125).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Pin {
    /// The window's centre, `(½, ½)`, where `z(½, ½) = z₀` whatever the basis: tilt and zoom keep the centre.
    Centre,
    /// An address off the centre, and the point it is held at: tilt and zoom re-solve the centre so this pixel is placed
    /// there again.
    At {
        /// The pixel's address in the window's `[0,1]²`.
        address: [f64; 2],
        /// Where the pixel is held.
        point: PinPoint,
    },
}

/// Where a pin is held: the point its pixel is placed at, recorded when it is set or moved on purpose (a lock, a slice,
/// a slider's move, snap-back) and held through every basis or window edit, so the edits' rounding does not accumulate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum PinPoint {
    /// On the latent map: the latent point, `Φ` at the address.
    Latent(Latent),
    /// On a kernel map: the chart point, `window.at` the address.
    Chart([f64; 2]),
}

impl Pin {
    /// The pin at the address `(s, t)` of `view`, held at the point the view places it: the centre where `2s − 1` and
    /// `2t − 1` are both 0, the kernel's offset of the centre pixel, exactly at `(½, ½)`.
    pub fn at(view: &View, s: f64, t: f64) -> Self {
        let point = match view.window() {
            ViewWindow::Plane(plane) => PinPoint::Latent(point(plane, s, t)),
            ViewWindow::Chart(window) => PinPoint::Chart(window.at(s, t)),
        };
        match (s, t) == (0.5, 0.5) {
            true => Pin::Centre,
            false => Pin::At {
                address: [s, t],
                point,
            },
        }
    }

    /// The pin's address.
    pub fn address(&self) -> [f64; 2] {
        match self {
            Pin::Centre => [0.5, 0.5],
            Pin::At { address, .. } => *address,
        }
    }
}

/// `view`'s pin re-read where an edit moved the pinned state on purpose (a slice, a slider's move): the same address,
/// held at the point the view now places it.
fn reread(view: &View) -> Option<Pin> {
    view.pin.map(|p| {
        let [s, t] = p.address();
        Pin::at(view, s, t)
    })
}

/// A view: a map seen through the window its `SimConfig` holds, the lock's pin, and on a curved map its own tilt and
/// pivot record.
///
/// The plan is unclear here; chose to hold a curved view's tilt in the view beside its `SimConfig`, as the pin is, not
/// in a `SimConfig` group, because today's `SimConfig` has no group for a kernel map's tilt and adding one would move
/// every view's sim key; the tilt's sim-key wiring is the gui adapter's (TASK-M2-64). Absent, a view's bytes are
/// stage 1's.
#[derive(Clone, Debug, PartialEq)]
pub struct View {
    /// The map.
    pub map: Map,
    /// The whole `SimConfig`: the window, the lock and every other group, as today.
    pub sim: SimConfig,
    /// The pin while locked, `None` while free.
    pub pin: Option<Pin>,
    /// A curved view's own tilt ([`Family::CurvedTilt`]); on a saved curved chart the new tilt `R′`. `None` untilted.
    pub tilt: Option<CurvedTilt>,
    /// The pivot record, set by a lock on a tilted curved view and kept through unlock; `None` elsewhere.
    pub pivot: Option<Pivot>,
    /// The lock's anchor, the pinned state stored by value ([`anchor::record`]); `None` while free and on a lock not
    /// yet recorded.
    pub anchor: Option<anchor::Anchor>,
}

/// The window `(c, Q)`, read from a view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ViewWindow<'a> {
    /// The latent map's: `c = z₀`, `Q = [q₁ q₂]`.
    Plane(&'a Plane),
    /// A kernel map's: `c = centre`, `Q = diag(half)`.
    Chart(&'a Window),
}

impl View {
    /// A view of the latent map.
    pub fn latent(sim: SimConfig) -> Self {
        View {
            map: Map::Latent,
            sim,
            pin: None,
            tilt: None,
            pivot: None,
            anchor: None,
        }
    }

    /// A view of the blend chart `blend`: its `SimConfig` its end `A`'s, a leaf's at the bottom of a nest, read for
    /// the groups a blend does not own; no pin, tilt or pivot of its own (a lock on a blend is TASK-M2-65's).
    pub fn blend(blend: blend::Blend) -> Self {
        View {
            sim: blend.a.sim.clone(),
            map: Map::Blend(Box::new(blend)),
            pin: None,
            tilt: None,
            pivot: None,
            anchor: None,
        }
    }

    /// A view of the registry chart `chart`.
    pub fn kernel<C: kernel::chart::Chart>(chart: &C, sim: SimConfig) -> Result<Self, PathError> {
        Ok(View {
            map: Map::Kernel(KernelMap::of(chart)?),
            sim,
            pin: None,
            tilt: None,
            pivot: None,
            anchor: None,
        })
    }

    /// A curved chart's tilt `spec` of this view, the targets' slider spans `span`, turned about the pin: where the view
    /// holds a pivot record, the pixel at its stored address placed at its stored point with its stored offsets `d0`;
    /// else the pivot at the pinned pixel, `window.at(pin)`, placed at the pin's held chart point, its hidden offsets zero
    /// (`[−0, −0]`); or about the window's centre while free or pinned there, the kernel's tilt bit for bit.
    /// [`PathError::WrongMap`] off a kernel map.
    pub fn pivoted(&self, spec: &TiltSpec, span: [f64; 2]) -> Result<Pivoted, PathError> {
        let ViewWindow::Chart(window) = self.window() else {
            return Err(PathError::WrongMap);
        };
        if let Some(Pivot {
            address: [s, t],
            point,
            d0,
            ..
        }) = self.pivot
        {
            return Ok(Pivoted::new(spec, window.at(s, t), point, d0, span));
        }
        let (at, point) = match self.pin {
            Some(Pin::At {
                address: [s, t],
                point: PinPoint::Chart(point),
            }) => (window.at(s, t), point),
            _ => (window.centre, window.centre),
        };
        Ok(Pivoted::new(spec, at, point, [-0.0, -0.0], span))
    }

    /// The view's own placement on a kernel map: its held tilt about its pivot ([`View::pivoted`]), the chart's own
    /// where it holds none.
    pub fn placement(&self) -> Result<Pivoted, PathError> {
        let tilt = self.tilt.unwrap_or_else(untilted);
        self.pivoted(&tilt.spec(), tilt.span)
    }

    /// The window `(c, Q)`, by the map's window shape (one evaluator per shape).
    pub fn window(&self) -> ViewWindow<'_> {
        match &self.map {
            Map::Latent => ViewWindow::Plane(&self.sim.plane),
            Map::Kernel(_) => ViewWindow::Chart(&self.sim.chart.window),
            Map::Saved(saved) => match **saved {
                Saved::Oblique(_) => ViewWindow::Plane(&self.sim.plane),
                Saved::Curved(_) => ViewWindow::Chart(&self.sim.chart.window),
            },
            Map::Blend(blend) => blend.a.window(),
        }
    }

    /// The plane a window edit acts on: the latent map's; [`PathError::WrongMap`] on a kernel map, whose pan and zoom
    /// have their own evaluators ([`family::pan_window`], [`family::zoom_window_by`]) and whose hidden coordinates a slider
    /// moves ([`Segment::control`]); and [`saved_refused`] on a saved chart.
    fn plane(&self) -> Result<&Plane, PathError> {
        match &self.map {
            Map::Latent => Ok(&self.sim.plane),
            Map::Kernel(_) => Err(PathError::WrongMap),
            Map::Saved(_) if saved_curved(&self.map) => Err(PathError::WrongMap),
            Map::Saved(_) => Err(saved_refused()),
            Map::Blend(_) => Err(blend_refused()),
        }
    }

    /// The view's canonical bytes, by which two views are one view (the record's serialisation).
    pub fn bytes(&self) -> Vec<u8> {
        record::view_bytes(self)
    }
}

/// A curved view with no tilt of its own: every angle 0, so no tilt path is taken; its targets name no coordinate.
fn untilted() -> CurvedTilt {
    CurvedTilt {
        tau1: 0.0,
        tau2: 0.0,
        lean: false,
        x: u32::MAX,
        y: u32::MAX,
        span: [LATENT_SPAN, LATENT_SPAN],
    }
}

/// The end a slide places: its stored `B`, or, where the followed minimiser ended and `B` is the last frame, that
/// frame's own end `B`; its anchor dropped, since a frame's placement is not a pinned state of its own.
fn slide_end(b: &View) -> &View {
    match &b.map {
        Map::Blend(blend) => &blend.b,
        _ => b,
    }
}

/// Whether an edit of `family` keeps the lock's recorded anchor: every edit that keeps the pinned state (a pan, a zoom
/// or tilt about the pin, centre on pin, a save), and none that moves it on purpose (a slice, a slider's move, snap-back)
/// or sets or clears the lock: after those the anchor is recorded again ([`anchor::record`]), the words the pin then
/// shows (§ 17.8, "With an excursion").
fn keeps_anchor(family: &Family) -> bool {
    match family {
        Family::Slice { .. } | Family::Control { .. } => false,
        Family::Cut { label } => matches!(label, CutLabel::CentreOnPin | CutLabel::Untilt),
        Family::Stopped { requested, .. } => keeps_anchor(requested),
        _ => true,
    }
}

/// The kernel's refusal of a tilt whose target is not one of the chart's hidden coordinates.
const TARGET_REFUSED: &str = "a target that is not one of the chart's hidden coordinates";

/// The refusal of a rebase by an edit that is not a basis.
const NOT_A_BASIS: &str = "a rebase by an edit that sets no basis";

/// `edits` with a slice frame edit read as the basis it carries: what [`apply`] writes.
fn edits_without_frame(edits: &[SetField]) -> Vec<SetField> {
    edits
        .iter()
        .map(|e| match &e.edit {
            Edit::Sim(SimField::SliceFrame {
                basis: Some((q1, q2)),
                ..
            }) => family::edit(SimField::Basis { q1: *q1, q2: *q2 }),
            _ => e.clone(),
        })
        .collect()
}

/// An edit of what a saved chart's definition holds: an oblique chart's `z₀`, `q₁`, `q₂` are its view's plane, so an
/// edit of that plane would leave the two disagreeing; a curved chart's parent, hidden values and tilt are its
/// definition's too. A saved curved chart's window is its own coordinates, not part of its definition, so its pan and
/// zoom are edits like a kernel chart's; it is tilted again ([`Segment::curved_tilt`]) and saved again
/// ([`Segment::save_view_again`]) rather than edited.
fn saved_refused() -> PathError {
    PathError::Refused(
        "a saved chart's definition is not edited: tilt it again, or save it again from a view",
    )
}

/// Whether `map` is a saved curved chart, whose window edits freely.
fn saved_curved(map: &Map) -> bool {
    matches!(map, Map::Saved(saved) if matches!(**saved, Saved::Curved(_)))
}

/// An edit of a blend view other than the pan, zoom and turn that reach both ends: a slice, a slider, a tilt and the
/// lock of a blend are TASK-M2-65's and later.
fn blend_refused() -> PathError {
    PathError::NotBuilt("an edit of a blend other than its pan, zoom and turn")
}

/// `sim` after `edits`, each written as the state store writes it (`contract::store::write`).
fn apply(sim: &SimConfig, edits: &[SetField]) -> SimConfig {
    let mut out = sim.clone();
    for e in edits {
        match &e.edit {
            Edit::Sim(SimField::Z0(z0)) => out.plane.z0 = *z0,
            Edit::Sim(SimField::Basis { q1, q2 }) => (out.plane.q1, out.plane.q2) = (*q1, *q2),
            Edit::Sim(SimField::Lock(lock)) => out.lock = lock.clone(),
            Edit::Sim(SimField::Window(window)) => out.chart.window = *window,
            other => unreachable!("no family writes {other:?}"),
        }
    }
    out
}

// ── The families ───────────────────────────────────────────────────────────────────────────────────────────────────

/// Why a cut is a cut: an edit with no interior, its `B` stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CutLabel {
    /// Today's chart switch: a jump (the chart-space model's § 3).
    ChartSwitch,
    /// The lock set at a pixel, on the affine or a nonlinear chart: the lock group and the pin, the view unchanged
    /// (chart_decoder_contract Part 4, "Setting the lock": locking does not move the view).
    Lock,
    /// A lock that moves the view to its point: lock validation's re-centre at the nearest feasible point, and a lock
    /// with the centre-on-pin setting on, the lock and centre on pin in one command.
    LockRecentre,
    /// Centre on pin: the pinned pixel brought to the centre, a navigation edit by assignment.
    CentreOnPin,
    /// Snap-back, `z₀ ← z_locked` by assignment.
    SnapBack,
    /// Unlock: the lock group cleared, the view unchanged.
    Unlock,
    /// The untilt of a view pivoted off its own point: the pivot's hidden offsets folded into the slice centre and the
    /// window re-centred so the pinned pixel stays on its state ([`Segment::untilt`]).
    Untilt,
    /// An edit that jumps the view while locked (Home, the resets, presets, steers, capture, a chart switch): not
    /// conformant with R-849 (no jump under a lock) until stage 2's sliding anchor.
    JumpUnderLock,
    /// A raw tilt from a view that is not the committed plane's tilt at its start: raw tilts replace rather than
    /// compose, so the direct operation jumps there.
    TiltReplaces,
    /// A fresh oblique plane put in place of the view's.
    Oblique,
    /// A latent view's basis set whole (a preset, a reset, Home, a typed or steered basis), `z₀` re-solved so the pinned
    /// pixel keeps its point ([`Segment::rebase`]).
    Rebase,
    /// A chart switch under a lock to a target that holds the pinned state: the target re-centred on it, the lock's
    /// record carried unchanged ([`Segment::locked_switch`]).
    SwitchHolds,
    /// A chart switch under a lock to a target that can't hold the pinned state: the target placed at its nearest point
    /// to it, which its pin shows, labelled; the lock's record carried unchanged for the way back.
    SwitchSlides,
}

/// The raw tilt's two forms, each its own route; the targets are the segment's, the same at both ends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TiltForm {
    /// One basis vector (`Constructor::tilt`), from `from` to `to` degrees.
    Single {
        /// The vector tilted.
        which: BasisVector,
        /// `τ` at `A`.
        from: f64,
        /// `τ` at `B`.
        to: f64,
        /// The direction tilted toward.
        target: Latent,
    },
    /// Both basis vectors (`Constructor::tilt_pair`), `(τ₁, τ₂)` from `from` to `to`.
    Pair {
        /// `(τ₁, τ₂)` at `A`.
        from: [f64; 2],
        /// `(τ₁, τ₂)` at `B`.
        to: [f64; 2],
        /// `τ₁`'s and `τ₂`'s targets.
        targets: [Latent; 2],
    },
}

/// A blend's path, by name: nothing outside the blend's evaluator assumes the default (R-943).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendPath {
    /// The default path, block by block in each block's own geometry (design § 17.2).
    BlockLine,
}

/// The named families. Each interior frame calls the direct operation's own function at the scaled parameter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Family {
    /// `pan(A, s·ds, s·dt)`.
    Pan {
        /// The pan along `q₁`, in `[0,1]` addresses.
        ds: f64,
        /// The pan along `q₂`.
        dt: f64,
    },
    /// `zoom(A, s·octaves)`, log-stepped.
    Zoom {
        /// The zoom, in octaves.
        octaves: f64,
    },
    /// The zoom by a factor `k`, a ratio of scales `σ′/σ` (the gui's zoom row): `B` is `q·k`, today's bits; its
    /// interior `zoom_by(A, k^s)`, the same arithmetic at the factor's `s`-th power.
    ZoomFactor {
        /// The factor.
        k: f64,
    },
    /// `slice(A, d, s·t)`, along the part of `d` off the plane.
    Slice {
        /// The direction.
        d: Latent,
        /// The step.
        t: f64,
    },
    /// A slider's move, `z₀[k] ← from + s·(to − from)`, `from` `A`'s own value.
    Control {
        /// The control.
        k: usize,
        /// `z₀[k]` at `A`.
        from: f64,
        /// `z₀[k]` at `B`.
        to: f64,
    },
    /// R-474's raw tilt from the committed plane, `τ` lerped.
    RawTilt {
        /// The committed plane the tilt starts from.
        committed: Box<Plane>,
        /// Which tilt, and its angles and targets.
        form: TiltForm,
    },
    /// No interior: `A` until `s = 1`, then `B`.
    Cut {
        /// Why.
        label: CutLabel,
    },
    /// Save view as chart: the same pixels, another map.
    Commit,
    /// Several window fields eased together on one `s` (export contract Part 3): `z₀` componentwise, the zoom
    /// log-lerped, the basis along the Grassmannian geodesic, a kernel map's window centre componentwise and its
    /// half-widths log-lerped ([`plane::eased`]); `B` stored. [`Segment::window_ease`].
    WindowEase,
    /// R-474's tilt of a latent view (Tip as sheet or Lean each axis, one target or two): the basis
    /// ``latent_basis`` gives on the frame `(e_a, e_b)` at the scale `σ`, `(τ₁, τ₂, γ)` lerped from
    /// `from` to `to`, the map and the targets the same at both ends, `z₀` kept (or re-solved about the pin). On a
    /// curved view it is [`Family::CurvedTilt`].
    R474Tilt {
        /// The frame's horizontal axis `a`.
        a: u32,
        /// The frame's vertical axis `b`.
        b: u32,
        /// The scale `σ`.
        scale: f64,
        /// `(τ₁, τ₂, γ)` at `A`, degrees.
        from: [f64; 3],
        /// `(τ₁, τ₂, γ)` at `B`, degrees.
        to: [f64; 3],
        /// Lean each axis where true, Tip as sheet where false.
        lean: bool,
        /// `τ₁`'s target.
        x: u32,
        /// `τ₂`'s target.
        y: u32,
    },
    /// An edit the stop cut short (REQ-CHART-060): `B` the last valid view along the straight line from `A` to the
    /// view `requested` asks for, at the fraction `lambda` of it ([`stop`]); its interior that line's, its other fields
    /// `B`'s.
    Stopped {
        /// The family the edit asked for.
        requested: Box<Family>,
        /// The fraction of the line the stop accepted, `0 ≤ λ < 1`.
        lambda: f64,
    },
    /// A curved view's own tilt (R-473 T2, R-474 on a curved chart; R-513 on a saved one), `(τ₁, τ₂)` lerped from `from`
    /// to `to`, the map, targets and spans `tilt`'s, the same at both ends; it turns about the view's pivot
    /// ([`View::pivoted`]).
    CurvedTilt {
        /// `(τ₁, τ₂)` at `A`.
        from: [f64; 2],
        /// `(τ₁, τ₂)` at `B`.
        to: [f64; 2],
        /// The map, the targets and the spans.
        tilt: CurvedTilt,
    },
    /// § 17.7's geodesic between two latent planes, the in-plane rotation and scale eased on the same `s`, `B` stored
    /// ([`plane::geodesic`]; [`Segment::plane_rotation`]).
    PlaneRotation,
    /// The state blend, its path named ([`Segment::blend`]): `B` stored, the interior the blend chart at `s`.
    Blend(BlendPath),
    /// The state blend under a lock whose end `B` can't hold the anchor (§ 17.8; [`Segment::locked_blend`]): the anchor
    /// slides along `track`, `B` placed at the track's chart point at each frame; the frame at `s` is the blend at
    /// `s·end`, `end` the track's last frame, 1 unless the followed minimiser ended.
    Slide {
        /// The blend's path.
        path: BlendPath,
        /// The followed minimiser, frame by frame.
        track: anchor::Track,
    },
    /// An edit of a blend view that goes to both ends (§ 17.8: a tilt mid-morph reaches both endpoint charts, each in its
    /// own hidden coordinates and tilt map, about the pinned state), `a` end `A`'s family and `b` end `B`'s, the share
    /// kept: the frame at `u` is the blend of each end's own frame at `u` ([`Segment::on_ends`]).
    Ends {
        /// End `A`'s edit.
        a: Box<Family>,
        /// End `B`'s edit.
        b: Box<Family>,
    },
    /// A slice of a locked blend view mid-morph (§ 17.8): end `A` edited by `a` (a slice or a slider's move), end `B`
    /// re-held to the state `A` then shows at the pin ([`Segment::locked_slice`]).
    LockedSlice {
        /// End `A`'s edit.
        a: Box<Family>,
        /// End `B`'s own edit, in its own hidden coordinates, before it is re-held.
        b: Box<Family>,
    },
    /// The share of a blend view moved from `from` to `to`, its ends kept: a morph continued, or run back
    /// ([`Segment::share`]).
    Share {
        /// The share at `A`.
        from: f64,
        /// The share at `B`.
        to: f64,
    },
    /// The turn of a blend view about its centre, `s·radians` ([`Segment::turn`]).
    Turn {
        /// The turn, in radians.
        radians: f64,
    },
}

// ── The segment ────────────────────────────────────────────────────────────────────────────────────────────────────

/// One edit: two views, a named family and its timing. Built only by its constructors, each an operation.
#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    a: View,
    b: View,
    family: Family,
    edits: Vec<SetField>,
    timing: Timing,
    align: Option<Align>,
}

/// `s` canonicalised: `−0` is `+0`, so one frame has one record; NaN and `s` outside `[0, 1]` are refused.
fn parameter(s: f64) -> Result<f64, PathError> {
    match (0.0..=1.0).contains(&s) {
        true => Ok(s + 0.0),
        false => Err(PathError::Parameter),
    }
}

/// Whether two vectors agree to rounding: each component within `32·ε·‖a‖`. The plan is unclear here; chose 32 ulps of
/// the vector's length because the raw tilt recomputes a basis vector through two normalisations of an 8-vector, each
/// a sum of 8 products and a square root, so a few ulps each. Measured on the baseline's planes at `τ = 0`: bit for bit
/// on the axis and deep planes, 0.49·ε·‖q‖ at most on the skew plane; a tilt that replaces another is off by the
/// replaced tilt itself, a fraction of `‖q‖`.
fn rounding_equal(a: &Latent, b: &Latent) -> bool {
    let size = crate::nav::norm(a).max(crate::nav::norm(b));
    a.iter()
        .zip(b)
        .all(|(x, y)| (x - y).abs() <= 32.0 * f64::EPSILON * size)
}

impl Segment {
    /// The segment from `a` by `family` with `edits`, `B` the view they leave.
    fn of(a: &View, family: Family, edits: Vec<SetField>) -> Self {
        let b = View {
            map: a.map.clone(),
            sim: apply(&a.sim, &edits),
            anchor: a.anchor.filter(|_| keeps_anchor(&family)),
            ..a.clone()
        };
        Segment {
            a: a.clone(),
            b,
            family,
            edits,
            timing: Timing::default(),
            align: None,
        }
    }

    /// The view at `s = 0`.
    pub fn a(&self) -> &View {
        &self.a
    }

    /// The view at `s = 1`.
    pub fn b(&self) -> &View {
        &self.b
    }

    /// The family.
    pub fn family(&self) -> &Family {
        &self.family
    }

    /// The edits that take `A` to `B`, one command, as today's operation returned them.
    pub fn edits(&self) -> &[SetField] {
        &self.edits
    }

    /// The timing.
    pub fn timing(&self) -> &Timing {
        &self.timing
    }

    /// This segment with `timing` in place of its own.
    pub fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    /// The frame at path parameter `s`: `s == 0` is `A` and `s == 1` is `B`, the stored views, never computed; between
    /// them the family's own formula at its scaled parameter.
    pub fn frame(&self, s: f64) -> Result<View, PathError> {
        let s = parameter(s)?;
        if s == 0.0 {
            return Ok(self.a.clone());
        }
        if s == 1.0 {
            return Ok(self.b.clone());
        }
        let a = &self.a;
        if let Some(view) = self.blend_frame(s)? {
            return Ok(view);
        }
        let mut pin = a.pin;
        let mut tilt = a.tilt;
        let edits = match &self.family {
            Family::Pan { ds, dt } => {
                pin = panned(a, s * ds, s * dt);
                vec![pan_edit(a, s * ds, s * dt)?]
            }
            Family::Zoom { octaves } => zoomed(a, family::octave_factor(s * octaves)?)?,
            Family::ZoomFactor { k } => zoomed(a, crate::exact::pow(*k, s))?,
            Family::Slice { d, t } => vec![family::slice(a.plane()?, d, s * t)?],
            Family::Control { k, from, to } => {
                vec![family::control(&a.sim, *k, from + s * (to - from))?]
            }
            Family::RawTilt { committed, form } => {
                about_pin(a, raw_tilt_at(committed, a.plane()?, form, s)?)
            }
            Family::CurvedTilt { from, to, tilt: t } => {
                let lerp = |i: usize| from[i] + s * (to[i] - from[i]);
                tilt = Some(t.at([lerp(0), lerp(1)]));
                Vec::new()
            }
            Family::R474Tilt {
                a: ax,
                b: bx,
                scale,
                from,
                to,
                lean,
                x,
                y,
            } => {
                let at: [f64; 3] = std::array::from_fn(|i| from[i] + s * (to[i] - from[i]));
                let tilt = LatentTilt {
                    a: *ax,
                    b: *bx,
                    scale: *scale,
                    from: *from,
                };
                about_pin(a, tilt.basis(at, *lean, *x, *y)?)
            }
            Family::Stopped { .. } => {
                return Ok(Numbers::of(a).along(Numbers::of(&self.b), s).into(&self.b));
            }
            Family::Cut { .. } | Family::Commit => return Ok(a.clone()),
            Family::WindowEase | Family::PlaneRotation => {
                return plane::eased(a, &self.b, s, &self.family)
            }
            Family::Blend(_) | Family::Turn { .. } | Family::Slide { .. } => {
                unreachable!("a blend's frame is blend_frame's")
            }
            Family::Ends { .. } | Family::LockedSlice { .. } | Family::Share { .. } => {
                return Err(PathError::WrongMap)
            }
        };
        let view = View {
            map: a.map.clone(),
            sim: apply(&a.sim, &edits),
            pin,
            tilt,
            pivot: a.pivot,
            anchor: a.anchor.filter(|_| keeps_anchor(&self.family)),
        };
        Ok(match self.family {
            Family::Slice { .. } | Family::Control { .. } => View {
                pin: reread(&view),
                ..view
            },
            _ => view,
        })
    }

    /// The frame at `0 < s < 1` where the segment is a blend's, `None` elsewhere: the blend chart at `s`
    /// ([`Family::Blend`]), or an edit of a blend view, a pan, zoom or turn at its scaled parameter reaching both ends.
    fn blend_frame(&self, s: f64) -> Result<Option<View>, PathError> {
        let blend = match (&self.family, &self.a.map) {
            (Family::Slide { path, track }, _) => {
                let at = s * track.end();
                let end = anchor::placed(slide_end(&self.b), track.pin, track.at(at));
                return Ok(Some(View::blend(blend::Blend::new(
                    self.a.clone(),
                    end,
                    *path,
                    at,
                )?)));
            }
            (Family::Blend(path), _) => {
                return Ok(Some(View::blend(align::blend_at(
                    &self.a,
                    &self.b,
                    *path,
                    self.align.as_ref(),
                    s,
                )?)))
            }
            (Family::Turn { .. }, Map::Blend(blend)) => blend,
            (Family::Turn { .. }, _) => return Err(PathError::WrongMap),
            (_, Map::Blend(blend)) => blend,
            _ => return Ok(None),
        };
        let at = match &self.family {
            Family::Ends { a, b } => {
                let ea =
                    Self::reach(&blend.a, a)?.ok_or(PathError::NotBuilt("this edit of an end"))?;
                let eb =
                    Self::reach(&blend.b, b)?.ok_or(PathError::NotBuilt("this edit of an end"))?;
                blend.with_ends(ea.frame(s)?, eb.frame(s)?)
            }
            Family::LockedSlice { a, b } => {
                let ea =
                    Self::reach(&blend.a, a)?.ok_or(PathError::NotBuilt("this edit of an end"))?;
                let eb =
                    Self::reach(&blend.b, b)?.ok_or(PathError::NotBuilt("this edit of an end"))?;
                blend.with_ends(ea.frame(s)?, eb.frame(s)?).reholding(true)
            }
            Family::Share { from, to } => blend.at(from + s * (to - from))?,
            Family::Pan { ds, dt } => blend.pan(s * ds, s * dt)?,
            Family::Zoom { octaves } => blend.zoom(family::octave_factor(s * octaves)?)?,
            Family::ZoomFactor { k } => blend.zoom(crate::exact::pow(*k, s))?,
            Family::Turn { radians } => blend.turned(s * radians)?,
            Family::Cut { .. } | Family::Commit => return Ok(Some(self.a.clone())),
            _ => return Err(blend_refused()),
        };
        Ok(Some(View::blend(at)))
    }

    /// The frame shown at playback fraction `u`: the frame at `s = g(ease(u))`, `g` the identity without a re-timing
    /// table. The family never sees `u`.
    pub fn at(&self, u: f64) -> Result<View, PathError> {
        let u = parameter(u)?;
        self.at_eased(self.timing.easing.ease(u))
    }

    /// The frame at the eased fraction `x`: the frame at the path parameter `g(x)`, `g` the segment's re-timing table.
    /// Without one it is [`Segment::frame`]. [`PathError::Refused`] where a table is carried by a family that is not
    /// the blend: only the blend takes `g`.
    pub fn at_eased(&self, x: f64) -> Result<View, PathError> {
        let x = parameter(x)?;
        match &self.timing.retime {
            None => self.frame(x),
            Some(table) => {
                if !matches!(self.family, Family::Blend(_)) {
                    return Err(NOT_THE_BLEND);
                }
                self.frame(table.g(x))
            }
        }
    }

    /// This segment with the re-timing table of its blend (design § 17.9), read through `leaves`: a pure function of
    /// `(A, B, path)`. [`PathError::Refused`] on a segment that is not [`Family::Blend`].
    pub fn retimed<L: blend::Leaves>(mut self, leaves: &L) -> Result<Self, PathError> {
        let Family::Blend(path) = self.family else {
            return Err(NOT_THE_BLEND);
        };
        self.timing.retime = Some(Retime::build(
            &self.a,
            &self.b,
            path,
            self.align.as_ref(),
            leaves,
        )?);
        Ok(self)
    }

    /// This segment with the alignment `t` of its blend's end `B` (design § 17.10): a frame between the ends reads `B`
    /// at `T_s p`, `T_s = T^(1−s)`, the identity at `s = 1`. [`PathError::Refused`] on a segment that is not
    /// [`Family::Blend`], and where an end can't be moved ([`align::moved`]). It changes the blend's frames, so a
    /// re-timing table is built after it, never before.
    pub fn aligned(mut self, t: Align) -> Result<Self, PathError> {
        if !matches!(self.family, Family::Blend(_)) {
            return Err(PathError::Refused("only the blend takes an alignment"));
        }
        if self.timing.retime.is_some() {
            return Err(PathError::Refused(
                "an alignment after the re-timing table it would change",
            ));
        }
        if self.a.pin.is_some() || self.a.anchor.is_some() {
            return Err(PathError::Refused(
                "alignment under a lock: the anchor is the correspondence",
            ));
        }
        align::moved(&self.b, &t)?;
        self.align = Some(t);
        Ok(self)
    }

    /// This segment aligned by the fit of `B` to `A` over the probe grid ([`align::fit`]).
    pub fn aligned_fit<L: blend::Leaves>(self, leaves: &L) -> Result<Self, PathError> {
        let t = align::fit(&self.a, &self.b, leaves)?;
        self.aligned(t)
    }

    /// The alignment, if the segment carries one.
    pub fn align(&self) -> Option<&Align> {
        self.align.as_ref()
    }

    /// The record of the frame at the eased fraction `x`, by value: `x` itself, with the table's hash beside it where
    /// the segment is re-timed, never `g(x)` in its place.
    pub fn record(&self, x: f64) -> Result<FrameRecord, PathError> {
        Ok(FrameRecord {
            a: self.a.clone(),
            b: self.b.clone(),
            family: self.family.clone(),
            s_bits: parameter(x)?.to_bits(),
            align: self.align,
            retime_hash: self.timing.retime.as_ref().map(Retime::hash),
            anchor_words: None,
        })
    }

    // ── The constructors: today's operations ───────────────────────────────────────────────────────────────────────

    /// Pan by `(ds, dt)` of the view's `[0,1]²` addresses (chart_decoder_contract Part 4, "Pan"): `Δz₀ = 2ds·q₁ +
    /// 2dt·q₂`, the same plane, another window.
    /// The pin moves with the content: it stays on the pixel it marked.
    /// On a kernel map the window's centre moves by `(2ds·h_u, 2dt·h_v)`, the pixel at `(½ + ds, ½ + dt)` becoming the
    /// centre ([`family::pan_window`]), the window shape's evaluator.
    pub fn pan(a: &View, ds: f64, dt: f64) -> Result<Self, PathError> {
        if let Map::Blend(blend) = &a.map {
            return Ok(Self::navigated(
                a,
                Family::Pan { ds, dt },
                blend.pan(ds, dt)?,
            ));
        }
        let e = pan_edit(a, ds, dt)?;
        let seg = Self::of(a, Family::Pan { ds, dt }, vec![e]);
        Ok(seg.pinned(panned(a, ds, dt)))
    }

    /// Zoom by `octaves` about the pin, or the centre while free (Part 4, "Zoom"; R-83): on the latent map
    /// `q₁, q₂ ×= 2^−octaves`, on a kernel map the window's half-widths, each by one common factor; where the pin is off
    /// the centre, the centre re-solved so the pinned pixel keeps its point ([`hold_plane`], [`hold_window`]).
    pub fn zoom(a: &View, octaves: f64) -> Result<Self, PathError> {
        if let Map::Blend(blend) = &a.map {
            let k = family::octave_factor(octaves)?;
            return Ok(Self::navigated(a, Family::Zoom { octaves }, blend.zoom(k)?));
        }
        let edits = zoomed(a, family::octave_factor(octaves)?)?;
        Ok(Self::of(a, Family::Zoom { octaves }, edits))
    }

    /// Zoom by the factor `k` about the pin, or the centre while free: [`Segment::zoom`]'s arithmetic at the factor
    /// itself, `q·k` (or a kernel map's half-widths times `k`), so a route that reads its zoom as a ratio of scales `σ′/σ`
    /// (the gui's zoom row) keeps its bits. [`NavError::DegeneratePlane`] for a factor 0 or not finite.
    pub fn zoom_factor(a: &View, k: f64) -> Result<Self, PathError> {
        if let Map::Blend(blend) = &a.map {
            return Ok(Self::navigated(a, Family::ZoomFactor { k }, blend.zoom(k)?));
        }
        let edits = zoomed(a, k)?;
        Ok(Self::of(a, Family::ZoomFactor { k }, edits))
    }

    /// The turn of the blend view `a` by `radians` about its centre, held by the blend and applied to the address both
    /// ends read ([`blend::Blend::turned`]). [`PathError::WrongMap`] on a view that is not a blend: neither window shape
    /// turns today.
    pub fn turn(a: &View, radians: f64) -> Result<Self, PathError> {
        let Map::Blend(blend) = &a.map else {
            return Err(PathError::WrongMap);
        };
        Ok(Self::navigated(
            a,
            Family::Turn { radians },
            blend.turned(radians)?,
        ))
    }

    /// The geodesic between the planes of the latent views `a` and `b` (design § 17.7), which differ in their plane
    /// alone: the frame carried along the Grassmannian geodesic with its in-plane rotation and scale eased on the same
    /// `s`, `B` stored. [`PathError::WrongMap`] off a latent plane, [`PathError::Refused`] where the ends differ in more
    /// than the plane or hold a lock.
    pub fn plane_rotation(a: &View, b: &View) -> Result<Self, PathError> {
        plane::check_ends(a, b, true)?;
        Ok(Self::stored(a, b, Family::PlaneRotation))
    }

    /// Several window fields of `a` eased together to `b`'s on one `s` (export contract Part 3): on a latent plane the
    /// same frame as [`Segment::plane_rotation`], on a kernel map's window its centre and log-lerped half-widths.
    /// [`PathError::Refused`] where the ends differ in more than the window or hold a lock.
    pub fn window_ease(a: &View, b: &View) -> Result<Self, PathError> {
        plane::check_ends(a, b, false)?;
        Ok(Self::stored(a, b, Family::WindowEase))
    }

    /// The segment from `a` to the stored `b` by `family`, the edits the numbers' difference.
    fn stored(a: &View, b: &View, family: Family) -> Self {
        Segment {
            a: a.clone(),
            b: b.clone(),
            family,
            edits: number_edits(a, b),
            timing: Timing::default(),
            align: None,
        }
    }

    /// The state blend from `a` to `b` on `path` (R-926 item 3, R-943): `B` stored; the frame at `0 < s < 1` the blend
    /// chart at `s`, and the ends the stored views, `s` compared exactly (§ 17.4). Either end may itself be a blend.
    pub fn blend(a: &View, b: &View, path: BlendPath) -> Self {
        Segment {
            a: a.clone(),
            b: b.clone(),
            family: Family::Blend(path),
            edits: Vec::new(),
            timing: Timing::default(),
            align: None,
        }
    }

    /// The state blend from the locked view `a` to `b` on `path`, under the lock (§ 17.8; the chart-space model's
    /// Theorems 7 and 8): `b` re-centred on `a`'s recorded anchor ([`anchor::recentre`]). Where it holds the anchor, a
    /// blend whose frames show the stored words at the pin. Where it can't, the anchor slides ([`Family::Slide`]) over
    /// `frames` frames: `B` the end placed at the followed minimiser, carrying its own pinned state as its anchor, or,
    /// where the followed minimiser ends, the frame at the last `s` where it exists, a blend view pinned where `a` is,
    /// with no anchor until the user goes on, which re-pins ([`anchor::record`]). `norm` is lookup's `‖·‖_phys`.
    pub fn locked_blend<L, N>(
        a: &View,
        b: &View,
        path: BlendPath,
        leaves: &L,
        norm: N,
        frames: usize,
    ) -> Result<(Self, anchor::LockedEnd), PathError>
    where
        L: blend::Leaves,
        N: Fn(&Ic<f64>, &Ic<f64>) -> f64,
    {
        match anchor::recentre(a, b, leaves, norm, frames)? {
            anchor::Recentred::Holds(b) => Ok((Self::blend(a, &b, path), anchor::LockedEnd::Holds)),
            anchor::Recentred::Slides { end, track } => {
                let (pin, _) = anchor::pin_address(a).ok_or(LockError::NotLocked)?;
                let last = track.end();
                let x = track.at(last);
                let label = match track.ended {
                    true => anchor::LockedEnd::Ended { s: last },
                    false => anchor::LockedEnd::Slides {
                        not_nearest: track.not_nearest(1.0),
                    },
                };
                let placed = anchor::placed(&end, pin, x);
                let b = match track.ended {
                    false => {
                        let mut b = placed;
                        b.sim.lock = a.sim.lock.clone();
                        b.pin = Some(Pin::at(&b, pin[0], pin[1]));
                        let shown = anchor::decoded(anchor::state_at(&b, leaves, pin)?)?;
                        b.anchor = Some(anchor::Anchor::of(&shown.ic, false));
                        b
                    }
                    true => {
                        let mut v = View::blend(blend::Blend::new(a.clone(), placed, path, last)?);
                        v.pin = a.pin;
                        v
                    }
                };
                let seg = Segment {
                    a: a.clone(),
                    b,
                    family: Family::Slide { path, track },
                    edits: Vec::new(),
                    timing: Timing::default(),
                    align: None,
                };
                Ok((seg, label))
            }
        }
    }

    /// A chart switch under a lock (§ 17.8): the named target `b` re-centred on the pinned state, its pivot its own, the
    /// lock's record (the anchor, the pin's address) carried from `a` unchanged. Where `b` holds the pinned state, a cut
    /// labelled `SwitchHolds`, its pin showing the stored words; where it can't, `b` placed at its nearest point to it
    /// (§ 17.8's definition), a cut labelled `SwitchSlides`, its pin showing that point and the record kept, marked
    /// `slid`, so a switch back finds it. A switch has no interior, so no track is followed.
    pub fn locked_switch<L, N>(a: &View, b: &View, leaves: &L, norm: N) -> Result<Self, PathError>
    where
        L: blend::Leaves,
        N: Fn(&Ic<f64>, &Ic<f64>) -> f64,
    {
        let record = a.anchor.ok_or(PathError::NotBuilt(
            "a locked chart switch from a view with no recorded anchor",
        ))?;
        let (pin, _) = anchor::pin_address(a).ok_or(LockError::NotLocked)?;
        let target = View {
            pivot: None,
            anchor: None,
            ..b.clone()
        };
        let (mut to, label) = match anchor::recentre(a, &target, leaves, &norm, 2) {
            Ok(anchor::Recentred::Holds(v)) => (v, CutLabel::SwitchHolds),
            Ok(anchor::Recentred::Slides { end, .. }) => {
                let found = anchor::nearest(&end, leaves, pin, &record)?;
                (anchor::place(&end, pin, found.x), CutLabel::SwitchSlides)
            }
            Err(e) => return Err(e),
        };
        to.sim.lock = a.sim.lock.clone();
        to.pin = Some(match pin == [0.5, 0.5] {
            true => Pin::Centre,
            false => Pin::at(&to, pin[0], pin[1]),
        });
        to.anchor = Some(anchor::Anchor {
            slid: label == CutLabel::SwitchSlides,
            ..record
        });
        Ok(Self::cut(a, to, label))
    }

    /// The edit of the blend view `v` that goes to both ends (§ 17.8): `ea` an edit of its end `A`, `eb` of its end `B`,
    /// each that end's own operation (a tilt about the pin in its own hidden coordinates and tilt map, a pan, a zoom);
    /// `B` the blend at the same share of their ends. [`PathError::Join`] where an edit does not start at its end, bit for
    /// bit; [`PathError::WrongMap`] off a blend view.
    pub fn on_ends(v: &View, ea: &Segment, eb: &Segment) -> Result<Self, PathError> {
        let Map::Blend(blend) = &v.map else {
            return Err(PathError::WrongMap);
        };
        if ea.a.bytes() != blend.a.bytes() || eb.a.bytes() != blend.b.bytes() {
            return Err(PathError::Join);
        }
        let to = blend.with_ends(ea.b.clone(), eb.b.clone());
        Ok(Self::navigated(
            v,
            Family::Ends {
                a: Box::new(ea.family.clone()),
                b: Box::new(eb.family.clone()),
            },
            to,
        ))
    }

    /// A slice of the locked blend view `v` mid-morph (§ 17.8): `ea`, a slice or a slider's move of its end `A`, `eb` the
    /// same slice of end `B` in its own hidden coordinates, and `B` then re-held at every frame to the state `A` shows at
    /// the pin ([`anchor::rehold`]); `B` the blend with both ends edited and `B` re-held, both ends' anchors the state
    /// `A` shows at the pin. [`PathError::Join`] where an edit does not start at its end; [`PathError::WrongMap`] off a
    /// blend view.
    pub fn locked_slice<L: blend::Leaves>(
        v: &View,
        ea: &Segment,
        eb: &Segment,
        leaves: &L,
    ) -> Result<Self, PathError> {
        let Map::Blend(blend) = &v.map else {
            return Err(PathError::WrongMap);
        };
        if ea.a.bytes() != blend.a.bytes() || eb.a.bytes() != blend.b.bytes() {
            return Err(PathError::Join);
        }
        let slices = |f: &Family| matches!(f, Family::Slice { .. } | Family::Control { .. });
        if !slices(&ea.family) || !slices(&eb.family) {
            return Err(PathError::NotBuilt(
                "a locked mid-morph slice of another edit",
            ));
        }
        let a = anchor::record(&ea.b, leaves)?;
        // In the engine's `‖·‖_phys`, as each frame's own re-hold decides it (`Blend::end_b`).
        let (mut b, holds) = anchor::rehold(&a, &eb.b, leaves, crate::lookup::phys, blend.s())?;
        // Where `B` can't hold `A`'s pinned state it carries no anchor: the frame slides, never claiming the words.
        if holds {
            b.anchor = a.anchor;
            b.sim.lock = a.sim.lock.clone();
            b.pin = a.pin;
        }
        Ok(Self::navigated(
            v,
            Family::LockedSlice {
                a: Box::new(ea.family.clone()),
                b: Box::new(eb.family.clone()),
            },
            blend.with_ends(a, b),
        ))
    }

    /// The share of the blend view `v` moved to `to`, its ends kept: the morph continued from its parameter, or run back
    /// to `A` at `to = 0`, whose frame is end `A`'s own pixels, the end rule. [`PathError::WrongMap`] off a blend view.
    pub fn share(v: &View, to: f64) -> Result<Self, PathError> {
        let Map::Blend(blend) = &v.map else {
            return Err(PathError::WrongMap);
        };
        let to = parameter(to)?;
        Ok(Self::navigated(
            v,
            Family::Share {
                from: blend.s(),
                to,
            },
            blend.at(to)?,
        ))
    }

    /// The edit `family` of the blend view `a`, its `B` the blend `to`.
    fn navigated(a: &View, family: Family, to: blend::Blend) -> Self {
        Segment {
            a: a.clone(),
            b: View::blend(to),
            family,
            edits: Vec::new(),
            timing: Timing::default(),
            align: None,
        }
    }

    /// `B`'s pin set to `pin`.
    fn pinned(mut self, pin: Option<Pin>) -> Self {
        self.b.pin = pin;
        self
    }

    /// Slice by `t` along the hidden direction `d` (Part 4, "Slice"): `z₀ += t·off_plane(d)`.
    /// The pin stays at its address, held at the point the slice moves it to.
    pub fn slice(a: &View, d: &Latent, t: f64) -> Result<Self, PathError> {
        let e = family::slice(a.plane()?, d, t)?;
        let seg = Self::of(a, Family::Slice { d: *d, t }, vec![e]);
        let pin = reread(&seg.b);
        Ok(seg.pinned(pin))
    }

    /// A slider's move of the control `k` to `value` (Part 4, "Sliders are re-based"): `z₀[k] ← value`, from `A`'s own
    /// value. While locked it is an excursion from the anchor, which it keeps.
    pub fn control(a: &View, k: usize, value: f64) -> Result<Self, PathError> {
        match a.map {
            Map::Saved(_) => return Err(saved_refused()),
            Map::Blend(_) => return Err(blend_refused()),
            _ => {}
        }
        let e = family::control(&a.sim, k, value)?;
        let from = a.sim.plane.z0[k];
        let seg = Self::of(a, Family::Control { k, from, to: value }, vec![e]);
        let pin = reread(&seg.b);
        Ok(seg.pinned(pin))
    }

    /// The raw tilt of `which` toward `target` from `from` to `to` degrees, from `constructor`'s committed plane
    /// (Part 4, "Tilt"; chart_reference §1.1). A raw tilt family where the committed plane's tilt at `from` is `A`'s
    /// basis to rounding, so the interior starts at `A`; otherwise a cut labelled `TiltReplaces` (raw tilts replace
    /// rather than compose, so the direct operation jumps there).
    pub fn raw_tilt(
        constructor: &Constructor,
        a: &View,
        which: BasisVector,
        (from, to): (f64, f64),
        target: &Latent,
    ) -> Result<Self, PathError> {
        let form = TiltForm::Single {
            which,
            from,
            to,
            target: *target,
        };
        Self::tilted(constructor, a, form)
    }

    /// The raw tilt of both basis vectors, `(τ₁, τ₂)` from `from` to `to` toward `targets`; as [`Segment::raw_tilt`].
    pub fn raw_tilt_pair(
        constructor: &Constructor,
        a: &View,
        from: [f64; 2],
        to: [f64; 2],
        targets: [&Latent; 2],
    ) -> Result<Self, PathError> {
        let form = TiltForm::Pair {
            from,
            to,
            targets: [*targets[0], *targets[1]],
        };
        Self::tilted(constructor, a, form)
    }

    /// A raw tilt of `form`: its end by the direct operation, its family a raw tilt where it starts at `A`.
    fn tilted(constructor: &Constructor, a: &View, form: TiltForm) -> Result<Self, PathError> {
        let plane = a.plane()?;
        let committed = constructor.committed().clone();
        let end = about_pin(a, raw_tilt_at(&committed, plane, &form, 1.0)?);
        let family = match starts_at(&committed, plane, &form) {
            true => Family::RawTilt {
                committed: Box::new(committed),
                form,
            },
            false => Family::Cut {
                label: CutLabel::TiltReplaces,
            },
        };
        Ok(Self::of(a, family, end))
    }

    /// The lock at the affine chart's pixel `(s, t)` (Part 4, "Setting the lock"): the lock group, `z_locked` the
    /// kernel's `Φ` there, and the pin at `(s, t)`; `z₀` and the basis are not edited. A cut labelled `Lock`.
    pub fn lock(a: &View, s: f64, t: f64) -> Result<Self, PathError> {
        a.plane()?;
        let e = lock::set(&a.sim.plane, s, t)?;
        let seg = Self::of(a, cut(CutLabel::Lock), vec![e]);
        Ok(seg.pinned(Some(Pin::at(a, s, t))))
    }

    /// The lock at the affine chart's pixel `(s, t)` with the centre-on-pin setting on (render_gui_spec §G4, off by
    /// default): the lock and centre on pin in one command, `z₀ ← z_locked` and the lock group, the pin at the centre.
    /// A cut labelled `LockRecentre`.
    pub fn lock_centred(a: &View, s: f64, t: f64) -> Result<Self, PathError> {
        let locked = Self::lock(a, s, t)?;
        let centred = Self::centre_on_pin(locked.b())?;
        Ok(Self::joined(a, &[locked, centred], CutLabel::LockRecentre))
    }

    /// One command of `parts`, a chain from `a`, `B` the last part's, a cut labelled `label`: their edits in the order a
    /// lock's command sends them, `z₀`, then the lock group, then the window (the order is not read: each edits its own
    /// field).
    fn joined(a: &View, parts: &[Segment], label: CutLabel) -> Self {
        let rank = |e: &SetField| match e.edit {
            Edit::Sim(SimField::Z0(_)) => 0,
            Edit::Sim(SimField::Lock(_)) => 1,
            _ => 2,
        };
        let mut edits: Vec<SetField> = parts.iter().flat_map(|p| p.edits.clone()).collect();
        edits.sort_by_key(rank);
        let b = parts.last().map_or_else(|| a.clone(), |p| p.b.clone());
        Segment {
            a: a.clone(),
            b,
            family: cut(label),
            edits,
            timing: Timing::default(),
            align: None,
        }
    }

    /// Centre on pin (Part 4, "Setting the lock"): a navigation edit that brings the pinned pixel to the centre. On the
    /// latent map `z₀ ← ` the pin's held point, by assignment (`Φ` at the pinned address where nothing has rounded it),
    /// so after snap-back `z₀ ← z_locked`; the pin is then the centre. A cut labelled `CentreOnPin`;
    /// [`LockError::NotLocked`] while free. On a kernel map, see [`Segment::centre_on_pin_chart`].
    pub fn centre_on_pin(a: &View) -> Result<Self, PathError> {
        let pin = a.pin.ok_or(LockError::NotLocked)?;
        let plane = a.plane()?;
        let held = match pin {
            Pin::At {
                point: PinPoint::Latent(z),
                ..
            } => z,
            other => point(plane, other.address()[0], other.address()[1]),
        };
        let e = lock::centre_on_pin(held);
        let seg = Self::of(a, cut(CutLabel::CentreOnPin), vec![e]);
        Ok(seg.pinned(Some(Pin::Centre)))
    }

    /// Centre on pin on the nonlinear `chart`: the window's centre moved to the pin's chart point, and `z₀` the
    /// centre's controls, `z_locked`'s where the chart's axes set them, the chart's frozen ones elsewhere; the pin is then
    /// the centre. A cut labelled `CentreOnPin`.
    pub fn centre_on_pin_chart(a: &View, chart: &ComposedChart) -> Result<Self, PathError> {
        if a.map != Map::Kernel(KernelMap::named(&chart.name())?) {
            return Err(PathError::WrongMap);
        }
        let hidden = chart.hidden().ok_or(PathError::WrongMap)?;
        let pin = a.pin.ok_or(LockError::NotLocked)?;
        let held = match pin {
            Pin::At {
                point: PinPoint::Chart(uv),
                ..
            } => uv,
            other => a
                .sim
                .chart
                .window
                .at(other.address()[0], other.address()[1]),
        };
        let edits = lock::centre_on_pin_chart(&a.sim, hidden.frozen, hidden.set_by_axes, held);
        let seg = Self::of(a, cut(CutLabel::CentreOnPin), Vec::from(edits));
        Ok(seg.pinned(Some(Pin::Centre)))
    }

    /// The lock at the pixel `(s, t)` of `A`'s window on the nonlinear `chart`, under the link selection `S`, `norm` and
    /// `tol` lookup's (the contract's definition): the lock group alone, the pin at `(s, t)`, the window not re-centred,
    /// so the pinned pixel decodes the clicked state bit for bit. A cut labelled `Lock`, and what the lock found. On a
    /// tilted curved view the view gains the pivot record ([`Pivot`]) where the lock is placed; a pixel the tilt moves off its
    /// own point is [`Segment::lock_on_tilted`]'s.
    pub fn lock_on_chart(
        a: &View,
        chart: &ComposedChart,
        (s, t): (f64, f64),
        tol: &Tolerances,
    ) -> Result<(Self, ChartLock), PathError> {
        if a.map != Map::Kernel(KernelMap::named(&chart.name())?) {
            return Err(PathError::WrongMap);
        }
        let hidden = chart.hidden().ok_or(PathError::WrongMap)?;
        let pivot = pivot_at(a, (s, t))?;
        if let Some(record) = pivot {
            // The chart decodes the window's own point with no hidden offset: it is the clicked state only where the tilt
            // leaves the pixel there. Anywhere else the state is the tilted chart's ([`Segment::lock_on_tilted`]).
            let own = a.sim.chart.window.at(s, t);
            let moved = record.point.map(f64::to_bits) != own.map(f64::to_bits)
                || record.d0.iter().any(|d| *d != 0.0);
            if moved {
                return Err(PathError::Refused(
                    "the tilt places this pixel off its own point: lock it through the tilted chart (lock_on_tilted)",
                ));
            }
        }
        let (e, found) = lock::set_on_chart(chart, hidden, &a.sim.chart.window, s, t, tol)?;
        let mut seg = Self::of(a, cut(CutLabel::Lock), vec![e]).pinned(Some(Pin::at(a, s, t)));
        seg.b.pivot = pivot;
        Ok((seg, found))
    }

    /// The lock at the pixel `(s, t)` of the tilted curved view `a`, through its tilted chart `tilted` (`chart` is the same
    /// chart composed, for lookup's ladder): the clicked state is the state the view draws there, the chart decoded at
    /// the point the view's placement gives that pixel with the placement's hidden offsets, and the view gains a pivot
    /// record holding that point and those offsets. Neither the window nor the tilt moves. A cut labelled `Lock`.
    /// [`PathError::WrongMap`] on an untilted view, whose lock is [`Segment::lock_on_chart`]'s.
    pub fn lock_on_tilted<C>(
        a: &View,
        tilted: &C,
        chart: &ComposedChart,
        (s, t): (f64, f64),
        tol: &Tolerances,
    ) -> Result<(Self, ChartLock), PathError>
    where
        C: kernel::chart::hidden::Tiltable<Param = f64>,
    {
        if a.map != Map::Kernel(KernelMap::of(tilted)?)
            || a.map != Map::Kernel(KernelMap::named(&chart.name())?)
        {
            return Err(PathError::WrongMap);
        }
        let hidden = chart.hidden().ok_or(PathError::WrongMap)?;
        let pivot = pivot_at(a, (s, t))?.ok_or(PathError::WrongMap)?;
        let ([x, y], two) = a.placement()?.targets();
        let shift = kernel::chart::hidden::Shift::pair(x, pivot.d0[0], y, pivot.d0[1], two);
        let placed = Placed {
            point: pivot.point,
            offsets: pivot.d0,
        };
        let (e, found) = lock::set_on_placed(
            chart,
            hidden,
            tilted,
            &a.sim.chart.window,
            &placed,
            &shift,
            tol,
        )?;
        let mut seg = Self::of(a, cut(CutLabel::Lock), vec![e]).pinned(Some(Pin::at(a, s, t)));
        seg.b.pivot = Some(pivot);
        Ok((seg, found))
    }

    /// The untilt of the curved view `a` of `chart`: its tilt set to zero. A view whose tilt turns about its own point
    /// with no hidden offset is [`Segment::curved_tilt`] to zero angles. A view pivoted elsewhere (a pivot record whose
    /// point is not its pixel's own, or whose offsets are not zero) is a cut labelled `Untilt` that keeps every pixel's
    /// state where the pivot is: the offsets fold into the slice centre (`value` reads each target's value there, and
    /// the folded chart is returned beside the segment), the window is re-centred so the pinned pixel decodes the
    /// pinned state ([`hold_window`], whose per-axis [`Held`] flags the untilt returns: where an axis is not held no float
    /// centre reaches the pinned point, the centre's ulp being coarser than the point's, and the pinned pixel is one ulp
    /// of the window's centre off it), and the record is left with offsets `[−0, −0]` at its pixel's own point. The pin
    /// is kept. A second untilt folds nothing. Don't fold the offsets into `d0`'s successor tilt instead: the next tilt
    /// would start from the old offset, shifting the pinned pixel twice.
    ///
    /// A target the folded chart cannot be sliced at, one `value` cannot read, and the held `K`, whose offset is in its
    /// warp coordinate and not its value, are refused.
    pub fn untilt<C>(
        a: &View,
        chart: &C,
        value: impl Fn(u32) -> Option<f64>,
    ) -> Result<(Self, C, Held<2>), PathError>
    where
        C: SliderSpan + kernel::chart::hidden::Hidden<Param = f64> + Clone,
    {
        let tilt = a.tilt.ok_or(PathError::Refused("the view holds no tilt"))?;
        let zero = tilt.at([0.0, 0.0]);
        let ViewWindow::Chart(window) = a.window() else {
            return Err(PathError::WrongMap);
        };
        let canonical = match a.pivot {
            None => true,
            Some(p) => {
                p.point.map(f64::to_bits) == window.at(p.address[0], p.address[1]).map(f64::to_bits)
                    && p.d0.iter().all(|d| *d == 0.0)
            }
        };
        if canonical {
            let seg = Self::curved_tilt(a, chart, &zero.spec())?;
            return Ok((seg, chart.clone(), [true; 2]));
        }
        let pivot = a.pivot.ok_or(PathError::WrongMap)?;
        let window = *window;
        let targets = [(tilt.x, pivot.d0[0]), (tilt.y, pivot.d0[1])];
        let count = 1 + usize::from(tilt.spec().two_targets());
        let mut folded = chart.clone();
        let mut z0 = a.sim.plane.z0;
        for (k, d) in targets.into_iter().take(count) {
            if k == kernel::chart::construction::HELD_K {
                return Err(PathError::Refused(
                    "the held K's offset is in its warp coordinate: its fold is not built",
                ));
            }
            let at = value(k).ok_or(PathError::Refused(TARGET_REFUSED))?;
            folded = folded
                .sliced(k, at + d)
                .ok_or(PathError::Refused(TARGET_REFUSED))?;
            // A physical target (past the latent vector) has no z0 slot: the sliced chart carries it.
            if let Some(z) = z0.get_mut(k as usize) {
                *z = at + d;
            }
        }
        let (centre, held) = hold_window(&window, pivot.address, &pivot.point);
        let moved = Window {
            centre,
            half: window.half,
        };
        let edits = vec![
            family::edit(SimField::Z0(z0)),
            family::edit(SimField::Window(moved)),
        ];
        let mut seg = Self::of(a, cut(CutLabel::Untilt), edits);
        let own = moved.at(pivot.address[0], pivot.address[1]);
        seg.b.tilt = Some(zero);
        seg.b.pivot = Some(Pivot {
            point: own,
            d0: [-0.0, -0.0],
            ..pivot
        });
        if let Some(Pin::At { address, .. }) = a.pin {
            seg.b.pin = Some(Pin::At {
                address,
                point: PinPoint::Chart(own),
            });
        }
        Ok((seg, folded, held))
    }

    /// The lock on the nonlinear `chart` with the centre-on-pin setting on: the lock and centre on pin in one command,
    /// `z₀`, the lock group and the window, the pin at the centre. A cut labelled `LockRecentre`.
    pub fn lock_on_chart_centred(
        a: &View,
        chart: &ComposedChart,
        at: (f64, f64),
        tol: &Tolerances,
    ) -> Result<(Self, ChartLock), PathError> {
        let (locked, found) = Self::lock_on_chart(a, chart, at, tol)?;
        let centred = Self::centre_on_pin_chart(locked.b(), chart)?;
        let seg = Self::joined(a, &[locked, centred], CutLabel::LockRecentre);
        Ok((seg, found))
    }

    /// The re-centre lock validation offers (R-593): the lock at `nearest`, `z₀` moved there, the pin at the centre; a
    /// cut labelled `LockRecentre`.
    pub fn recentre(a: &View, nearest: &Nearest) -> Self {
        let seg = Self::of(
            a,
            cut(CutLabel::LockRecentre),
            Vec::from(lock::recentre(nearest)),
        );
        seg.pinned(Some(Pin::Centre))
    }

    /// Snap-back (Part 4, "The lock's construction, defined"): the slice undone, the pin where it is on screen. On the
    /// latent map with the pin off the centre, `z₀` re-solved for the basis so the pinned pixel's `Φ` is `z_locked`
    /// ([`hold_plane`]); with the pin at the centre, and on a kernel map, whose hidden coordinates are `z₀`'s and whose
    /// window the lock did not move, `z₀ ← z_locked` by assignment. A cut labelled `SnapBack`.
    pub fn snap_back(a: &View) -> Result<Self, PathError> {
        if let Map::Blend(_) = a.map {
            return Err(blend_refused());
        }
        if !a.sim.lock.locked {
            return Err(LockError::NotLocked.into());
        }
        let anchor = a.sim.lock.z_locked;
        let (z0, pin) = match (a.window(), a.pin) {
            (ViewWindow::Plane(plane), Some(Pin::At { address, .. })) => {
                let point = PinPoint::Latent(anchor);
                (
                    hold_plane(plane, address, &anchor).0,
                    Some(Pin::At { address, point }),
                )
            }
            (_, pin) => (anchor, pin),
        };
        let e = family::edit(SimField::Z0(z0));
        Ok(Self::of(a, cut(CutLabel::SnapBack), vec![e]).pinned(pin))
    }

    /// Unlock: the lock group cleared, `(z₀, q₁, q₂)` kept, the pin gone; a cut labelled `Unlock`.
    pub fn unlock(a: &View) -> Result<Self, PathError> {
        if let Map::Blend(_) = a.map {
            return Err(blend_refused());
        }
        let e = lock::unlock(&a.sim)?;
        // The pivot record stays: the tilt keeps turning about the released pin, and the next lock inherits its offsets.
        Ok(Self::of(a, cut(CutLabel::Unlock), vec![e]).pinned(None))
    }

    /// A cut from `a` to the view `b` labelled `label`: no interior, `B` stored.
    pub fn cut(a: &View, b: View, label: CutLabel) -> Self {
        Segment {
            a: a.clone(),
            b,
            family: Family::Cut { label },
            edits: Vec::new(),
            timing: Timing::default(),
            align: None,
        }
    }

    /// The basis `change` of the latent view `a` set whole, about its pin: a cut labelled `Rebase`. `change` is the
    /// basis alone or the slice frame carrying the basis it gives; where `a` is pinned off the centre, `z₀` is
    /// re-solved for the new basis ([`hold_plane`]) so the pinned pixel keeps the point it had, and is the command's
    /// first edit where it moved. Any other edit is refused ([`PathError::Refused`]).
    pub fn rebase(a: &View, change: SetField) -> Result<Self, PathError> {
        a.plane()?;
        let Edit::Sim(field) = &change.edit else {
            return Err(PathError::Refused(NOT_A_BASIS));
        };
        let (basis, frame) = match field {
            SimField::Basis { q1, q2 } => ((*q1, *q2), None),
            SimField::SliceFrame {
                frame,
                basis: Some(basis),
            } => (*basis, Some(*frame)),
            _ => return Err(PathError::Refused(NOT_A_BASIS)),
        };
        crate::nav::finite(&basis.0)?;
        crate::nav::finite(&basis.1)?;
        let plane = a.plane()?;
        let unchanged = |x: &Latent, y: &Latent| x.map(f64::to_bits) == y.map(f64::to_bits);
        // A basis that is the plane's own turns nothing: don't re-solve `z₀`, which would move it by rounding.
        let turned = match unchanged(&basis.0, &plane.q1) && unchanged(&basis.1, &plane.q2) {
            true => vec![change.clone()],
            false => about_pin(
                a,
                family::edit(SimField::Basis {
                    q1: basis.0,
                    q2: basis.1,
                }),
            ),
        };
        let moved = |e: &SetField| match &e.edit {
            Edit::Sim(SimField::Z0(z0)) => z0.map(f64::to_bits) != a.sim.plane.z0.map(f64::to_bits),
            _ => true,
        };
        let mut edits: Vec<SetField> = turned.into_iter().skip(1).filter(moved).collect();
        edits.push(change);
        let mut b = View {
            sim: apply(&a.sim, &edits_without_frame(&edits)),
            ..a.clone()
        };
        if let Some(frame) = frame {
            b.sim.slice.frame = frame;
        }
        Ok(Segment {
            a: a.clone(),
            b,
            family: cut(CutLabel::Rebase),
            edits,
            timing: Timing::default(),
            align: None,
        })
    }

    /// The chart switch to `b` (the chart-space model's § 3, "a jump"): a cut labelled `ChartSwitch`, or
    /// `JumpUnderLock` where `A` is locked, its non-conformance with R-849 stated until stage 2's sliding anchor.
    pub fn chart_switch(a: &View, b: View) -> Self {
        let label = match a.sim.lock.locked {
            true => CutLabel::JumpUnderLock,
            false => CutLabel::ChartSwitch,
        };
        Self::cut(a, b, label)
    }

    /// Save view as chart of a latent view (R-475 S1 to S3): the oblique chart `(z₀, q₁, q₂)`, the stored vectors
    /// exactly, by the kernel's `Saved::latent`; the same pixels, another map.
    pub fn save_view(a: &View) -> Result<Self, PathError> {
        let plane = a.plane()?;
        let saved = Saved::latent(&LatentChart {
            z0: plane.z0,
            q1: plane.q1,
            q2: plane.q2,
        });
        Ok(Self::committed(a, saved))
    }

    /// Save view as chart of a curved view of `parent` (R-475 L5; R-513): the kernel's `Saved::curved` under `tilt`
    /// about `centre`, the targets' spans `span`; refused where the kernel refuses the parent.
    pub fn save_curved<C>(
        a: &View,
        parent: &C,
        tilt: TiltSpec,
        centre: [f64; 2],
        span: [f64; 2],
    ) -> Result<Self, PathError>
    where
        C: Chart + ParentParams,
    {
        if a.map != Map::Kernel(KernelMap::of(parent)?) {
            return Err(PathError::WrongMap);
        }
        let saved = Saved::curved(parent, tilt, centre, span)
            .ok_or(PathError::Refused("the kernel refuses this parent"))?;
        Ok(Self::committed(a, saved))
    }

    /// Save view as chart of the curved view `a` of `parent` (R-475 S2, L5): its parent, its slice centre and its own tilt
    /// (the angles, map, targets and spans), read from the view. The slice centre `s` is the point the view's tilt turns
    /// about, the window's centre, or the pivot record's point where its pixel is placed there with no hidden offset;
    /// the saved chart places the pixel at window point `u` at `s + R·(u − s)`, the view's own placement, so reopened at
    /// zero tilt it decodes the view bit for bit. A view pivoted elsewhere (a pivot record with an offset) is the
    /// offset is untilted first ([`Segment::untilt`]).
    pub fn save_view_curved<C>(a: &View, parent: &C) -> Result<Self, PathError>
    where
        C: Chart + ParentParams,
    {
        if a.map != Map::Kernel(KernelMap::of(parent)?) {
            return Err(PathError::WrongMap);
        }
        let tilt = a.tilt.unwrap_or_else(untilted);
        let (at, point, d0) = a.placement()?.pivot();
        let about_own_point = at.map(f64::to_bits) == point.map(f64::to_bits);
        if !about_own_point || d0.iter().any(|d| *d != 0.0) {
            return Err(PathError::NotBuilt(
                "Save view as chart of a view pivoted off its own point: untilt it first",
            ));
        }
        Self::save_curved(a, parent, tilt.spec(), at, tilt.span)
    }

    /// The tilt `spec` of the curved view `a` of `chart`, or on a saved curved chart whose parent is `chart` its new tilt
    /// `R′` (R-473 T2, R-474, R-513): the view's tilt set to `spec` at the targets' slider spans, R-920's, read from the
    /// chart ([`SliderSpan`]), never from the view. A curved tilt family from the view's own tilt where only the angles
    /// change; otherwise a cut labelled `TiltReplaces`. The tilt turns about the view's pivot ([`View::pivoted`]). A
    /// non-finite angle is refused ([`NavError::NonFinite`]).
    pub fn curved_tilt<C>(a: &View, chart: &C, spec: &TiltSpec) -> Result<Self, PathError>
    where
        C: SliderSpan,
    {
        crate::nav::finite(&[spec.tau1, spec.tau2])?;
        let index = KernelMap::of(chart)?;
        let named = match &a.map {
            Map::Kernel(k) => *k == index,
            Map::Saved(saved) => matches!(**saved, Saved::Curved(c) if c.parent == index.registry),
            Map::Latent | Map::Blend(_) => false,
        };
        if !named {
            return Err(PathError::WrongMap);
        }
        let span = |k: u32| {
            chart
                .slider_span(k)
                .ok_or(PathError::Refused(TARGET_REFUSED))
        };
        let to = CurvedTilt::of(spec, [span(spec.x)?, span(spec.y)?]);
        let from = a.tilt.unwrap_or(to.at([0.0, 0.0]));
        let family = match from.same_axes(&to) {
            true => Family::CurvedTilt {
                from: [from.tau1, from.tau2],
                to: [to.tau1, to.tau2],
                tilt: to,
            },
            false => cut(CutLabel::TiltReplaces),
        };
        let mut seg = Self::of(a, family, Vec::new());
        seg.b.tilt = Some(to);
        Ok(seg)
    }

    /// R-474's tilt of the latent view `a` (Tip as sheet or Lean each axis, one target or two, chart_decoder_contract
    /// Part 4, "Tilt"; R-474): from `tilt`'s frame and angles at `A` to `spec`'s angles and the rotation `gamma`
    /// (degrees), about the pin. An R-474 tilt family where the basis at `tilt.from` is `A`'s to rounding, so the
    /// interior starts at `A`; otherwise a cut labelled `TiltReplaces`, the direct operation's jump.
    pub fn latent_tilt(
        a: &View,
        tilt: &LatentTilt,
        spec: &TiltSpec,
        gamma: f64,
    ) -> Result<Self, PathError> {
        let plane = a.plane()?;
        let lean = spec.map == TiltMap::Lean;
        let to = [spec.tau1, spec.tau2, gamma];
        let end = about_pin(a, tilt.basis(to, lean, spec.x, spec.y)?);
        let starts = match tilt.basis(tilt.from, lean, spec.x, spec.y).map(|e| e.edit) {
            Ok(Edit::Sim(SimField::Basis { q1, q2 })) => {
                rounding_equal(&q1, &plane.q1) && rounding_equal(&q2, &plane.q2)
            }
            _ => false,
        };
        let family = match starts {
            true => Family::R474Tilt {
                a: tilt.a,
                b: tilt.b,
                scale: tilt.scale,
                from: tilt.from,
                to,
                lean,
                x: spec.x,
                y: spec.y,
            },
            false => cut(CutLabel::TiltReplaces),
        };
        Ok(Self::of(a, family, end))
    }

    /// The edit `requested` cut short by the stop at `lambda` (REQ-CHART-060): `B` the stop's view
    /// ([`stopped_view`]), its edits those of the numbers that moved, a family [`Family::Stopped`].
    /// At `λ = 0`, a refusal, `B` is `A` whole, with no edits: the lock group and the pin a refused lock asked for are
    /// not numbers the line carries.
    fn stopped(requested: &Segment, lambda: f64) -> Self {
        let a = &requested.a;
        let b = match lambda == 0.0 {
            true => a.clone(),
            false => stopped_view(a, &requested.b, &requested.family, lambda),
        };
        Segment {
            a: a.clone(),
            edits: number_edits(a, &b),
            b,
            family: Family::Stopped {
                requested: Box::new(requested.family.clone()),
                lambda,
            },
            timing: requested.timing.clone(),
            align: None,
        }
    }

    /// The commit of `a` as the saved chart `saved`.
    fn committed(a: &View, saved: Saved) -> Self {
        Segment {
            a: a.clone(),
            b: View {
                map: Map::Saved(Box::new(saved)),
                sim: a.sim.clone(),
                pin: a.pin,
                tilt: None,
                pivot: a.pivot,
                anchor: a.anchor,
            },
            family: Family::Commit,
            edits: Vec::new(),
            timing: Timing::default(),
            align: None,
        }
    }

    /// The segment a record names, rebuilt from its `A` and its family; its `B` must be the record's, bit for bit, where
    /// the family reaches one, and is the record's where it is a cut or a commit.
    fn rebuilt(a: &View, b: &View, family: &Family) -> Result<Self, PathError> {
        let reached = Self::reach(a, family)?;
        match reached {
            Some(seg) if seg.b.bytes() == b.bytes() && &seg.family == family => Ok(seg),
            Some(_) => Err(PathError::Rebuilt),
            None => Ok(Segment {
                a: a.clone(),
                b: b.clone(),
                family: family.clone(),
                edits: Vec::new(),
                timing: Timing::default(),
                align: None,
            }),
        }
    }

    /// The segment `family` reaches from `a`, where it reaches one; `None` for a cut or a commit, whose `B` is stored.
    fn reach(a: &View, family: &Family) -> Result<Option<Self>, PathError> {
        Ok(match family {
            Family::Pan { ds, dt } => Some(Self::pan(a, *ds, *dt)?),
            Family::Zoom { octaves } => Some(Self::zoom(a, *octaves)?),
            Family::ZoomFactor { k } => Some(Self::zoom_factor(a, *k)?),
            Family::Turn { radians } => Some(Self::turn(a, *radians)?),
            Family::Slice { d, t } => Some(Self::slice(a, d, *t)?),
            Family::Control { k, from, to } => {
                (a.sim.plane.z0.get(*k).map(|x| x.to_bits()) == Some(from.to_bits()))
                    .then_some(())
                    .ok_or(PathError::Rebuilt)?;
                Some(Self::control(a, *k, *to)?)
            }
            Family::RawTilt { committed, form } => {
                if !starts_at(committed, a.plane()?, form) {
                    return Err(PathError::Rebuilt);
                }
                let edits = about_pin(a, raw_tilt_at(committed, a.plane()?, form, 1.0)?);
                Some(Self::of(a, family.clone(), edits))
            }
            Family::CurvedTilt { from, to, tilt } => {
                let start = a.tilt.unwrap_or(tilt.at([0.0, 0.0]));
                let starts = start.same_axes(tilt)
                    && [start.tau1, start.tau2].map(f64::to_bits) == from.map(f64::to_bits);
                if !starts {
                    return Err(PathError::Rebuilt);
                }
                let mut seg = Self::of(a, family.clone(), Vec::new());
                seg.b.tilt = Some(tilt.at(*to));
                Some(seg)
            }
            Family::R474Tilt {
                a: ax,
                b: bx,
                scale,
                from,
                to,
                lean,
                x,
                y,
            } => {
                let tilt = LatentTilt {
                    a: *ax,
                    b: *bx,
                    scale: *scale,
                    from: *from,
                };
                let spec = TiltSpec {
                    tau1: to[0],
                    tau2: to[1],
                    map: match lean {
                        true => TiltMap::Lean,
                        false => TiltMap::Sheet,
                    },
                    x: *x,
                    y: *y,
                };
                Some(Self::latent_tilt(a, &tilt, &spec, to[2])?)
            }
            // A refusal is `A` whatever was asked; a cut the stop cut short has no family to rebuild its line's end
            // from, so its `B` is stored, as the cut's own is.
            Family::Stopped { requested, lambda } => match Self::reach(a, requested)? {
                Some(asked) => Some(Self::stopped(&asked, *lambda)),
                None if *lambda == 0.0 => Some(Segment {
                    a: a.clone(),
                    b: a.clone(),
                    family: family.clone(),
                    edits: Vec::new(),
                    timing: Timing::default(),
                    align: None,
                }),
                None => None,
            },
            _ => None,
        })
    }
}

/// The pivot record of a lock at the address `(s, t)` of `a`: on a tilted curved view, the pin's screen position and
/// the pinned state as the view places it there, its chart point and hidden offsets; `None` on any other view, whose
/// bytes stay the untilted view's. The placement is the view's own, so a view whose tilt already turns about a kept
/// record (a released lock's) places the new pin through that record, and the new record's offsets start from it.
fn pivot_at(a: &View, (s, t): (f64, f64)) -> Result<Option<Pivot>, PathError> {
    match a.tilt {
        Some(tilt) if !tilt.spec().untilted() => {}
        _ => return Ok(None),
    }
    let [u, v] = a.sim.chart.window.at(s, t);
    let Placed { point, offsets } = a.placement()?.place(u, v);
    Ok(Some(Pivot {
        address: [s, t],
        assumed: false,
        point,
        d0: offsets,
    }))
}

/// A cut labelled `label`.
fn cut(label: CutLabel) -> Family {
    Family::Cut { label }
}

/// The pin after a pan by `(ds, dt)`: it moves with the content, so it stays on the pixel it marked. The plan is unclear
/// here (no pan under a lock is specified); chose to move it, because the pin marks a state on screen and a pan moves
/// every state by `(−ds, −dt)` of the window.
fn panned(a: &View, ds: f64, dt: f64) -> Option<Pin> {
    a.pin.map(|p| match p {
        Pin::At {
            address: [s, t],
            point,
        } => Pin::At {
            address: [s - ds, t - dt],
            point,
        },
        Pin::Centre => Pin::At {
            address: [0.5 - ds, 0.5 - dt],
            point: match a.window() {
                ViewWindow::Plane(plane) => PinPoint::Latent(point(plane, 0.5, 0.5)),
                ViewWindow::Chart(window) => PinPoint::Chart(window.centre),
            },
        },
    })
}

/// The pan of `a` by `(ds, dt)`, by the window shape (one evaluator per shape): the plane's `z₀` ([`family::pan`]) or a
/// kernel map's window centre ([`family::pan_window`]); a saved chart's view is not edited ([`saved_refused`]).
fn pan_edit(a: &View, ds: f64, dt: f64) -> Result<SetField, PathError> {
    if a.tilt.is_some_and(|t| !t.spec().untilted()) {
        return Err(PathError::NotBuilt(
            "a pan of a tilted curved view: its tilt turns about the window's centre, so the pan would change the slice",
        ));
    }
    match (&a.map, a.window()) {
        (map @ Map::Saved(_), _) if !saved_curved(map) => Err(saved_refused()),
        (Map::Blend(_), _) => Err(blend_refused()),
        (_, ViewWindow::Plane(plane)) => Ok(family::pan(plane, ds, dt)?),
        (_, ViewWindow::Chart(window)) => Ok(family::edit(SimField::Window(family::pan_window(
            window, ds, dt,
        )?))),
    }
}

/// R-474's tilt of a latent view (chart_decoder_contract Part 4, "Tilt"; R-457 E1; R-474 K1): the frame `(e_a, e_b)` at
/// the scale `σ`, and `(τ₁, τ₂, γ)` at `A`, in degrees. The basis at an angle is ``latent_basis``'s:
/// `û₁ = R e_a`, `û₂ = R e_b` on the axes and the targets, turned by `γ` and scaled by `σ`.
///
/// The plan is unclear here; chose to read `A`'s frame and angles from the caller (the gui's reading of its basis,
/// `View::framed`), as the raw tilt reads its committed plane, and to check them: the family starts at `A` only where
/// the basis at `from` is `A`'s to rounding ([`rounding_equal`]), and is a cut labelled `TiltReplaces` otherwise.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LatentTilt {
    /// The frame's horizontal axis `a`.
    pub a: u32,
    /// The frame's vertical axis `b`.
    pub b: u32,
    /// The scale `σ`.
    pub scale: f64,
    /// `(τ₁, τ₂, γ)` at `A`, degrees.
    pub from: [f64; 3],
}

impl LatentTilt {
    /// The basis edit at `[τ₁, τ₂, γ]` (degrees) under the map `lean` (Lean each axis where true) toward `x` and `y`.
    fn basis(
        &self,
        [tau1, tau2, gamma]: [f64; 3],
        lean: bool,
        x: u32,
        y: u32,
    ) -> Result<SetField, PathError> {
        crate::nav::finite(&[tau1, tau2, gamma, self.scale])?;
        let frame = LatentFrame {
            a: self.a,
            b: self.b,
            scale: self.scale,
            gamma: gamma.to_radians(),
        };
        let spec = TiltSpec {
            tau1,
            tau2,
            map: match lean {
                true => TiltMap::Lean,
                false => TiltMap::Sheet,
            },
            x,
            y,
        };
        let (q1, q2) = latent_basis(&frame, &spec).ok_or(PathError::Refused(
            "a target that is not one of the frame's hidden dimensions",
        ))?;
        Ok(family::edit(SimField::Basis { q1, q2 }))
    }
}

/// `B` of an edit of `family` the stop cut short at `lambda` of the line from `a` to `requested`: the line's point, its
/// other fields `requested`'s, and the pin by the family's own pin rule at the part taken. A pan moves the pin with the
/// content by `λ` of its step ([`panned`]), so the pin still marks the state it was set on. Every other family
/// re-reads it at its address: a slice and a slider's move by their own rule, and a zoom or a tilt, which hold the
/// pinned pixel's point at both ends of the line, give it back to rounding. The plan is unclear here (no stop under a
/// lock is specified); chose each family's pin rule because the pin marks a state, not a pixel.
fn stopped_view(a: &View, requested: &View, family: &Family, lambda: f64) -> View {
    let mut b = Numbers::of(a)
        .along(Numbers::of(requested), lambda)
        .into(requested);
    b.pin = match family {
        Family::Pan { ds, dt } => panned(a, lambda * ds, lambda * dt),
        _ => {
            b.pin = a.pin;
            reread(&b)
        }
    };
    b
}

/// The edits taking `a` to `b` on the fields the stop moves: `z₀`, the basis and the window, each where its bits differ.
fn number_edits(a: &View, b: &View) -> Vec<SetField> {
    let bits = |x: &[f64]| x.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let (pa, pb) = (&a.sim.plane, &b.sim.plane);
    let (wa, wb) = (&a.sim.chart.window, &b.sim.chart.window);
    let mut edits = Vec::new();
    if bits(&pa.z0) != bits(&pb.z0) {
        edits.push(family::edit(SimField::Z0(pb.z0)));
    }
    if bits(&pa.q1) != bits(&pb.q1) || bits(&pa.q2) != bits(&pb.q2) {
        edits.push(family::edit(SimField::Basis {
            q1: pb.q1,
            q2: pb.q2,
        }));
    }
    if bits(&[wa.centre, wa.half].concat()) != bits(&[wb.centre, wb.half].concat()) {
        edits.push(family::edit(SimField::Window(*wb)));
    }
    edits
}

/// The edits of a basis `change` to `a`'s plane about its pin: the change alone where the pin is the centre or there is
/// none (the centre pixel is `z₀` whatever the basis), else the change and `z₀` re-solved so the pinned pixel keeps the
/// point it had in `a` ([`hold_plane`]).
fn about_pin(a: &View, change: SetField) -> Vec<SetField> {
    let Some(Pin::At {
        address: st,
        point: held,
    }) = a.pin
    else {
        return vec![change];
    };
    let held = match held {
        PinPoint::Latent(z) => z,
        PinPoint::Chart(_) => point(&a.sim.plane, st[0], st[1]),
    };
    let plane = apply(&a.sim, std::slice::from_ref(&change)).plane;
    let (z0, _) = hold_plane(&plane, st, &held);
    vec![change, family::edit(SimField::Z0(z0))]
}

/// The zoom of `a` by the factor `k`, about its pin: by the window shape (one evaluator per shape), the plane's basis
/// ([`family::zoom_by`]) or a kernel map's window ([`family::zoom_window_by`]), the centre re-solved where the pin is
/// off it.
fn zoomed(a: &View, k: f64) -> Result<Vec<SetField>, PathError> {
    match (&a.map, a.window()) {
        (map @ Map::Saved(_), _) if !saved_curved(map) => Err(saved_refused()),
        (Map::Blend(_), _) => Err(blend_refused()),
        (_, ViewWindow::Plane(plane)) => Ok(about_pin(a, family::zoom_by(plane, k)?)),
        (_, ViewWindow::Chart(window)) => {
            let mut zoomed = family::zoom_window_by(window, k)?;
            if let Some(Pin::At { address, point }) = a.pin {
                let held = match point {
                    PinPoint::Chart(uv) => uv,
                    PinPoint::Latent(_) => window.at(address[0], address[1]),
                };
                zoomed.centre = hold_window(&zoomed, address, &held).0;
            }
            Ok(vec![family::edit(SimField::Window(zoomed))])
        }
    }
}

/// Whether the raw tilt of `form` from `committed` starts at the plane `a`: its tilt at `from` is `a`'s basis to
/// rounding. Where it is not, raw tilts replace rather than compose and the direct operation jumps: a cut.
fn starts_at(committed: &Plane, a: &Plane, form: &TiltForm) -> bool {
    match raw_tilt_at(committed, a, form, 0.0).map(|e| e.edit) {
        Ok(Edit::Sim(SimField::Basis { q1, q2 })) => {
            rounding_equal(&q1, &a.q1) && rounding_equal(&q2, &a.q2)
        }
        _ => false,
    }
}

/// The raw tilt of `form` at path parameter `s`: `τ = from + s·(to − from)`, through `Constructor::tilt` or
/// `Constructor::tilt_pair` from `committed`, at the lengths `current` has. At `s = 1` the angle is `to` itself.
fn raw_tilt_at(
    committed: &Plane,
    current: &Plane,
    form: &TiltForm,
    s: f64,
) -> Result<SetField, PathError> {
    let constructor = Constructor::new(committed.clone());
    let lerp = |from: f64, to: f64| match s {
        0.0 => from,
        1.0 => to,
        s => from + s * (to - from),
    };
    Ok(match form {
        TiltForm::Single {
            which,
            from,
            to,
            target,
        } => constructor.tilt(current, *which, lerp(*from, *to), target)?,
        TiltForm::Pair { from, to, targets } => constructor.tilt_pair(
            current,
            (lerp(from[0], to[0]), &targets[0]),
            (lerp(from[1], to[1]), &targets[1]),
        )?,
    })
}

// ── The path ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// A chain of segments, each join bit for bit (Theorem 4): the shared view is one frame, the end of one segment and
/// the start of the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Path(Vec<Segment>);

impl Path {
    /// The path of `segments`; [`PathError::Join`] where one's `B` is not the next one's `A` bit for bit, or there is
    /// none.
    pub fn new(segments: Vec<Segment>) -> Result<Self, PathError> {
        let joined = segments
            .windows(2)
            .all(|w| w[0].b.bytes() == w[1].a.bytes());
        match joined && !segments.is_empty() {
            true => Ok(Path(segments)),
            false => Err(PathError::Join),
        }
    }

    /// The segments.
    pub fn segments(&self) -> &[Segment] {
        &self.0
    }

    /// The frame shown at playback fraction `u` of segment `k`, under that segment's own timing. A frame is addressed
    /// by its segment and its place in it, as export contract Part 3's frame grid does, never by one fraction of the
    /// whole path: `k/n` is not exact in f64 for most `n`, and keyframe `k`'s frame would then come from segment
    /// `k − 1`'s arithmetic. Keyframe `k < n` is `(k, 0)`, the last keyframe `(n − 1, 1)`.
    pub fn at(&self, k: usize, u: f64) -> Result<View, PathError> {
        self.0.get(k).ok_or(PathError::Parameter)?.at(u)
    }

    /// Keyframe `k`'s own frame, the stored view: segment `k`'s `A`, or for `k = n` the last segment's `B`.
    pub fn keyframe(&self, k: usize) -> Result<View, PathError> {
        let n = self.0.len();
        match k.cmp(&n) {
            std::cmp::Ordering::Less => self.at(k, 0.0),
            std::cmp::Ordering::Equal => self.at(n - 1, 1.0),
            std::cmp::Ordering::Greater => Err(PathError::Parameter),
        }
    }
}
