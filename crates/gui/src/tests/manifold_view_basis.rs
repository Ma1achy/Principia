//! `manifold_view_basis` (REQ-GUI-415; R-705): with `X ≠ Y`, a typed basis with `Y` on `q₁` or `X` on `q₂` reads in its
//! dominant axes' frame, the preset's test counting those components, `σ` read whole; and a zoom edit scales the stored
//! basis, so the plane stays where it is. A view the map gives reads as it did at every `γ`, a mirrored basis whose swapped
//! order reads it back being one of them, and so does a basis with each target on its own vector as typed: a component
//! counts only on the wrong vector as typed, on a reading that does not give the basis back, whichever way round the
//! axes lie. Each check is also run on an input it must reject, through [`rejects`] (gui has no route to
//! `negative_control!`, `support`'s note).

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Latent, Plane, SliceFrame, LATENT_DIM};

use super::support::{click_scope, headless, mock_app, rejects};
use crate::explore::manifold_view::navigate::zoom_to;
use crate::explore::manifold_view::{
    self as mv, axis, basis_edit, dot, frame_edit, Out, Scratch, View, PRESETS, ZOOM,
};
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};

const ALPHA: usize = 0;
const BETA: usize = 1;
const Q0: usize = 2;
const Q3: usize = 5;
const MU1: usize = 6;
const MU2: usize = 7;

/// The frame of the defects: `X = z_q3`, `Y = z_μ1`.
const SPLIT: SliceFrame = SliceFrame {
    normal: Q3 as u32,
    tilt_x: Q3 as u32,
    tilt_y: MU1 as u32,
    ..SliceFrame::along(0)
};

/// The two bases REQ-GUI-415 names, `Y` on `q₁` both: the first reads `σ = 0` with the fault, and the second is the one
/// a rebuilt basis moves off its plane.
fn typed() -> [(Latent, Latent); 2] {
    [
        (axis(MU1, 0.8), axis(BETA, 1.0)),
        (
            mv::add(&axis(ALPHA, 0.6), 0.8, &axis(MU1, 1.0)),
            axis(BETA, 1.0),
        ),
    ]
}

fn plane((q1, q2): (Latent, Latent)) -> Plane {
    Plane {
        z0: [0.0; LATENT_DIM],
        q1,
        q2,
    }
}

fn read(basis: (Latent, Latent), frame: SliceFrame) -> View {
    View::framed(&plane(basis), Some(&frame))
}

fn check_near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() < 1e-12, "{what}: {got}, want {want}");
}

/// Asserts `view` is the frame of the axes `(a, b)`, no preset's, at the scale `sigma`, its zoom finite.
fn check_dominant(view: &View, (a, b): (usize, usize), sigma: f64) {
    assert_eq!((view.preset, view.a, view.b), (None, a, b), "{view:?}");
    assert!(view.zoom().is_finite(), "{view:?} reads an infinite zoom");
    check_near(view.scale, sigma, "σ");
}

/// Asserts `view` is on the axes `(a, b)`, no preset's.
fn check_on(view: &View, (a, b): (usize, usize)) {
    assert_eq!((view.preset, view.a, view.b), (None, a, b), "{view:?}");
}

#[test]
fn manifold_view_basis_y_on_q1_reads_a_finite_zoom_in_that_frame() {
    let [only, _] = typed();
    let view = read(only, SPLIT);
    check_dominant(&view, (MU1, BETA), 0.8);
    assert_eq!((view.tau1, view.tau2, view.gamma), (0.0, 0.0, 0.0));
    rejects("the preset's reading, Y ignored, σ = 0", || {
        check_dominant(
            &View {
                preset: Some(0),
                a: ALPHA,
                b: BETA,
                scale: 0.0,
                ..view
            },
            (MU1, BETA),
            0.8,
        )
    });
}

#[test]
fn manifold_view_basis_q1_reads_its_sigma_whole() {
    let [_, split] = typed();
    check_dominant(&read(split, SPLIT), (MU1, BETA), 1.0);
    // With one target the component is off the frame just the same, and reads as much of σ.
    check_dominant(&read(split, SliceFrame::along(Q3 as u32)), (MU1, BETA), 1.0);
    // A component on neither axes nor target, of a basis no reading on axes takes.
    let q1 = mv::add(&axis(Q0, 0.8), 0.6, &axis(MU2, 1.0));
    check_dominant(&read((q1, axis(BETA, 1.0)), SPLIT), (Q0, BETA), 1.0);
    rejects("σ read from the axes alone", || {
        check_dominant(
            &View {
                scale: 0.8,
                ..read(split, SPLIT)
            },
            (MU1, BETA),
            1.0,
        )
    });
}

#[test]
fn manifold_view_basis_x_on_q2_is_counted_as_y_on_q1_is() {
    let q2 = mv::add(&axis(BETA, 0.6), 0.8, &axis(Q3, 1.0));
    let view = read((axis(ALPHA, 1.0), q2), SPLIT);
    check_dominant(&view, (ALPHA, Q3), 1.0);
    rejects("the preset's reading, X on q₂ ignored", || {
        check_dominant(
            &View {
                preset: Some(0),
                b: BETA,
                ..view
            },
            (ALPHA, Q3),
            1.0,
        )
    });
}

/// Asserts `view` is the first preset at `σ = 1`, tilted `(τ₁, τ₂)`.
fn check_first_preset_tilted(view: &View, tau1: f64, tau2: f64) {
    assert_eq!((view.preset, view.a, view.b), (Some(0), ALPHA, BETA));
    check_near(view.scale, 1.0, "σ");
    check_near(view.tau1, tau1, "τ₁");
    check_near(view.tau2, tau2, "τ₂");
}

#[test]
fn manifold_view_basis_a_target_on_its_own_vector_stays_a_tilt() {
    let tilt = 0.8f64.atan2(0.6);
    let [_, split] = typed();
    // The same basis with `X = z_μ1`: a tilt of the first preset, not a component on the wrong vector.
    let own = SliceFrame {
        tilt_x: MU1 as u32,
        tilt_y: Q3 as u32,
        ..SPLIT
    };
    check_first_preset_tilted(&read(split, own), tilt, 0.0);
    rejects("`z_μ1` as Y, on the wrong vector", || {
        check_first_preset_tilted(&read(split, SPLIT), tilt, 0.0)
    });
    // One target: no wrong vector, so the tilt on `q₂` is read as the tilt on `q₁` is.
    let (q1, q2) = (
        axis(ALPHA, 1.0),
        mv::add(&axis(BETA, 0.6), 0.8, &axis(Q3, 1.0)),
    );
    check_first_preset_tilted(&read((q1, q2), SliceFrame::along(Q3 as u32)), 0.0, tilt);
    rejects("two targets, X on the wrong vector", || {
        check_first_preset_tilted(&read((q1, q2), SPLIT), 0.0, tilt)
    });
}

/// Asserts `basis` reads as the first preset in [`SPLIT`].
fn check_stays_preset(basis: (Latent, Latent)) {
    assert_eq!(read(basis, SPLIT).preset, Some(0), "{basis:?}");
}

#[test]
fn manifold_view_basis_only_past_the_noise_is_a_component_counted() {
    // The total is 2, so the cut on a component's square is 2·10⁻¹⁸, a component of about 1.41·10⁻⁹.
    for delta in [1e-10, 5e-10] {
        check_stays_preset((
            mv::add(&axis(ALPHA, 1.0), delta, &axis(MU1, 1.0)),
            axis(BETA, 1.0),
        ));
        check_stays_preset((
            axis(ALPHA, 1.0),
            mv::add(&axis(BETA, 1.0), delta, &axis(Q3, 1.0)),
        ));
    }
    let past = (
        mv::add(&axis(ALPHA, 1.0), 2e-9, &axis(MU1, 1.0)),
        axis(BETA, 1.0),
    );
    assert_eq!(read(past, SPLIT).preset, None);
    rejects("a component past the noise", || check_stays_preset(past));
    // The zero basis has nothing to count: `0 > 0` is no component, and it reads the first preset.
    check_stays_preset(([0.0; LATENT_DIM], [0.0; LATENT_DIM]));
}

#[test]
fn manifold_view_basis_a_small_component_is_noise_on_a_reading_that_gives_nothing_back() {
    // Each target on its own vector as typed, sheared so that no reading gives it back: a preset's reading.
    let (q1, q2) = (
        mv::add(&axis(Q0, 0.6), 0.8, &axis(Q3, 1.0)),
        mv::add(&axis(Q0, 0.8), 0.6, &axis(MU1, 1.0)),
    );
    let sheared = |on_q1: f64, on_q2: f64| {
        let view = read(
            (
                mv::add(&q1, on_q1, &axis(MU1, 1.0)),
                mv::add(&q2, on_q2, &axis(Q3, 1.0)),
            ),
            SPLIT,
        );
        (view.preset, view.a)
    };
    assert_eq!(sheared(0.0, 0.0), (Some(1), Q0));
    // A total of about 2: the cut on the component's square is 2·10⁻¹⁸, and these are under it, once each way.
    assert_eq!(sheared(5e-10, 0.0), (Some(1), Q0));
    assert_eq!(sheared(0.0, 5e-10), (Some(1), Q0));
    let past = sheared(2e-9, 0.0);
    assert_ne!(past, (Some(1), Q0));
    rejects("past the noise as typed", || {
        assert_eq!(past, (Some(1), Q0))
    });
}

#[test]
fn manifold_view_basis_a_mirrored_basis_reads_back_or_reads_its_dominant_axes() {
    let at = |alpha: f64| {
        read(
            (
                mv::add(&axis(MU1, 0.8), alpha, &axis(ALPHA, 1.0)),
                axis(BETA, 1.0),
            ),
            SPLIT,
        )
    };
    // `Y` on `q₁` at a negative determinant, reading back exactly on the other order: a view the map gives, `Y` on its
    // own vector there, so it keeps that reading. From 0 up there is none.
    let exact = at(-0.6);
    assert_eq!((exact.a, exact.b), (BETA, ALPHA));
    check_near(exact.scale, 1.0, "σ");
    check_near(exact.tau2, -(0.8f64.atan2(0.6)), "τ₂");
    check_dominant(&at(0.0), (MU1, BETA), 0.8);
    check_dominant(&at(0.6), (MU1, BETA), 1.0);
    rejects("the exact reading as a typed one", || {
        check_dominant(&exact, (MU1, BETA), 1.0)
    });
    // The same at a sign that reads back in neither order: `Y` still on the wrong vector, and the dominant axes.
    let short = read(
        (
            mv::add(&axis(ALPHA, -0.3), 0.4, &axis(MU1, 1.0)),
            axis(BETA, 1.0),
        ),
        SPLIT,
    );
    check_dominant(&short, (MU1, BETA), 0.5);
    rejects("the reading as typed, Y left out", || {
        check_dominant(
            &View {
                a: ALPHA,
                b: BETA,
                ..short
            },
            (MU1, BETA),
            0.5,
        )
    });
    // And past a swap that would keep more of the tilt: the exact basis with `X` beside it no longer reads back.
    let q1 = mv::add(&axis(MU1, 0.8), -0.6, &axis(ALPHA, 1.0));
    let more = read((mv::add(&q1, 0.3, &axis(Q3, 1.0)), axis(BETA, 1.0)), SPLIT);
    check_dominant(&more, (MU1, BETA), 1.09f64.sqrt());
    rejects("the swap, X read by nothing", || {
        check_dominant(
            &View {
                a: BETA,
                b: ALPHA,
                ..more
            },
            (MU1, BETA),
            1.09f64.sqrt(),
        )
    });
}

/// Asserts `view` is the pair `(z_q0, z_μ2)` at `σ = 1`, `q₁` tilted into its target.
fn check_pair_tilted(view: &View) {
    check_on(view, (Q0, MU2));
    check_near(view.tau1, 0.8f64.atan2(0.6), "τ₁");
    check_near(view.scale, 1.0, "σ");
}

#[test]
fn manifold_view_basis_a_tilted_pair_no_preset_names_is_counted_too() {
    // The axes `(z_q0, z_μ2)`, tilted within the targets as a pair H and V picked reads, with `Y` on `q₁`.
    let q1 = mv::add(&axis(Q0, 0.6), 0.8, &axis(MU1, 1.0));
    let misplaced = read((q1, axis(MU2, 1.0)), SPLIT);
    check_dominant(&misplaced, (MU1, MU2), 1.0);
    // The same axes with `X` there are that pair's tilt.
    let q1 = mv::add(&axis(Q0, 0.6), 0.8, &axis(Q3, 1.0));
    let tilted = read((q1, axis(MU2, 1.0)), SPLIT);
    check_pair_tilted(&tilted);
    rejects("Y on the wrong vector, read as the pair's tilt", || {
        check_pair_tilted(&misplaced)
    });
    rejects("the pair's tilt, read on its dominant axes", || {
        check_dominant(&tilted, (MU1, MU2), 1.0)
    });
}

/// The latent dimensions no frame here takes.
const OFF_TARGETS: [usize; 6] = [ALPHA, BETA, Q0, 3, 4, MU2];

#[test]
fn manifold_view_basis_every_pair_either_way_round_is_decided_by_the_basis() {
    let reads = |q1: Latent, q2: Latent| read((q1, q2), SPLIT);
    let mut pairs = 0;
    for p in OFF_TARGETS {
        for r in OFF_TARGETS.into_iter().filter(|&r| r != p) {
            for sign in [1.0, -1.0] {
                // `Y` on `q₁`: the sort lands on either determinant, and no reading gives this one back.
                let q1 = mv::add(&axis(p, sign * 0.3), 0.4, &axis(MU1, 1.0));
                check_dominant(&reads(q1, axis(r, 1.0)), (MU1, r), 0.5);
                // `X` on `q₂`.
                let q2 = mv::add(&axis(r, sign * 0.3), 0.4, &axis(Q3, 1.0));
                check_dominant(&reads(axis(p, 1.0), q2), (p, Q3), 1.0);
                pairs += 1;
            }
        }
    }
    assert_eq!(pairs, 60);
    // The positive determinant in its typed order that the sort makes negative.
    let q1 = mv::add(&axis(BETA, 0.6), 0.8, &axis(MU1, 1.0));
    let view = reads(q1, axis(ALPHA, 1.0));
    check_dominant(&view, (MU1, ALPHA), 1.0);
    rejects(
        "the sorted pair, Y on its own vector turned by −90°",
        || {
            check_dominant(
                &View {
                    a: ALPHA,
                    b: BETA,
                    ..view
                },
                (MU1, ALPHA),
                1.0,
            )
        },
    );
    // A view the map gives with the axes that way round, `Y` on `q₁` as typed at γ = −90°: it reads back, so it stays.
    let q1 = mv::add(&axis(BETA, -0.6), 0.8, &axis(MU1, 1.0));
    let exact = reads(q1, axis(ALPHA, 1.0));
    assert_eq!((exact.preset, exact.a, exact.b), (Some(0), ALPHA, BETA));
    check_near(exact.gamma, -std::f64::consts::FRAC_PI_2, "γ");
    // Half its length, it gives nothing back, and reads its dominant axes.
    let half = reads(q1.map(|c| c / 2.0), axis(ALPHA, 1.0));
    check_dominant(&half, (MU1, ALPHA), 0.5);
}

/// The latent axes H and V read on the mock once `q₁ = e_β`, `q₂ = e_α` are picked in `frame` and `typed` is set through
/// Chart's basis edit.
fn h_v_after_typing(frame: SliceFrame, typed: (Latent, Latent)) -> (usize, usize) {
    let (mut app, mut h) = typed_app((axis(BETA, 1.0), axis(ALPHA, 1.0)));
    app.set_field(frame_edit(frame, None));
    let _ = h.frame(&mut app, Vec::new());
    let picked = View::read(&app.snapshot().sim);
    assert_eq!((picked.a, picked.b), (BETA, ALPHA), "the pick");
    app.set_field(mv::plane_edit(&app.snapshot().sim, typed));
    let _ = h.frame(&mut app, Vec::new());
    let view = View::read(&app.snapshot().sim);
    (view.a, view.b)
}

#[test]
fn manifold_view_basis_a_length_typed_on_a_picked_pair_does_not_swap_h_and_v() {
    let q1 = mv::add(&axis(ALPHA, 0.1), 1.0, &axis(BETA, 1.0));
    let cases = [
        (axis(BETA, 0.5), axis(ALPHA, 1.0)),
        (axis(BETA, 1.0), axis(ALPHA, 2.0)),
        (q1, axis(ALPHA, 1.0)),
        (mv::add(&q1, 1e-6, &axis(Q3, 1.0)), axis(ALPHA, 1.0)),
    ];
    for frame in [SPLIT, SliceFrame::along(Q3 as u32)] {
        for typed in cases {
            assert_eq!(h_v_after_typing(frame, typed), (BETA, ALPHA), "{typed:?}");
        }
    }
    // A real tilt on its own target stays as typed: that order keeps it, and the swap would not.
    let tilted = (
        mv::add(&axis(ALPHA, -0.6), 0.8, &axis(Q3, 1.0)),
        axis(BETA, 1.0),
    );
    assert_eq!(h_v_after_typing(SPLIT, tilted), (ALPHA, BETA));
    rejects("H and V swapped by the typed tilt", || {
        assert_eq!(h_v_after_typing(SPLIT, tilted), (BETA, ALPHA))
    });
}

#[test]
fn manifold_view_basis_a_mirrored_tie_reads_its_dominant_axes() {
    // No tilt for either order to keep, and no reading back: its dominant axes, the swap's here.
    let q1 = mv::add(&axis(Q0, 0.6), 0.8, &axis(MU2, 1.0));
    let q2 = mv::add(&axis(Q0, 1.0), 0.2, &axis(MU2, 1.0));
    let tie = read((q1, q2), SPLIT);
    check_on(&tie, (MU2, Q0));
    // A tilt the swap would keep better, each target on its own vector, reads them as well.
    let more = read(
        (
            mv::add(&q1, 0.3, &axis(Q3, 1.0)),
            mv::add(&q2, 0.5, &axis(MU1, 1.0)),
        ),
        SPLIT,
    );
    check_on(&more, (MU2, Q0));
    // A tilt the swap would lose stays as typed.
    let kept = read(
        (
            mv::add(&q1, 0.3, &axis(Q3, 1.0)),
            mv::add(&axis(Q0, -0.2), 1.0, &axis(MU2, -1.0)),
        ),
        SPLIT,
    );
    check_on(&kept, (Q0, MU2));
    rejects("the tilt the order keeps, read as a tie", || {
        check_on(&kept, (MU2, Q0))
    });
    rejects("the tie, as typed", || check_on(&tie, (Q0, MU2)));
}

/// Asserts `view` holds two axes.
fn check_two_axes(view: &View) {
    assert_ne!(view.a, view.b, "no dimension twice: {view:?}");
}

#[test]
fn manifold_view_basis_a_frame_never_holds_one_axis_twice() {
    // `q₂` wholly on `q₁`'s dominant axis, the first: `Y` on `q₁`, and a mirrored tie. `q₁` names the second axis.
    let misplaced = read(
        (
            mv::add(&axis(ALPHA, 2.0), 1.0, &axis(MU1, 1.0)),
            axis(ALPHA, 1.0),
        ),
        SPLIT,
    );
    check_dominant(&misplaced, (ALPHA, MU1), 5.0f64.sqrt());
    let tie = read(
        (
            mv::add(&axis(ALPHA, 2.0), 1.0, &axis(BETA, 1.0)),
            axis(ALPHA, 1.0),
        ),
        SPLIT,
    );
    check_on(&tie, (ALPHA, BETA));
    rejects("the fallback's one axis twice", || {
        check_two_axes(&View {
            b: ALPHA,
            ..misplaced
        })
    });
    // Of two equal components on `q₂`, the first.
    let equal = read(
        (
            axis(MU1, 0.8),
            mv::add(&axis(BETA, 1.0), 1.0, &axis(MU2, 1.0)),
        ),
        SPLIT,
    );
    check_on(&equal, (MU1, BETA));
    rejects("the last of equals", || check_on(&equal, (MU1, MU2)));
    // Every first axis, `q₂` wholly on it, with every other axis on `q₁`, in both kinds of frame; then bases of few values,
    // ties on every side, some spanning no plane at all.
    let mut read_some = 0;
    let frames = [SPLIT, SliceFrame::along(Q3 as u32)];
    for a in 0..LATENT_DIM {
        for other in (0..LATENT_DIM).filter(|&i| i != a) {
            let q1 = mv::add(&axis(a, 2.0), 1.0, &axis(other, 1.0));
            for frame in frames {
                check_two_axes(&read((q1, axis(a, 1.0)), frame));
                read_some += 1;
            }
        }
    }
    assert_eq!(read_some, 112);
    for (basis, frame) in bases_from(20_000, |seed| {
        [0.0, 0.0, 0.0, 0.5, -0.5, 1.0, -1.0, 2.0][(seed % 8) as usize]
    }) {
        check_two_axes(&read(basis, frame));
    }
    // The bases with no plane that the zoom's fallback takes.
    for basis in [
        ([0.0; LATENT_DIM], [0.0; LATENT_DIM]),
        (axis(BETA, 0.5), axis(BETA, 1.0)),
        (axis(ALPHA, 2.0), axis(ALPHA, 1.0)),
    ] {
        check_two_axes(&read(basis, SPLIT));
    }
}

/// Whether each of `view`'s axes holds something of `basis`: the chart names axes of the plane.
fn names_its_plane((q1, q2): &(Latent, Latent), view: &View) -> bool {
    let holds = |i: usize| q1[i] != 0.0 || q2[i] != 0.0;
    holds(view.a) && holds(view.b)
}

/// Asserts `view` of `basis` holds two axes, each holding something of the basis.
fn check_names_its_plane(basis: &(Latent, Latent), view: &View) {
    check_two_axes(view);
    assert!(names_its_plane(basis, view), "{basis:?}: {view:?}");
}

#[test]
fn manifold_view_basis_q2_on_the_first_axis_leaves_q1_to_name_the_plane() {
    let one_target = SliceFrame::along(Q3 as u32);
    // Both signs of `q₂` read alike in the default frame: its sign decides nothing of the chart's name.
    for (first, sign) in [(ALPHA, 1.0), (ALPHA, -1.0), (BETA, 1.0), (BETA, -1.0)] {
        let basis = (
            mv::add(&axis(first, 2.0), 1.0, &axis(MU1, 1.0)),
            axis(first, sign),
        );
        let view = read(basis, one_target);
        assert_eq!((view.a, view.b), (first, MU1), "{basis:?}");
        check_names_its_plane(&basis, &view);
        rejects("an axis the plane does not hold", || {
            check_names_its_plane(&basis, &View { b: Q0, ..view })
        });
    }
    // In a frame of two targets, on axes no preset names: likewise.
    let basis = (
        mv::add(&axis(BETA, 2.0), 1.0, &axis(MU2, 1.0)),
        axis(BETA, 1.0),
    );
    assert_eq!(
        (read(basis, SPLIT).a, read(basis, SPLIT).b),
        (BETA, MU2),
        "{basis:?}"
    );
    // Nothing off the axis on either vector, no plane and no preset the frame fits: only here the first axis left stands.
    check_on(&read((axis(MU1, 2.0), axis(MU1, 1.0)), SPLIT), (MU1, ALPHA));
}

#[test]
fn manifold_view_basis_every_spanning_basis_names_its_plane() {
    // The frames: each basis's seeded one, any normal and targets, a target on an axis and `X = Y` among them, then
    // `X = z_q3`, `Y = z_μ1`, and the default one target. The bases: few values, so ties and empty columns are common.
    let values: [&[f64]; 3] = [
        &[0.0, 0.0, 0.0, 0.5, -0.5, 1.0, -1.0, 2.0],
        &[0.0, 0.0, 0.0, 0.0, 0.0, 1.0, -1.0, 0.25],
        &[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.6],
    ];
    let (mut spanning, mut at_a_tilts_end) = (0, 0);
    for set in values {
        for (basis, seeded) in bases_from(50_000, |seed| set[(seed % set.len() as u64) as usize]) {
            if mv::plane_s(&basis.0, &basis.1) < mv::PLANE_S_CUT {
                continue;
            }
            for frame in [seeded, SPLIT, SliceFrame::along(Q3 as u32)] {
                spanning += 1;
                let view = read(basis, frame);
                check_two_axes(&view);
                // One class is outside the invariant, as on `main`: a preset whose axis holds nothing, the basis all on
                // its targets there, reads that axis at a tilt of ±90°. Every reading that is no preset's is inside it.
                if !names_its_plane(&basis, &view) {
                    assert!(view.preset.is_some(), "{basis:?} {frame:?}: {view:?}");
                    at_a_tilts_end += 1;
                }
            }
        }
    }
    assert!(spanning > 300_000, "{spanning}");
    assert!(
        at_a_tilts_end * 100 < spanning,
        "{at_a_tilts_end} of {spanning}"
    );
    let basis = (
        mv::add(&axis(ALPHA, 2.0), 1.0, &axis(MU1, 1.0)),
        axis(ALPHA, 1.0),
    );
    rejects(
        "the fallback's first axis left, on a basis with a plane",
        || {
            check_names_its_plane(
                &basis,
                &View {
                    b: BETA,
                    ..read(basis, SliceFrame::along(Q3 as u32))
                },
            )
        },
    );
}

#[test]
fn manifold_view_basis_a_pair_with_no_turn_is_no_tilted_pair() {
    // `q₂` is twice `q₁` on a pair no preset names: a determinant of 0, which reads by its dominant axes, not as the pair.
    let q1 = mv::add(&axis(Q0, 0.5), 1.0, &axis(MU2, 1.0));
    let flat = read((q1, q1.map(|c| c * 2.0)), SPLIT);
    check_on(&flat, (MU2, Q0));
    // A little turn, and it is the pair.
    let q2 = mv::add(&axis(Q0, 1.0), 2.1, &axis(MU2, 1.0));
    let turned = read((q1, q2), SPLIT);
    check_on(&turned, (Q0, MU2));
    rejects("the turned basis, read as one with no turn", || {
        check_on(&turned, (MU2, Q0))
    });
    rejects("no turn, read as the pair", || check_on(&flat, (Q0, MU2)));
}

/// Asserts `back` is the view `v`: its axes, targets, preset, angles and scale.
fn check_same_view(v: &View, back: &View) {
    assert_eq!(
        (back.a, back.b, back.x, back.y),
        (v.a, v.b, v.x, v.y),
        "{v:?}"
    );
    assert_eq!(back.preset, v.preset, "{v:?}");
    check_near(back.scale, v.scale, "σ");
    check_near(back.tau1, v.tau1, "τ₁");
    check_near(back.tau2, v.tau2, "τ₂");
    check_near(back.gamma, v.gamma, "γ");
}

/// Asserts `v` reads back from its own basis, angles and scale, with its frame.
fn check_reads_back(v: View) {
    check_same_view(&v, &View::framed(&plane(v.basis()), Some(&v.frame())));
}

#[test]
fn manifold_view_basis_a_turned_view_keeps_its_reading() {
    // `γ` puts `Y` on `q₁` and `X` on `q₂` on every view the map gives, and each reading gives its basis back.
    let angles = [-1.2, -0.4, 0.3, 1.1];
    let mut turned = None;
    for (&(a, b), preset) in PRESETS.iter().take(2).zip(0..) {
        for tau1 in angles {
            for tau2 in angles {
                for gamma in angles {
                    let v = View {
                        preset: Some(preset),
                        a,
                        b,
                        d: MU2,
                        x: MU2,
                        y: MU1,
                        scale: 0.75,
                        tau1,
                        tau2,
                        gamma,
                        map: engine::contract::sim_config::TiltMap::Lean,
                    };
                    check_reads_back(v);
                    turned = Some(v);
                }
            }
        }
    }
    let v = turned.expect("views");
    // On a pair no preset names, as H and V pick them.
    check_reads_back(View {
        preset: None,
        a: Q0,
        b: MU2,
        d: Q3,
        x: Q3,
        y: MU1,
        ..v
    });
    // Counted as typed alone, the last view would read its dominant axes: the same basis without the read-back's rescue,
    // half of `q₁`, does.
    let (q1, q2) = v.basis();
    let cut = View::framed(&plane((q1.map(|c| c / 2.0), q2)), Some(&v.frame()));
    assert_eq!(cut.preset, None);
    rejects("a view off its reading, its basis not given back", || {
        check_same_view(&v, &cut)
    });
}

/// Asserts `view`'s rotation is 0, the first axis's column reading it.
fn check_read_on_the_first(view: &View) {
    assert_eq!(view.gamma, 0.0, "{view:?}");
}

#[test]
fn manifold_view_basis_equal_axes_read_gamma_on_the_first() {
    // Both axes hold 1: the first's column gives `γ = 0`, the second's would give 90°.
    let on = |b: f64| {
        let q1 = mv::add(&axis(ALPHA, 1.0), b, &axis(BETA, 1.0));
        read((q1, [0.0; LATENT_DIM]), SPLIT)
    };
    check_read_on_the_first(&on(1.0));
    // The second a little the longer: its column reads, and that is the 90°.
    rejects("the second column's reading", || {
        check_read_on_the_first(&on(1.0 + 1e-6))
    });
}

/// The basis `edit` sets.
fn edited(edit: &SetField) -> (Latent, Latent) {
    match &edit.edit {
        Edit::Sim(SimField::Basis { q1, q2 }) => (*q1, *q2),
        other => panic!("not a basis edit: {other:?}"),
    }
}

/// How far `v` is off the span of `q1`, `q2`, as a share of its length.
fn off_span(v: &Latent, (q1, q2): (&Latent, &Latent)) -> f64 {
    let (g11, g12, g22) = (dot(q1, q1), dot(q1, q2), dot(q2, q2));
    let det = g11 * g22 - g12 * g12;
    let (c1, c2) = (dot(v, q1), dot(v, q2));
    let (x, y) = ((g22 * c1 - g12 * c2) / det, (g11 * c2 - g12 * c1) / det);
    let rest = mv::add(&mv::add(v, -x, q1), -y, q2);
    dot(&rest, &rest).sqrt() / dot(v, v).sqrt()
}

/// Asserts the basis `after` spans the plane of `before`, each in the other's span.
fn check_same_plane(before: (Latent, Latent), after: (Latent, Latent)) {
    let (old, new) = ((&before.0, &before.1), (&after.0, &after.1));
    for off in [
        off_span(&after.0, old),
        off_span(&after.1, old),
        off_span(&before.0, new),
        off_span(&before.1, new),
    ] {
        assert!(
            off < 1e-9,
            "the plane moved, {off} off: {before:?} → {after:?}"
        );
    }
}

/// `n` typed bases and frames, seeded, each component `component` of a seed.
fn bases_from(n: usize, component: impl Fn(u64) -> f64) -> Vec<((Latent, Latent), SliceFrame)> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    (0..n)
        .map(|_| {
            let q1 = std::array::from_fn(|_| component(next()));
            let q2 = std::array::from_fn(|_| component(next()));
            let target = |seed: u64| (seed % LATENT_DIM as u64) as u32;
            let frame = SliceFrame {
                normal: target(next()),
                tilt_x: target(next()),
                tilt_y: target(next()),
                ..SliceFrame::along(0)
            };
            ((q1, q2), frame)
        })
        .collect()
}

/// `n` typed bases and frames, each component in `[−1, 1]`, some on no axis at all, and `X ≠ Y` on most.
fn fuzzed(n: usize) -> Vec<((Latent, Latent), SliceFrame)> {
    bases_from(n, |seed| {
        if seed.is_multiple_of(3) {
            0.0
        } else {
            seed as f64 / u64::MAX as f64 * 2.0 - 1.0
        }
    })
}

/// The sound bases of [`fuzzed`]: those spanning a plane.
fn fuzzed_planes(n: usize) -> Vec<((Latent, Latent), SliceFrame)> {
    fuzzed(n)
        .into_iter()
        .filter(|((q1, q2), _)| mv::plane_s(q1, q2) > 1e-3)
        .collect()
}

#[test]
fn manifold_view_basis_a_zoom_edit_keeps_the_plane() {
    let cases: Vec<_> = typed()
        .into_iter()
        .map(|basis| (basis, SPLIT))
        .chain(fuzzed_planes(400))
        .collect();
    assert!(cases.len() > 300, "the fuzz's bases: {}", cases.len());
    for (basis, frame) in cases {
        let view = read(basis, frame);
        for zoom in [-3.0, 0.5, 20.0] {
            let after = edited(&zoom_to(&plane(basis), view, view.with_zoom(zoom)));
            check_same_plane(basis, after);
            let scaled = read(after, frame);
            assert_eq!((scaled.a, scaled.b), (view.a, view.b), "{basis:?}");
            check_near(scaled.zoom(), zoom, "the zoom asked for");
        }
    }
    let basis = typed()[1];
    let view = read(basis, SPLIT);
    rejects("a zoom that rebuilds the basis", || {
        check_same_plane(basis, view.with_zoom(1.0).basis())
    });
}

/// Asserts every component of `basis` is finite.
fn check_finite((q1, q2): &(Latent, Latent)) {
    assert!(q1.iter().chain(q2).all(|c| c.is_finite()), "{q1:?} {q2:?}");
}

/// Asserts the edit's basis `got` is the view's, `want`, and finite.
fn check_takes(got: &(Latent, Latent), want: &(Latent, Latent)) {
    assert_eq!(got, want);
    check_finite(got);
}

#[test]
fn manifold_view_basis_a_zoom_with_no_scale_to_scale_takes_the_views_basis() {
    let edits = |basis: (Latent, Latent)| {
        let view = View::of(&plane(basis));
        let to = view.with_zoom(1.0);
        let scaled = |q: &Latent| q.map(|c| c * (to.scale / view.scale));
        (
            edited(&zoom_to(&plane(basis), view, to)),
            to.basis(),
            (scaled(&basis.0), scaled(&basis.1)),
        )
    };
    // `σ = 0`: no basis, and a basis with no plane, `q₁` a multiple of `q₂` on `e_b`. Scaled, each is NaN.
    for basis in [
        ([0.0; LATENT_DIM], [0.0; LATENT_DIM]),
        (axis(BETA, 0.5), axis(BETA, 1.0)),
    ] {
        let (got, want, scaled) = edits(basis);
        check_takes(&got, &want);
        rejects("the basis scaled by the infinite factor", || {
            check_takes(&scaled, &want)
        });
    }
    // `σ` past `f64`: the factor is 0, and scaled the basis would be no basis.
    let huge = mv::add(&axis(ALPHA, f64::MAX), f64::MAX, &axis(MU1, 1.0));
    assert_eq!(
        View::of(&plane((huge, axis(BETA, 1.0)))).scale,
        f64::INFINITY
    );
    let (got, want, scaled) = edits((huge, axis(BETA, 1.0)));
    check_takes(&got, &want);
    rejects("the basis scaled by the factor 0", || {
        check_takes(&scaled, &want)
    });
}

/// The app on the mock at the typed `basis`, in [`SPLIT`], with the panel drawn.
fn typed_app(
    basis: (Latent, Latent),
) -> (
    crate::app::App<crate::side::MockSide>,
    crate::headless::Headless,
) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    app.set_field(frame_edit(SPLIT, Some(basis)));
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

#[test]
fn manifold_view_basis_the_zoom_row_keeps_the_plane() {
    for basis in typed() {
        let (mut app, mut h) = typed_app(basis);
        // A click on the slider's middle is a zoom far from this one's.
        click_scope(&mut h, &mut app, ZOOM);
        let plane = app.snapshot().sim.plane.clone();
        assert_ne!((plane.q1, plane.q2), basis, "the slider took the click");
        check_same_plane(basis, (plane.q1, plane.q2));
    }
    rejects("the plane a rebuilt basis gives", || {
        let basis = typed()[1];
        check_same_plane(basis, read(basis, SPLIT).with_zoom(1.0).basis())
    });
}

/// Asserts `edits` is one edit, `basis` at half its size: an octave in.
fn check_halved(edits: &[SetField], basis: (Latent, Latent)) {
    let halved = (basis.0.map(|c| c / 2.0), basis.1.map(|c| c / 2.0));
    assert_eq!(edits, [basis_edit(halved)]);
}

#[test]
fn manifold_view_basis_the_keyboards_zoom_by_four_steps_halves_the_basis() {
    for basis in typed() {
        let (app, _) = typed_app(basis);
        let (mut scratch, mut out) = (Scratch::default(), Out::default());
        let adjust = Adjust {
            scope: ZOOM,
            kind: StepKind::ZoomLog2,
            times: 4.0,
            direction: Direction::Up,
        };
        mv::adjust(&adjust, app.snapshot(), &mut scratch, &mut out);
        check_halved(&out.edits, basis);
    }
    rejects("the keyboard's zoom rebuilding the basis", || {
        let basis = typed()[1];
        let view = read(basis, SPLIT);
        check_halved(
            &[basis_edit(view.with_zoom(view.zoom() + 1.0).basis())],
            basis,
        )
    });
}

mod verify_basis {
    use crate::app::App;
    use crate::capture::{click, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::manifold_view::{
        self as mv, frame_edit, Out, Scratch, View, PRESETS, ZOOM, ZOOM_RANGE,
    };
    use crate::headless::Headless;
    use crate::keyboard::keymap::Direction;
    use crate::keyboard::scopes::{Adjust, StepKind};
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{Latent, Plane, SliceFrame, LATENT_DIM};

    const ALPHA: usize = 0;
    const BETA: usize = 1;
    const Q0: usize = 2;
    const Q1: usize = 3;
    const Q3: usize = 5;
    const MU1: usize = 6;
    const MU2: usize = 7;

    /// `X = z_q3`, `Y = z_μ1`: frame.
    const SPLIT: SliceFrame = SliceFrame {
        normal: Q3 as u32,
        tilt_x: Q3 as u32,
        tilt_y: MU1 as u32,
        ..SliceFrame::along(0)
    };

    /// One target, `X = Y = z_q3`: there is no wrong vector.
    const SHARED: SliceFrame = SliceFrame {
        normal: Q3 as u32,
        tilt_x: Q3 as u32,
        tilt_y: Q3 as u32,
        ..SliceFrame::along(0)
    };

    type Basis = (Latent, Latent);

    fn e(i: usize, k: f64) -> Latent {
        let mut v = [0.0; LATENT_DIM];
        v[i] = k;
        v
    }

    fn sum(terms: &[(usize, f64)]) -> Latent {
        let mut v = [0.0; LATENT_DIM];
        for &(i, k) in terms {
            v[i] += k;
        }
        v
    }

    fn plane((q1, q2): Basis) -> Plane {
        Plane {
            z0: [0.0; LATENT_DIM],
            q1,
            q2,
        }
    }

    fn read(basis: Basis, frame: SliceFrame) -> View {
        View::framed(&plane(basis), Some(&frame))
    }

    fn check_near(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() < 1e-12, "{what}: {got}, want {want}");
    }

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    /// The reading of `main`, `Y` on `q₁` ignored by the preset's test: the preset `(z_α, z_β)`, `σ` the part
    /// on `e_a` and `e_X` alone. The verify's first control.
    fn outside_ignored((q1, q2): &Basis, frame: SliceFrame) -> View {
        let (a, b, x) = (ALPHA, BETA, frame.tilt_x as usize);
        View {
            preset: Some(0),
            a,
            b,
            d: frame.normal as usize,
            x,
            y: frame.tilt_y as usize,
            scale: q1[a].hypot(q2[a]).hypot(q1[x]),
            tau1: 0.0,
            tau2: 0.0,
            gamma: 0.0,
            map: engine::contract::sim_config::TiltMap::Lean,
        }
    }

    /// The largest axis of `v`, the first of equals, skipping `not`.
    fn largest(v: &Latent, not: Option<usize>) -> usize {
        let mut best: Option<usize> = None;
        for i in (0..LATENT_DIM).filter(|&i| Some(i) != not) {
            if best.is_none_or(|b| v[i].abs() > v[b].abs()) {
                best = Some(i);
            }
        }
        best.expect("eight axes")
    }

    /// The dominant axes `(a, b)` of a typed basis, from the words: `q₁`'s largest, `q₂`'s largest of the rest.
    fn dominant_axes((q1, q2): &Basis) -> (usize, usize) {
        let a = largest(q1, None);
        (a, largest(q2, Some(a)))
    }

    /// Asserts `view` is the frame of `axes`, no preset's, at scale `sigma`, its zoom finite.
    fn check_frame(view: &View, axes: (usize, usize), sigma: f64) {
        assert_eq!((view.a, view.b), axes, "{view:?}");
        assert_eq!(view.preset, None, "{view:?}");
        assert!(view.zoom().is_finite(), "an infinite zoom: {view:?}");
        check_near(view.scale, sigma, "σ");
    }

    #[test]
    fn manifold_view_basis_the_verifys_first_basis_reads_a_finite_zoom_in_its_frame() {
        let basis = (e(MU1, 0.8), e(BETA, 1.0));
        check_frame(&read(basis, SPLIT), (MU1, BETA), 0.8);
        check_near(read(basis, SPLIT).zoom(), -(0.8f64.log2()), "the zoom");
        rejects("the reading with Y left out of the test", || {
            check_frame(&outside_ignored(&basis, SPLIT), (MU1, BETA), 0.8)
        });
        assert_eq!(
            outside_ignored(&basis, SPLIT).zoom(),
            f64::INFINITY,
            "σ = 0"
        );
    }

    #[test]
    fn manifold_view_basis_the_verifys_second_basis_reads_its_sigma_whole() {
        let basis = (sum(&[(ALPHA, 0.6), (MU1, 0.8)]), e(BETA, 1.0));
        check_frame(&read(basis, SPLIT), (MU1, BETA), 1.0);
        rejects("the reading off by 0.8, σ = 0.6", || {
            let wrong = outside_ignored(&basis, SPLIT);
            check_near(wrong.scale, 0.6, "the control's σ");
            check_frame(&wrong, (ALPHA, BETA), 1.0)
        });
    }

    #[test]
    fn manifold_view_basis_a_small_wrong_component_is_counted_on_the_presets_own_axes() {
        // The dominant axes are the preset's, and the basis is still no tilt of it, so it reads as no preset, `σ` whole.
        let y_on_q1 = (sum(&[(ALPHA, 0.8), (MU1, 0.6)]), e(BETA, 1.0));
        check_frame(&read(y_on_q1, SPLIT), (ALPHA, BETA), 1.0);
        let x_on_q2 = (e(ALPHA, 1.0), sum(&[(BETA, 0.8), (Q3, 0.6)]));
        check_frame(&read(x_on_q2, SPLIT), (ALPHA, BETA), 1.0);
        rejects("the same basis with the target on its own vector", || {
            let own = (sum(&[(ALPHA, 0.8), (Q3, 0.6)]), e(BETA, 1.0));
            check_frame(&read(own, SPLIT), (ALPHA, BETA), 1.0)
        });
    }

    #[test]
    fn manifold_view_basis_x_on_q2_reads_as_y_on_q1_does() {
        let basis = (e(ALPHA, 1.0), sum(&[(BETA, 0.6), (Q3, 0.8)]));
        check_frame(&read(basis, SPLIT), (ALPHA, Q3), 1.0);
        rejects("the preset's reading of it", || {
            check_frame(&outside_ignored(&basis, SPLIT), (ALPHA, Q3), 1.0)
        });
    }

    #[test]
    fn manifold_view_basis_a_target_on_its_own_vector_is_still_a_tilt() {
        // `X` on `q₁` and `Y` on `q₂` is what the map gives. The presets must not lose it.
        let basis = (
            sum(&[(ALPHA, 0.6), (Q3, 0.8)]),
            sum(&[(BETA, 0.8), (MU1, 0.6)]),
        );
        let view = read(basis, SPLIT);
        assert_eq!((view.preset, view.a, view.b), (Some(0), ALPHA, BETA));
        check_near(view.tau1, 0.8f64.atan2(0.6), "τ₁");
        check_near(view.tau2, 0.6f64.atan2(0.8), "τ₂");
        check_near(view.scale, 1.0, "σ");
        // With one target there is no wrong vector: the target on either vector is that tilt.
        let shared = read((sum(&[(ALPHA, 0.6), (Q3, 0.8)]), e(BETA, 1.0)), SHARED);
        assert_eq!((shared.preset, shared.a, shared.b), (Some(0), ALPHA, BETA));
        rejects("a tilt read as a typed basis", || {
            check_frame(&view, (ALPHA, BETA), 1.0)
        });
    }

    /// Whether a view reads `basis` back, the map's image: such a basis is that view, whatever it holds on which vector.
    fn reads_back(view: &View, (q1, q2): &Basis) -> bool {
        let (p1, p2) = view.basis();
        p1.iter()
            .zip(q1)
            .chain(p2.iter().zip(q2))
            .all(|(p, q)| (p - q).abs() < 1e-12)
    }

    /// The failures of the rule on every ordered axis pair `(a, b)` off every pair of distinct targets, with `(c, s)` on
    /// the typed vector: `q₁ = c e_a + s e_Y`, `q₂ = e_b`, or `q₁ = e_a`, `q₂ = c e_b + s e_X`.
    fn wrong_vector_failures(read: &dyn Fn(Basis, SliceFrame) -> View) -> Vec<String> {
        let mut failures = Vec::new();
        for (x, y) in (0..LATENT_DIM)
            .flat_map(|x| (0..LATENT_DIM).map(move |y| (x, y)))
            .filter(|(x, y)| x != y)
        {
            let frame = SliceFrame {
                normal: x as u32,
                tilt_x: x as u32,
                tilt_y: y as u32,
                ..SliceFrame::along(0)
            };
            let off = |i: &usize| *i != x && *i != y;
            for (a, b) in (0..LATENT_DIM)
                .filter(off)
                .flat_map(|a| (0..LATENT_DIM).filter(off).map(move |b| (a, b)))
                .filter(|(a, b)| a != b)
            {
                for (c, s) in [
                    (0.6, 0.8),
                    (0.8, 0.6),
                    (-0.6, 0.8),
                    (0.6, -0.8),
                    (-0.8, 0.6),
                    (0.5, 0.8),
                    (-0.5, 0.8),
                    (0.9, -0.3),
                ] {
                    for basis in [
                        (sum(&[(a, c), (y, s)]), e(b, 1.0)),
                        (e(a, 1.0), sum(&[(b, c), (x, s)])),
                    ] {
                        let view = read(basis, frame);
                        let whole = mv::dot(&basis.0, &basis.0).sqrt();
                        let scale_ok = (view.scale - whole).abs() < 1e-12;
                        let exact = reads_back(&view, &basis);
                        let frame_ok =
                            (view.a, view.b) == dominant_axes(&basis) && view.preset.is_none();
                        if !scale_ok || !(frame_ok || exact) {
                            failures.push(format!(
                                "X {x} Y {y} on {a} {b} at {c} {s}: read ({}, {}) preset {:?} σ {} γ {}, dominant {:?}",
                                view.a,
                                view.b,
                                view.preset,
                                view.scale,
                                view.gamma,
                                dominant_axes(&basis)
                            ));
                        }
                    }
                }
            }
        }
        failures
    }

    #[test]
    fn manifold_view_basis_a_wrong_vector_reads_dominant_on_every_axis_pair() {
        let failures = wrong_vector_failures(&read);
        assert!(
            failures.is_empty(),
            "{} of them, first {:#?}",
            failures.len(),
            &failures[..failures.len().min(6)]
        );
        rejects("the reading with Y left out of the test", || {
            let failures = wrong_vector_failures(&|b, f| outside_ignored(&b, f));
            assert!(failures.is_empty());
        });
    }

    #[test]
    fn manifold_view_basis_the_order_of_the_axes_changes_nothing() {
        // The verify's second basis with `q₂`'s axis below `q₁`'s, as it stands above: nothing turns on which axis
        // has the lower index. `q₂ = e_α` is the verify's own shape, a reading no view gives.
        let basis = (sum(&[(BETA, 0.6), (MU1, 0.8)]), e(ALPHA, 1.0));
        assert!(!reads_back(&read(basis, SPLIT), &basis), "no view gives it");
        check_frame(&read(basis, SPLIT), (MU1, ALPHA), 1.0);
        rejects("a preset's axes for that basis", || {
            check_frame(&read(basis, SPLIT), (ALPHA, BETA), 1.0)
        });
    }

    #[test]
    fn manifold_view_basis_a_mirrored_basis_no_view_gives_counts_its_wrong_vector_too() {
        // `Y` on `q₁`, `q₁`'s `e_α` negative: at the length of a view this is one, and anywhere else it is no view.
        let at = |alpha: f64| (sum(&[(ALPHA, alpha), (MU1, 0.8)]), e(BETA, 1.0));
        assert!(reads_back(&read(at(-0.6), SPLIT), &at(-0.6)));
        for alpha in [-0.75, -0.5, -0.1] {
            let basis = at(alpha);
            check_frame(&read(basis, SPLIT), (MU1, BETA), alpha.hypot(0.8));
        }
        // Both targets on the wrong vectors, on a pair turned so that the swap holds more of them than the order as typed:
        // the swap names no dominant axes, and the count takes these components whichever reading would keep more.
        let both = (
            sum(&[(ALPHA, 1.0), (BETA, 0.5), (MU1, 0.8)]),
            sum(&[(ALPHA, 2.0), (BETA, 0.5), (Q3, 0.3)]),
        );
        let view = read(both, SPLIT);
        assert!(!reads_back(&view, &both), "no view gives it");
        assert_eq!(
            (view.preset, view.a, view.b),
            (None, ALPHA, BETA),
            "{view:?}"
        );
        assert!(view.zoom().is_finite(), "{view:?}");
        rejects("the swapped pair", || {
            assert_eq!((view.a, view.b), (BETA, ALPHA), "{view:?}")
        });
    }

    #[test]
    fn manifold_view_basis_a_mirrored_basis_with_no_wrong_vector_is_outside_the_requirement() {
        // The check names a target on the wrong vector, and here each is on its own: which axes this reads is not its
        // business, so no axes are asserted. What it does state still holds of any basis: a finite zoom, and a zoom edit
        // that keeps the plane.
        let basis = (sum(&[(ALPHA, -0.6), (Q3, 0.8)]), e(BETA, 1.0));
        let view = read(basis, SPLIT);
        assert!(!reads_back(&view, &basis), "no view gives it");
        check_near(view.scale, 1.0, "σ");
        assert!(view.zoom().is_finite(), "{view:?}");
        let mut rig = Rig::new();
        rig.set(basis, SPLIT);
        rig.slide(0.5);
        let after = rig.basis();
        assert_ne!(after, basis, "the slider took no click");
        check_scaled(&basis, &after);
        rejects("the rebuild of a basis no view gives", || {
            check_scaled(&basis, &view.with_zoom(3.0).basis());
        });
    }

    #[test]
    fn manifold_view_basis_a_view_of_the_map_reads_back_at_every_angle() {
        // Map, turned: a `γ` puts `Y` on `q₁` and `X` on `q₂` lawfully, and the reading must not count those.
        let turns = [-1.2, -0.4, 0.0, 0.3, 1.1];
        let tilts = [-1.0, -0.2, 0.0, 0.5, 1.3];
        let mut views = 0;
        for &(a, b) in PRESETS
            .iter()
            .filter(|&&(a, b)| ![Q3, MU1].contains(&a) && ![Q3, MU1].contains(&b))
        {
            for tau1 in tilts {
                for tau2 in tilts {
                    for gamma in turns {
                        let view = View {
                            preset: PRESETS.iter().position(|&p| p == (a, b)),
                            a,
                            b,
                            d: Q3,
                            x: Q3,
                            y: MU1,
                            scale: 0.7,
                            tau1,
                            tau2,
                            gamma,
                            map: engine::contract::sim_config::TiltMap::Lean,
                        };
                        let again = read(view.basis(), SPLIT);
                        assert_eq!(
                            (again.preset, again.a, again.b),
                            (view.preset, a, b),
                            "{view:?}"
                        );
                        check_near(again.scale, 0.7, "σ");
                        check_near(again.tau1, tau1, "τ₁");
                        check_near(again.tau2, tau2, "τ₂");
                        check_near(again.gamma, gamma, "γ");
                        views += 1;
                    }
                }
            }
        }
        assert_eq!(views, 2 * 125, "the sweep");
        rejects("a γ's Y on q₁ read as typed", || {
            assert!(outside_ignored(&(e(MU1, 0.8), e(BETA, 1.0)), SPLIT)
                .zoom()
                .is_finite())
        });
    }

    /// Every basis on `(z_α, z_β, z_q3, z_μ1)` with components in `{0, ±½, ±1}`.
    fn grid() -> impl Iterator<Item = Basis> {
        const VALUES: [f64; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
        const AXES: [usize; 4] = [ALPHA, BETA, Q3, MU1];
        (0..5usize.pow(8)).map(|mut code| {
            let (mut q1, mut q2) = ([0.0; LATENT_DIM], [0.0; LATENT_DIM]);
            for q in [&mut q1, &mut q2] {
                for &axis in &AXES {
                    q[axis] = VALUES[code % 5];
                    code /= 5;
                }
            }
            (q1, q2)
        })
    }

    #[test]
    fn manifold_view_basis_no_typed_plane_reads_an_infinite_zoom() {
        let mut planes = 0;
        for frame in [SPLIT, SHARED] {
            for basis in grid().filter(|(q1, q2)| mv::plane_s(q1, q2) > mv::PLANE_S_CUT) {
                let zoom = read(basis, frame).zoom();
                assert!(zoom.is_finite(), "zoom {zoom} on {basis:?} in {frame:?}");
                planes += 1;
            }
        }
        assert!(planes > 300_000, "the grid's planes: {planes}");
        rejects("reading", || {
            let basis = (e(MU1, 0.8), e(BETA, 1.0));
            assert!(outside_ignored(&basis, SPLIT).zoom().is_finite());
        });
    }

    /// `q₁ ∧ q₂`, unit length, its sign that of its largest coordinate: the same for two bases of one plane, as an
    /// unoriented direction.
    fn plucker((q1, q2): &Basis) -> Vec<f64> {
        let mut p = Vec::new();
        for i in 0..LATENT_DIM {
            for j in i + 1..LATENT_DIM {
                p.push(q1[i] * q2[j] - q1[j] * q2[i]);
            }
        }
        let length = p.iter().map(|c| c * c).sum::<f64>().sqrt();
        let peak = p
            .iter()
            .fold(0.0_f64, |m, c| if c.abs() > m.abs() { *c } else { m });
        p.iter().map(|c| c / length * peak.signum()).collect()
    }

    /// Asserts `after` is `before` scaled by one positive factor, and returns it: so the same plane, by Plücker coordinates
    /// too, and the same oriented shape on it.
    fn check_scaled(before: &Basis, after: &Basis) -> f64 {
        for (old, new) in plucker(before).iter().zip(plucker(after)) {
            assert!(
                (old - new).abs() < 1e-9,
                "the plane moved: {before:?} → {after:?}"
            );
        }
        let k = (mv::dot(&after.0, &after.0) + mv::dot(&after.1, &after.1)).sqrt()
            / (mv::dot(&before.0, &before.0) + mv::dot(&before.1, &before.1)).sqrt();
        let parts = before
            .0
            .iter()
            .zip(&after.0)
            .chain(before.1.iter().zip(&after.1));
        for (old, new) in parts {
            assert!(
                (old * k - new).abs() <= 1e-12 * k.max(new.abs()),
                "not one factor {k}: {before:?} → {after:?}"
            );
        }
        k
    }

    /// `n` typed bases with frames, seeded: each component 0 a third of the time, or in `[−1, 1]`; bases with no plane out.
    fn fuzzed(n: usize) -> Vec<(Basis, SliceFrame)> {
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut next = move || {
            state ^= state >> 12;
            state ^= state << 25;
            state ^= state >> 27;
            state.wrapping_mul(0x9e37_79b9_7f4a_7c15)
        };
        let mut out = Vec::new();
        while out.len() < n {
            let mut vector = || -> Latent {
                std::array::from_fn(|_| {
                    let r = next();
                    if r % 3 == 0 {
                        0.0
                    } else {
                        (r >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
                    }
                })
            };
            let basis = (vector(), vector());
            let frame = SliceFrame {
                normal: (next() >> 32) as u32 % LATENT_DIM as u32,
                tilt_x: (next() >> 32) as u32 % LATENT_DIM as u32,
                tilt_y: (next() >> 32) as u32 % LATENT_DIM as u32,
                ..SliceFrame::along(0)
            };
            if mv::plane_s(&basis.0, &basis.1) > 1e-3 {
                out.push((basis, frame));
            }
        }
        out
    }

    /// The verify's two bases, then `q₂`'s `X` as the third.
    fn typed() -> [Basis; 3] {
        [
            (e(MU1, 0.8), e(BETA, 1.0)),
            (sum(&[(ALPHA, 0.6), (MU1, 0.8)]), e(BETA, 1.0)),
            (e(ALPHA, 1.0), sum(&[(BETA, 0.6), (Q3, 0.8)])),
        ]
    }

    struct Rig {
        app: App<MockSide>,
        headless: Headless,
    }

    impl Rig {
        fn new() -> Self {
            let mut rig = Self {
                app: App::new(MockSide::new(MockEngine::new(), None), FORMAT),
                headless: Headless::new(SIZE, PIXELS_PER_POINT),
            };
            rig.idle();
            rig
        }

        fn idle(&mut self) {
            for _ in 0..2 {
                let _ = self.headless.frame(&mut self.app, Vec::new());
            }
        }

        fn set(&mut self, basis: Basis, frame: SliceFrame) {
            self.app.set_field(frame_edit(frame, Some(basis)));
            self.idle();
        }

        fn plane(&self) -> Plane {
            self.app.snapshot().sim.plane.clone()
        }

        fn basis(&self) -> Basis {
            let plane = self.plane();
            (plane.q1, plane.q2)
        }

        /// A click on the zoom slider at `share` of its width: the real row.
        fn slide(&mut self, share: f32) {
            let rect = self.app.keyboard.place_of(ZOOM).expect("the zoom row").rect;
            // The row holds the slider, then the magnification box: a share of the slider's part of it.
            let slider_w =
                rect.width() - crate::explore::manifold_view::navigate::ZOOM_BOX_W - 16.0;
            let at = eframe::egui::pos2(rect.min.x + share * slider_w, rect.center().y);
            for events in click(at) {
                let _ = self.headless.frame(&mut self.app, events);
            }
            self.idle();
        }
    }

    #[test]
    fn manifold_view_basis_the_zoom_slider_keeps_the_plane() {
        let fuzz = fuzzed(24);
        let cases = typed()
            .into_iter()
            .map(|basis| (basis, SPLIT))
            .chain(fuzz.iter().copied());
        let mut rig = Rig::new();
        let z0 = rig.plane().z0;
        let mut scaled = 0;
        for (case, (basis, frame)) in cases.enumerate() {
            rig.set(basis, frame);
            let before = read(basis, frame);
            rig.slide(0.1 + 0.03 * case as f32);
            let after = rig.basis();
            assert_ne!(after, basis, "the slider took no click");
            let k = check_scaled(&basis, &after);
            assert_eq!(rig.plane().z0, z0, "z₀ moved on a zoom");
            let again = read(after, frame);
            assert_eq!(
                (again.preset, again.a, again.b),
                (before.preset, before.a, before.b),
                "the reading moved on {basis:?}"
            );
            assert!(
                (again.scale / before.scale - k).abs() < 1e-9 * k,
                "σ {} → {} on a factor {k}",
                before.scale,
                again.scale
            );
            scaled += 1;
        }
        assert_eq!(scaled, 3 + 24);
        rejects("the zoom that rebuilds the basis", || {
            let basis = typed()[1];
            let rebuilt = read(basis, SPLIT).with_zoom(3.0).basis();
            check_scaled(&basis, &rebuilt);
        });
    }

    #[test]
    fn manifold_view_basis_the_keyboards_zoom_keeps_the_plane() {
        let mut rig = Rig::new();
        for (basis, frame) in typed().into_iter().map(|b| (b, SPLIT)).chain(fuzzed(24)) {
            rig.set(basis, frame);
            let (mut scratch, mut out) = (Scratch::default(), Out::default());
            let adjust = Adjust {
                scope: ZOOM,
                kind: StepKind::ZoomLog2,
                times: 1.0,
                direction: Direction::Up,
            };
            mv::adjust(&adjust, rig.app.snapshot(), &mut scratch, &mut out);
            let [SetField {
                edit: Edit::Sim(SimField::Basis { q1, q2 }),
                ..
            }] = out.edits[..]
            else {
                panic!("no single basis edit: {:?}", out.edits);
            };
            let k = check_scaled(&basis, &(q1, q2));
            check_near(k, (-0.25f64).exp2(), "a quarter octave in");
        }
        rejects("the zoom that rebuilds the basis, on the arrows", || {
            let basis = typed()[0];
            let view = read(basis, SPLIT);
            check_scaled(&basis, &view.with_zoom(view.zoom() + 0.25).basis());
        });
    }

    #[test]
    fn manifold_view_basis_a_zoom_keeps_the_reading_at_either_end_of_the_range() {
        // The scale is the only thing an edit names: every other part of the reading stays, down to the range's ends.
        for (basis, frame) in fuzzed(300) {
            let view = read(basis, frame);
            for zoom in [ZOOM_RANGE.0, ZOOM_RANGE.1] {
                let k = (view.zoom() - zoom).exp2();
                let again = read((basis.0.map(|c| c * k), basis.1.map(|c| c * k)), frame);
                assert_eq!(
                    (again.preset, again.a, again.b, again.x, again.y),
                    (view.preset, view.a, view.b, view.x, view.y),
                    "{basis:?} in {frame:?}"
                );
                check_near(again.zoom(), zoom, "the zoom asked for");
                check_near(again.tau1, view.tau1, "τ₁");
                check_near(again.tau2, view.tau2, "τ₂");
                check_near(again.gamma, view.gamma, "γ");
            }
        }
        rejects("a reading off by a tilt", || {
            let view = read(typed()[0], SPLIT);
            check_near(view.tau1 + 1.0, view.tau1, "τ₁");
        });
    }

    #[test]
    fn manifold_view_basis_a_panel_left_alone_edits_nothing() {
        // A basis past the slider's range must not be pulled onto it by being drawn: nothing was edited.
        let mut rig = Rig::new();
        for k in [64.0, 1.0, 1e-16] {
            let basis = (sum(&[(ALPHA, 0.6 * k), (MU1, 0.8 * k)]), e(BETA, k));
            rig.set(basis, SPLIT);
            rig.idle();
            assert_eq!(rig.basis(), basis, "the panel drawn edited the basis");
        }
        rejects("a basis moved", || {
            let mut rig = Rig::new();
            let basis = typed()[1];
            rig.set(basis, SPLIT);
            rig.slide(0.5);
            assert_eq!(rig.basis(), basis);
        });
    }

    #[test]
    fn manifold_view_basis_the_other_preset_frames_count_too() {
        // The defect was the preset's test, not the first preset: `(z_q0, z_q1)` is the other preset this frame fits.
        let basis = (sum(&[(Q0, 0.6), (MU1, 0.8)]), e(Q1, 1.0));
        check_frame(&read(basis, SPLIT), (MU1, Q1), 1.0);
        let basis = (e(Q0, 1.0), sum(&[(Q1, 0.6), (Q3, 0.8)]));
        check_frame(&read(basis, SPLIT), (Q0, Q3), 1.0);
        let other = SliceFrame {
            normal: MU2 as u32,
            tilt_x: MU2 as u32,
            tilt_y: Q3 as u32,
            ..SliceFrame::along(0)
        };
        let basis = (sum(&[(ALPHA, 0.6), (Q3, 0.8)]), e(BETA, 1.0));
        check_frame(&read(basis, other), (Q3, BETA), 1.0);
        rejects("that basis in a frame where it is a tilt", || {
            check_frame(&read(basis, SPLIT), (Q3, BETA), 1.0)
        });
    }
}

/// The plane point `(s, t)` of the view is, over the window `2q` across.
fn view_point(plane: &Plane, (s, t): (f64, f64)) -> Latent {
    let mut p = plane.z0;
    for (k, x) in p.iter_mut().enumerate() {
        *x += (2.0 * s - 1.0) * plane.q1[k] + (2.0 * t - 1.0) * plane.q2[k];
    }
    p
}

/// `plane` with each of `edits` written.
fn written(mut plane: Plane, edits: &[SetField]) -> Plane {
    for e in edits {
        match &e.edit {
            Edit::Sim(SimField::Basis { q1, q2 }) => (plane.q1, plane.q2) = (*q1, *q2),
            Edit::Sim(SimField::Z0(z0)) => plane.z0 = *z0,
            _ => {}
        }
    }
    plane
}

fn check_wheel_keeps_the_cursors_point(about_cursor: bool) {
    let plane = Plane {
        z0: [0.0; LATENT_DIM],
        q1: axis(ALPHA, 0.5),
        q2: axis(BETA, 0.25),
    };
    let at = (0.8, 0.3);
    let edits = if about_cursor {
        mv::navigate::zoom_at(&plane, 1.0, at)
    } else {
        vec![mv::navigate::zoom_by(&plane, 1.0)]
    };
    let after = written(plane.clone(), &edits);
    assert!(
        after.q1[ALPHA] < plane.q1[ALPHA],
        "a zoom in did not narrow the window"
    );
    let (was, is) = (view_point(&plane, at), view_point(&after, at));
    assert!(
        was.iter().zip(&is).all(|(a, b)| (a - b).abs() < 1e-12),
        "the point under the cursor moved: {was:?} to {is:?}"
    );
}

#[test]
fn the_wheel_zooms_about_the_cursor() {
    check_wheel_keeps_the_cursors_point(true);
    rejects("a zoom about the centre kept the cursor's point", || {
        check_wheel_keeps_the_cursors_point(false)
    });
}

#[test]
fn a_pinch_out_zooms_in_by_the_octaves_of_its_factor() {
    use crate::explore::manifold_view::navigate::wheel_octaves;
    assert_eq!(wheel_octaves(&[eframe::egui::Event::Zoom(2.0)]), 1.0);
    assert_eq!(wheel_octaves(&[eframe::egui::Event::Zoom(0.25)]), -2.0);
    rejects("no pinch is a zoom", || {
        assert_eq!(wheel_octaves(&[eframe::egui::Event::Zoom(1.0)]), 1.0)
    });
}

mod reference_picker {
    //! The picker's group of prin-rs charts, and a latent preset picked from one of them.
    //!
    //! **Criteria, fixed before the first run.**
    //! - Picking a reference preset sends one command; written onto the key it leaves the key on that preset
    //!   (`reference::of` names it, its chart id the preset's), and sets the horizon where the preset sets one
    //!   (`config_stability`: 50).
    //! - Picking a latent preset (`z_α × z_β`) with the key on the reference chart sends the chart edit to `Latent`
    //!   before the plane edit, so the picked plane is read as the latent chart reads it; from the latent chart it sends
    //!   the plane edit alone.
    //!
    //! Controls (through `rejects`): the same check on a key the pick was not written onto, and on a key whose chart
    //!   was left on the reference chart.
    use super::*;
    use crate::explore::manifold_view::chart::{pick_preset, pick_reference};
    use crate::tests::support::state;
    use engine::chart_authoring::reference;
    use engine::contract::sim_config::{ChartId, SimConfig};
    use engine::contract::store::write_sim;

    /// `sim` after the commands `out` holds, each edit written in order.
    fn written(mut sim: SimConfig, out: &Out) -> SimConfig {
        for field in out.commands.iter().flatten().chain(&out.edits) {
            if let Edit::Sim(edit) = &field.edit {
                write_sim(&mut sim, edit.clone());
            }
        }
        sim
    }

    fn check_reference_pick(name: &str, after: &SimConfig) {
        let preset = reference::preset(name).expect("a preset");
        assert_eq!(
            reference::of(after).map(|p| p.name),
            Some(preset.name),
            "the key is not on {name}"
        );
        assert_eq!(after.chart.id, preset.chart_id(), "{name}'s chart");
        if let Some(o) = preset.overrides {
            assert_eq!(after.horizon.t, o.horizon, "{name}'s horizon");
        }
    }

    #[test]
    fn picking_a_reference_preset_puts_the_key_on_it() {
        for preset in reference::presets() {
            let before = state(0.0).0;
            let (mut scratch, mut out) = (Scratch::default(), Out::default());
            pick_reference(&before, &preset, &mut scratch, &mut out);
            assert_eq!(out.commands.len(), 1, "{}: one command", preset.name);
            check_reference_pick(preset.name, &written(before, &out));
        }
        let unpicked = state(0.0).0;
        rejects("a key the pick was not written onto", || {
            check_reference_pick("shape", &unpicked)
        });
    }

    fn picked_latent_from(sim: SimConfig) -> SimConfig {
        let (mut scratch, mut out) = (Scratch::default(), Out::default());
        pick_preset(&sim, 0, &mut scratch, &mut out);
        written(sim, &out)
    }

    #[test]
    fn a_latent_preset_picked_off_the_reference_chart_is_read_as_latent() {
        let mut on_reference = state(0.0).0;
        on_reference.chart.id = ChartId::PrincipiaII;
        assert_eq!(picked_latent_from(on_reference).chart.id, ChartId::Latent);
        let latent = state(0.0).0;
        assert_eq!(picked_latent_from(latent).chart.id, ChartId::Latent);
        rejects("a key left on the reference chart", || {
            let mut left = state(0.0).0;
            left.chart.id = ChartId::PrincipiaII;
            assert_eq!(left.chart.id, ChartId::Latent);
        });
    }
}
