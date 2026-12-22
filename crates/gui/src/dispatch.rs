//! The dispatch classes (TASK-M2-64; R-894, R-919 F1 (a)): the gui's navigation routes, the keys, the panel's rows and
//! sliders, the compass's step and its drag, as thin input adapters. Each route reads its input, a drag's travel, a
//! wheel's notches, a key's step, a slider's value, into one [`Class`], and [`send`] hands it to the engine's leaf for
//! that operation (`engine::path::leaf`), which holds the formula and the stop in the edit path (REQ-CHART-060). The
//! edits a route records are the leaf's, bit for bit; no formula is left here.
//!
//! | Route | Class | Leaf |
//! |---|---|---|
//! | A drag on the figure, the arrows on it, the centre `u`, `v` rows | [`Class::Pan`] | `leaf::pan` |
//! | The wheel, + / −, the zoom row | [`Class::Zoom`] | `leaf::zoom` |
//! | A Slice centre slider, its arrows | [`Class::Control`] | `leaf::control` |
//! | Tilt's sliders, their arrows, the compass's tilt step and drag | [`Class::Tilt`] | `leaf::tilt`, the view's map |
//! | K, lock here | [`Class::Lock`] | `leaf::lock`, with the centre-on-pin setting (off by default) |
//! | The lock badge's centre on pin | [`Class::CentreOnPin`] | `leaf::centre_on_pin` |
//! | Unlock | [`unlock`] | `leaf::unlock` |
//! | A basis set whole: a preset, a reset, Home, a typed or steered basis, a compass drag's frame | [`rebase`] | `leaf::rebase`, which turns it about the pin |
//!
//! **Not merged: the compass's slice**, `z₀ + a·n` along the drawn normal. CI measured it 1.6·10⁻³ from the slice
//! leaf's `z₀ + a·off_plane(n)` on a tilted plane, so the drawn normal is not normal to the plane in 8D there: a
//! difference that is not rounding, brought back to the owner (`gui/tests/chart_path_consolidate.rs`,
//! `path_slice_not_merged`), not patched around.
//!
//! **What stays in the gui.** Reading the basis into the panel's frame and angles (`manifold_view::View::framed`), and
//! reading the pin's address from the snapshot, `z_locked`'s chart point (`manifold_view::chart_coords`), so undo and
//! redo carry it with the lock. The pivot itself is the engine's: the leaves for pan, zoom, control and tilt are given
//! the plane alone and return the basis or `z₀` they set; `manifold_view::Out::sends` hands each basis edit to
//! [`rebase`] with the pin's address, and `z₀` is re-solved there, nowhere else.
//!
//! **The pin centre on pin reads.** The engine's leaf moves `z₀` to the pin's held point (`engine::path::Pin`). Hand it
//! the pin the lock's own leaf returned while the snapshot's plane and lock are still the ones that leaf made
//! ([`Pinned`]), and otherwise the engine's pin at the address read from the snapshot (`Pin::at`), because the history
//! restores `SimConfig` alone, so a pin held outside it would go stale on undo, and the leaf's own pin makes lock then
//! centre on pin the setting's one command bit for bit.

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{
    Chart, Collision, Horizon, Integrator, KernelVariant, Latent, Links, Lock, Plane, Quality,
    SimConfig, Slice, SliceFrame, Window, Z_Q3,
};
use engine::path::leaf::Leaf;
use engine::path::leaf::{self, Affine, CentreOnPin, OnLatent, Scale};
use engine::path::{stop, LatentTilt, Map, Pin, Segment, TiltSpec, View as PathView};

use crate::explore::manifold_view::tilt::Angles;
use crate::explore::manifold_view::{chart_coords, View};

/// What a navigation route asks for, read from its input.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    /// A pan by `(ds, dt)` of the view's `[0,1]²` addresses: the pixel at `(½ + ds, ½ + dt)` becomes the centre.
    Pan {
        /// Along `q₁`.
        ds: f64,
        /// Along `q₂`.
        dt: f64,
    },
    /// A zoom: by octaves, positive narrowing the window (the wheel, + / −), or by a ratio of scales `σ′/σ` (the zoom
    /// row), each the zoom's one arithmetic, `q` times one factor.
    Zoom {
        /// How much.
        scale: Scale,
    },
    /// A Slice centre slider's move of the control `k` to `value`.
    Control {
        /// The control.
        k: usize,
        /// Its new value.
        value: f64,
    },
    /// The tilt of the view `from`, read in its frame, to the angles `to` (degrees), each into its own target, under the
    /// view's map: one edit of the slice frame, its angles `to` as set, carrying the basis the leaf gives, so the
    /// angles and the basis are undone together.
    Tilt {
        /// The view as read, its frame and its angles.
        from: View,
        /// The angles asked for.
        to: Angles,
    },
    /// The lock at the figure's point `(s, t)`: the view not moved, or, with the centre-on-pin setting on, the lock and
    /// centre on pin in one command (render_gui_spec §G4).
    Lock {
        /// The point.
        at: (f64, f64),
        /// The centre-on-pin setting, a preference.
        setting: CentreOnPin,
    },
    /// The lock badge's centre on pin: the pin brought to the window's centre, on the plane locked at `z_locked`.
    CentreOnPin {
        /// The anchor.
        z_locked: Latent,
        /// The pin, where the gui holds the lock leaf's own ([`Pinned::pin`]); else the engine's at the anchor's chart
        /// point.
        pin: Option<Pin>,
    },
}

/// The pin a lock's leaf returned, with the plane and the lock that leaf made: still the pin while the snapshot's are
/// these, bit for bit.
#[derive(Clone, Debug, PartialEq)]
pub struct Pinned {
    /// The plane the leaf made.
    pub plane: Plane,
    /// The lock the leaf made.
    pub lock: Lock,
    /// The leaf's pin.
    pub pin: Pin,
}

impl Pinned {
    /// The pin a lock's `leaf` returned, with its plane and lock.
    pub fn of(leaf: &Leaf) -> Option<Self> {
        let b = leaf.b();
        b.pin.map(|pin| Pinned {
            plane: b.sim.plane.clone(),
            lock: b.sim.lock.clone(),
            pin,
        })
    }

    /// The pin, where `sim`'s plane and lock are the ones the leaf made.
    pub fn on(this: Option<&Self>, sim: &SimConfig) -> Option<Pin> {
        this.filter(|p| p.plane == sim.plane && p.lock == sim.lock)
            .map(|p| p.pin)
    }
}

/// The affine view of `plane` the leaves edit. The plan is unclear here; chose to build it from the plane alone, its
/// other groups the defaults, because the affine leaves read the plane alone and edit only `z₀`, the basis and the lock
/// group, which they set whole, and the routes that hold only a plane (a drag's start, the measure's scripted pan) keep
/// their inputs.
fn affine(plane: &Plane) -> PathView {
    PathView::latent(SimConfig {
        chart: Chart {
            window: Window::SQUARE,
            id: Default::default(),
            mapping: Default::default(),
            lz_star: None,
        },
        plane: plane.clone(),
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
        horizon: Horizon::at(1.0),
        collision: Collision::default(),
        escape: Default::default(),
        quality: Quality::default(),
    })
}

/// The chart `(z₀, q₁, q₂)` the view of `plane` saves as, read from the engine's Save view as chart: the oblique chart's
/// words, after its kind's. `None` where the engine refuses it.
pub fn save_view(plane: &Plane) -> Option<Plane> {
    let saved = Segment::save_view(&affine(plane)).ok()?;
    let Map::Saved(chart) = &saved.b().map else {
        return None;
    };
    let words = chart.to_words();
    let vector = |i: usize| -> Option<Latent> { words.get(1 + 8 * i..9 + 8 * i)?.try_into().ok() };
    Some(Plane {
        z0: vector(0)?,
        q1: vector(1)?,
        q2: vector(2)?,
    })
}

/// The edits `class` records on `plane`: its leaf's, one command, through the stop. None where the leaf refuses it (an
/// input that is not finite, a target off the frame's hidden dimensions, centre on pin with no pin to read).
pub fn send(plane: &Plane, class: Class) -> Vec<SetField> {
    let edits = leaf(plane, class).map_or_else(Vec::new, |l| l.edits().to_vec());
    match class {
        Class::Tilt { from, to } => edits
            .into_iter()
            .map(|e| with_angles(e, &from, &to))
            .collect(),
        _ => edits,
    }
}

/// A tilt leaf's edit of the basis as the edit of the slice frame `from`'s, its angles `to` as set, carrying that basis:
/// one history entry. Any other edit as it is.
fn with_angles(edit: SetField, from: &View, to: &Angles) -> SetField {
    match edit.edit {
        Edit::Sim(SimField::Basis { q1, q2 }) => SetField {
            edit: Edit::Sim(SimField::SliceFrame {
                frame: SliceFrame {
                    tau1: to.tau1,
                    tau2: to.tau2,
                    ..from.frame()
                },
                basis: Some((q1, q2)),
            }),
            no_history: edit.no_history,
        },
        _ => edit,
    }
}

/// The leaf `class` sends on `plane`, through the stop; none where it refuses the input.
pub fn leaf(plane: &Plane, class: Class) -> Option<Leaf> {
    let mut view = affine(plane);
    let gate = stop::affine();
    let leaf = match class {
        Class::Pan { ds, dt } => leaf::pan(&view, ds, dt, &gate),
        Class::Zoom { scale } => leaf::zoom(&view, scale, &gate),
        Class::Control { k, value } => leaf::control(&view, k, value, &gate),
        Class::Tilt { from, to } => {
            let index = |i: usize| u32::try_from(i).unwrap_or(u32::MAX);
            let at = Angles::of(&from);
            let on = OnLatent {
                from: LatentTilt {
                    a: index(from.a),
                    b: index(from.b),
                    scale: from.scale,
                    from: [at.tau1, at.tau2, at.gamma],
                },
                gamma: to.gamma,
            };
            let spec = TiltSpec {
                tau1: to.tau1,
                tau2: to.tau2,
                map: from.map,
                x: index(from.x),
                y: index(from.y),
            };
            leaf::tilt(&view, &on, &spec, &gate)
        }
        Class::Lock { at, setting } => leaf::lock(&view, &Affine, at, setting, &gate),
        Class::CentreOnPin { z_locked, pin } => {
            view.sim.lock = Lock {
                locked: true,
                z_locked,
            };
            view.pin = pin.or_else(|| {
                let (s, t) = chart_coords(plane, &z_locked)?;
                Some(Pin::at(&view, s, t))
            });
            leaf::centre_on_pin(&view, &Affine, &gate)
        }
    };
    leaf.ok()
}

/// Unlock on `sim`: the engine's unlock leaf, its lock-group edit alone; none while `sim` is free.
pub fn unlock(sim: &SimConfig) -> Vec<SetField> {
    let mut view = affine(&sim.plane);
    view.sim.lock = sim.lock.clone();
    leaf::unlock(&view, &stop::affine()).map_or_else(|_| Vec::new(), |l| l.edits().to_vec())
}

/// The command `edit` records on `plane`, turned about the chart point `pivot` where it sets the basis: the engine's
/// rebase, `z₀` re-solved so the pinned pixel keeps its point, ahead of the edit. Any other edit, or one the rebase
/// refuses, as it is.
pub fn rebase(plane: &Plane, pivot: Option<(f64, f64)>, edit: SetField) -> Vec<SetField> {
    let mut view = affine(plane);
    view.pin = pivot.map(|(s, t)| Pin::at(&view, s, t));
    match leaf::rebase(&view, edit.clone(), &stop::affine()) {
        Ok(leaf) if leaf.stopped().is_none() => leaf.edits().to_vec(),
        _ => vec![edit],
    }
}

/// The one edit `class` records on `plane`, for a route that sends one: the leaf's, or, where the leaf refuses it, the
/// value unchanged (the stop's refusal: "the value unchanged"), with no history entry of its own.
pub fn one(plane: &Plane, class: Class) -> SetField {
    send(plane, class).into_iter().next().unwrap_or_else(|| {
        let field = match class {
            Class::Zoom { .. } | Class::Tilt { .. } => SimField::Basis {
                q1: plane.q1,
                q2: plane.q2,
            },
            _ => SimField::Z0(plane.z0),
        };
        SetField {
            edit: Edit::Sim(field),
            no_history: true,
        }
    })
}
