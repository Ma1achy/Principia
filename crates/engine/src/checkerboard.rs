//! The checkerboard march: while the playhead plays forward a landing at a time, a quad whose march goes on from the
//! last landing marches half its texels to the new landing and holds the other half one landing behind; a second job
//! then marches that other half the one landing, so the landing is whole before the next begins ("Two frames a
//! landing" below). Each texel's march state stays resident while it is held.
//!
//! **The phase is a texel's, never a copy's.** Texel `(x, y)` of the quad at `address` marches at landing `k` where
//! `address`'s parity + `x + y + k` is even ([`Checker::marches`]), from the address and the texel alone. Every copy of a
//! texel (its `E + 1` supersampling copies, each its own kept march) is given the same phase, so the copies a resolve
//! averages stand at one landing: a phase read from a slot index that counts the copy would put mixed time inside one
//! pixel's resolve.
//!
//! **What is held.** A texel off its phase is held only where it stands exactly one landing behind the march's new
//! landing. A texel further back (a copy marched from 0, a jump of two landings) is first brought to the landing before,
//! and the off phase is held there: so where a texel stands after a checkered landing `k` is
//! a function of the address, the texel and `k` alone (`k` on its phase, `k − 1` off it), whatever each copy's history,
//! and a texel's copies stand at one landing.
//!
//! **Values are the unmasked march's.** Landings are where every march stops anyway, so a texel that skips a landing
//! goes on exactly as it would have: a texel's record at the landing it stands on is the unchecked march's there, bit
//! for bit. The checkerboard chooses which landing each texel shows, never what it shows there. The body's read-side
//! values (`Stored::read`) are landing `k`'s for every texel, so a held texel's record must not be re-read through
//! them: it is drawn as the landing before drew it.
//!
//! **When.** The setting is the quality group's [`Checkerboard`] (it invalidates nothing: no record depends on it), and
//! [`checkers`] reads it against the frame ([`Moment`]): only while the playhead plays forward, never while an export
//! waits. The planner's [`crate::quadtree::planner::Settings::checkerboard`] is that answer for the frame; it checkers the
//! bundles of the live set, every copy of one quad at one landing alike ([`crate::quadtree::cache::QuadKey::checkered`],
//! with [`crate::quadtree::planner::Request::checker`] its phase); catch-up is never checkered.
//!
//! **Two frames a landing.** While checkering, the GUI side asks each landing twice: checkered at `k` (each quad's
//! phase texels marched from `k − 1`), then whole at `k` (the other half marched the one landing), so no texel marches
//! two landings in one job.
//!
//! **Self-erasing.** On a frame that does not checker, every quad is asked whole, so a quad held checkered at the
//! playhead's landing is asked again whole there: its kept march goes on, marching the held half the one landing it
//! stands behind. So the picture at rest, at pause and at both ends of the timeline is a whole landing. After a scrub
//! back the kept march cannot go back: that fill-in marches from zero.

use kernel::payload::{landing_tick, ReadParams};

use crate::contract::sim_config::Checkerboard;
use crate::quadtree::cache::keyed_address;
use crate::quadtree::repeat::Image;
use crate::quadtree::QuadAddress;

/// The phase of one quad's texels at one landing ([the module](self)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checker {
    /// The address's parity and the landing's, summed mod 2: texel `(x, y)` marches where `x + y + phase` is even.
    phase: u32,
    /// The quad's texels across.
    width: u32,
}

impl Checker {
    /// The checkerboard of the quad at `address`, `size` texels across and up, at landing `landing`. The address's
    /// parity is that of the quad's first texel in the level's whole grid, `i·w + j·h`, so neighbouring quads at one
    /// level join in one unbroken checkerboard.
    pub fn at(address: QuadAddress, size: [usize; 2], landing: u32) -> Self {
        let origin = i64::from(address.i) * size[0] as i64 + i64::from(address.j) * size[1] as i64;
        Self {
            phase: ((origin.rem_euclid(2) as u32) + (landing & 1)) & 1,
            width: size[0] as u32,
        }
    }

    /// The checkerboard of the body that copy `copy` of the quad at `own` is kept under, `image` being `own`'s image under
    /// the plane's repeats (`Repeats::image`): the canonical quad's, in the texels the body holds. Copy 0, and every
    /// copy of a translation, is the canonical quad's own body. A copy past 0 of a reflection is its own quad, drawn as
    /// it is beside copy 0 drawn reversed, so each of its texels takes the phase of the canonical texel it is drawn
    /// over. Reversing an axis of `w` texels moves every texel's parity by `w − 1`: one shift of the phase. Don't take a
    /// reflected copy's phase from its own address: with an even `w` it marches the half copy 0 holds.
    pub fn of_image(
        own: QuadAddress,
        image: Image,
        copy: u32,
        size: [usize; 2],
        landing: u32,
    ) -> Self {
        let canonical = Self::at(image.canonical, size, landing);
        if keyed_address(image, own, copy) == image.canonical {
            return canonical;
        }
        let shift = (0..2)
            .filter(|&a| image.reverse[a])
            .map(|a| size[a].saturating_sub(1))
            .sum::<usize>();
        Self {
            phase: (canonical.phase + (shift % 2) as u32) & 1,
            ..canonical
        }
    }

    /// The checkerboard of the quad at `own` as the picture draws it, `image` its image under the plane's repeats: each
    /// texel, in `own`'s order, the phase of the canonical texel drawn there. That is the phase a reflected copy past 0
    /// is given ([`Checker::of_image`]), and the canonical quad's own for a translation.
    pub fn drawn(own: QuadAddress, image: Image, size: [usize; 2], landing: u32) -> Self {
        Self::of_image(own, image, 1, size, landing)
    }

    /// Whether texel `i` (row by row from the bottom left, `i = y·width + x`) marches this landing.
    pub fn marches(&self, i: usize) -> bool {
        let w = self.width.max(1) as usize;
        (i % w + i / w + self.phase as usize).is_multiple_of(2)
    }

    /// The phase moved on by `by`: a control's slot index that counts something besides the texel.
    #[cfg(feature = "controls")]
    pub fn shifted(self, by: usize) -> Self {
        Self {
            phase: (self.phase + (by % 2) as u32) & 1,
            ..self
        }
    }

    /// The survey's uniform bits for it ([`kernel::stage::survey::SurveyUniforms::checkered`]): the phase that marches
    /// and the width.
    pub fn uniform(&self) -> (u32, u32) {
        (self.phase, self.width)
    }
}

/// The read side's values of the landing before `landing`, from `read`, a body's at `landing`: a texel a checkered body
/// holds a landing behind is read at these, never at its body's (`horizon_steps` is the landing's own tick).
pub fn read_behind(read: ReadParams, landing: u32) -> ReadParams {
    ReadParams {
        horizon_steps: landing_tick(landing.saturating_sub(1), read.delta_sync, read.dt_macro),
        ..read
    }
}

/// What a frame is doing, as the setting reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment {
    /// The playhead moved forward since the frame before: playback, or a scrub forward.
    pub advancing: bool,
    /// The camera is in a gesture (a pan, zoom, tilt or slice move).
    pub camera_moving: bool,
    /// An export waits for a whole picture.
    pub exporting: bool,
}

/// Whether the live set is checkered this frame under `setting` (checkerboard contract §3): Permanent while the
/// playhead advances, Motion only while it advances under a moving camera, Off never, and none of them while an export
/// waits. A frame that answers no is drawn whole.
pub fn checkers(setting: Checkerboard, moment: Moment) -> bool {
    let wanted = match setting {
        Checkerboard::Permanent => moment.advancing,
        Checkerboard::MotionOnly => moment.advancing && moment.camera_moving,
        Checkerboard::Off => false,
    };
    wanted && !moment.exporting
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUAD: QuadAddress = QuadAddress {
        level: 2,
        i: 1,
        j: 0,
    };

    /// `at`'s checkerboard alternates over a quad's texels (half march), the next landing flips every texel, and the
    /// quads beside and above meet it with no seam. Odd across and even up, so the address's term and which side it
    /// multiplies both show.
    fn check_parity(at: &dyn Fn(QuadAddress, [usize; 2], u32) -> Checker) {
        let size = [5, 4];
        let (a, next) = (at(QUAD, size, 3), at(QUAD, size, 4));
        assert_eq!(
            (0..20).filter(|&i| a.marches(i)).count(),
            10,
            "half the texels march"
        );
        assert!(
            (0..20).all(|i| a.marches(i) != next.marches(i)),
            "the next landing does not flip every texel"
        );
        // The last texel of a row and the first of the right neighbour's row differ.
        let right = at(QuadAddress { i: 2, ..QUAD }, size, 3);
        assert_ne!(
            a.marches(4),
            right.marches(0),
            "neighbouring quads meet in a seam across"
        );
        // The first texel of the top row and the first of the upper neighbour's bottom row differ.
        let above = at(QuadAddress { j: 1, ..QUAD }, size, 3);
        assert_ne!(
            a.marches(15),
            above.marches(0),
            "neighbouring quads meet in a seam up"
        );
    }

    #[test]
    fn checkerboard_parity_alternates_and_flips() {
        check_parity(&Checker::at);
    }

    validation::negative_control!(
        checkerboard_parity_alternates_and_flips,
        "the phase ignores the landing",
        expected = "the next landing does not flip every texel",
        check_parity(&|a, s, _| Checker::at(a, s, 0))
    );

    #[cfg(feature = "controls")]
    mod no_address {
        use super::*;
        validation::negative_control!(
            checkerboard_parity_alternates_and_flips,
            "the phase ignores the address",
            expected = "neighbouring quads meet in a seam across",
            check_parity(&|a, s, k| Checker::at(QuadAddress { i: 0, j: 0, ..a }, s, k))
        );
    }

    /// A quad across a pole from its canonical quad, its columns reversed: copy 1 (its own quad, drawn as it is) marches
    /// at each texel what copy 0 (the canonical quad's, drawn reversed) marches at the texel drawn there.
    fn check_reflected(copy1: &dyn Fn(QuadAddress, Image, [usize; 2], u32) -> Checker) {
        let size = [4usize, 3];
        let own = QuadAddress {
            level: 2,
            i: 3,
            j: 1,
        };
        let image = Image {
            canonical: QuadAddress {
                level: 2,
                i: 0,
                j: 1,
            },
            reverse: [true, false],
        };
        for k in 1..=2 {
            let zero = Checker::of_image(own, image, 0, size, k);
            let one = copy1(own, image, size, k);
            for y in 0..size[1] {
                for x in 0..size[0] {
                    assert_eq!(
                        one.marches(y * size[0] + x),
                        zero.marches(y * size[0] + size[0] - 1 - x),
                        "at landing {k} copy 1's texel ({x}, {y}) and copy 0's drawn over it are on other phases"
                    );
                }
            }
        }
    }

    #[test]
    fn checkerboard_bundle_a_reflected_copy_takes_the_phase_drawn_under_it() {
        check_reflected(&|own, image, size, k| Checker::of_image(own, image, 1, size, k));
    }

    validation::negative_control!(
        checkerboard_bundle_a_reflected_copy_takes_the_phase_drawn_under_it,
        "the reflected copy's phase from its own address",
        expected = "are on other phases",
        check_reflected(&|own, _, size, k| Checker::at(own, size, k))
    );

    /// The three states against every moment: Permanent checkers whenever the playhead advances, Motion only only under
    /// a moving camera too, Off never, and an export waiting turns every one off.
    fn check_three_states(rule: &dyn Fn(Checkerboard, Moment) -> bool) {
        for advancing in [false, true] {
            for camera_moving in [false, true] {
                for exporting in [false, true] {
                    let m = Moment {
                        advancing,
                        camera_moving,
                        exporting,
                    };
                    let want = [
                        (Checkerboard::Permanent, advancing && !exporting),
                        (
                            Checkerboard::MotionOnly,
                            advancing && camera_moving && !exporting,
                        ),
                        (Checkerboard::Off, false),
                    ];
                    for (setting, on) in want {
                        assert_eq!(rule(setting, m), on, "{setting:?} at {m:?}");
                    }
                }
            }
        }
        assert_eq!(
            Checkerboard::default(),
            Checkerboard::Permanent,
            "the default is not Permanent"
        );
    }

    #[test]
    fn checkerboard_three_state_each_state_checkers_when_the_contract_says() {
        check_three_states(&checkers);
    }

    validation::negative_control!(
        checkerboard_three_state_each_state_checkers_when_the_contract_says,
        "Motion only read as Permanent",
        expected =
            "MotionOnly at Moment { advancing: true, camera_moving: false, exporting: false }",
        check_three_states(&|s, m| checkers(
            if s == Checkerboard::MotionOnly {
                Checkerboard::Permanent
            } else {
                s
            },
            m
        ))
    );

    #[cfg(feature = "controls")]
    mod export_not_forced_off {
        use super::*;
        validation::negative_control!(
            checkerboard_three_state_each_state_checkers_when_the_contract_says,
            "an export waiting does not force it off",
            expected =
                "Permanent at Moment { advancing: true, camera_moving: false, exporting: true }",
            check_three_states(&|s, m| checkers(
                s,
                Moment {
                    exporting: false,
                    ..m
                }
            ))
        );
    }

    /// Two cells of a 4 × 4 quad's texels, one drawn whole and one from a quarter of the quad (an ancestor standing in),
    /// each texel's outcome detail its source texel: [`crate::quadtree::grid::behind_from`] puts a texel behind exactly
    /// where the source texel the picture copied there is off the phase. `ignore_part`, the control's, reads the second
    /// cell as drawn whole.
    fn check_behind(ignore_part: bool) {
        use crate::field::{Field, Outcome};
        use crate::field_service::Body;
        use crate::quadtree::grid::{assemble_from, behind_from, Grid};
        let n = 4;
        let grid = Grid {
            level: 1,
            first: [0, 0],
            across: [2, 1],
        };
        let body = Body::Outcomes {
            field: Field {
                size: [n, n],
                outcomes: (0..(n * n) as u32)
                    .map(|i| Outcome {
                        state: 0,
                        detail: i,
                    })
                    .collect(),
            },
            why: crate::field::FieldError::Pipeline(String::new()),
        };
        let uv = [[0.0, 0.0, 1.0, 1.0], [0.0, 0.0, 0.5, 0.5]];
        let checker = Checker::at(QUAD, [n; 2], 3);
        let picture = assemble_from(&grid, n, &[Some((&body, uv[0])), Some((&body, uv[1]))])
            .expect("a picture");
        let read = if ignore_part { uv[0] } else { uv[1] };
        let behind = behind_from(&grid, n, &[Some((checker, uv[0])), Some((checker, read))]);
        let Body::Outcomes { field, .. } = picture else {
            panic!("an outcomes picture")
        };
        for (t, o) in field.outcomes.iter().enumerate() {
            assert_eq!(
                behind[t],
                !checker.marches(o.detail as usize),
                "picture texel {t} (source texel {}) is behind where its source is not",
                o.detail
            );
        }
    }

    #[test]
    fn checkerboard_presented_a_texel_is_behind_where_its_source_texel_is() {
        check_behind(false);
    }

    validation::negative_control!(
        checkerboard_presented_a_texel_is_behind_where_its_source_texel_is,
        "the stand-in cell's part read as the whole quad",
        expected = "is behind where its source is not",
        check_behind(true)
    );
}
