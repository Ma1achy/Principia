//! The coarse cover of a blend (design `principia_chart_composition.md` § 17.12): a path between two views runs live
//! like a tilt, coarse in motion and refining at rest, with no baked pair. Every chart is evaluated on the CPU in f64,
//! so a blend's cover is its [`Blend::decode`] at each sample's address, narrowed once and written as the forward
//! table the integrator reads ([`crate::forward_table`]); one entry serves any pair of ends, and a nested blend is its
//! ends' recursion.
//!
//! **A blank pixel** (an end with no state there) has no start: its record is zeroed and its mask bit is set, so the
//! integrator is told it is not a system rather than given one. Don't write a placeholder state and rely on the
//! integrator to fail on it: a zero state is a valid collision, and would be coloured as one.
//!
//! **The work on threads** is [`crate::forward_table::build_with`]'s: the words are bitwise the per-sample evaluation's
//! whatever the thread count.

use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicU8, Ordering};

use kernel::decode::Ic;

use crate::forward_table::build_with;
use crate::path::blend::{Blend, Flags, Leaves, Pixel};
use crate::path::PathError;

/// One bit of a pixel's mask byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Bit {
    /// No system.
    Blank = 1,
    /// The shape took the great circle's antipodal tie, a declared seam.
    AntipodalTie = 2,
    /// The masses were held at the guard.
    M01Held = 4,
}

impl Bit {
    /// Whether `mask` has this bit set.
    pub fn is_in(self, mask: u8) -> bool {
        mask & self as u8 != 0
    }
}

/// The mask byte of a system with `flags`.
pub(crate) fn bits(flags: Flags) -> u8 {
    (u8::from(flags.antipodal_tie) * Bit::AntipodalTie as u8)
        | (u8::from(flags.m01_held) * Bit::M01Held as u8)
}

/// A blend's cover: the forward table and each pixel's mask byte.
#[derive(Clone, Debug, PartialEq)]
pub struct Cover {
    /// Samples across and up.
    pub size: [usize; 2],
    /// The forward table: `ic_words` words a sample, row by row from the bottom left.
    pub words: Vec<u32>,
    /// Each sample's mask: a [`Bit`] set.
    pub mask: Vec<u8>,
}

/// The address of sample `i` of a `size` cover: the centre of its cell of `[0, 1]²`.
pub fn address(size: [usize; 2], i: usize) -> [f64; 2] {
    [
        ((i % size[0]) as f64 + 0.5) / size[0] as f64,
        ((i / size[0]) as f64 + 0.5) / size[1] as f64,
    ]
}

/// The cover of `blend` at `size` samples on `threads` threads, `leaves` evaluating its ends. The error of the lowest
/// failing sample, where one fails.
pub fn cover<L: Leaves + Sync>(
    blend: &Blend,
    leaves: &L,
    size: [usize; 2],
    threads: NonZeroUsize,
) -> Result<Cover, PathError> {
    cover_at(blend, leaves, size, threads, |i| address(size, i))
}

/// [`cover`] with sample `i` at the address `at(i)`.
pub(crate) fn cover_at<L: Leaves + Sync>(
    blend: &Blend,
    leaves: &L,
    size: [usize; 2],
    threads: NonZeroUsize,
    at: impl Fn(usize) -> [f64; 2] + Sync,
) -> Result<Cover, PathError> {
    let n = size[0] * size[1];
    let mask: Vec<AtomicU8> = (0..n).map(|_| AtomicU8::new(0)).collect();
    let zero = Ic {
        m: [0.0; 3],
        r: [[0.0; 2]; 3],
        p: [[0.0; 2]; 3],
    };
    let words = build_with(n, threads, |i| -> Result<Ic<f64>, PathError> {
        Ok(match blend.decode(leaves, at(i))? {
            Pixel::State { decoded, flags } => {
                mask[i].store(bits(flags), Ordering::Relaxed);
                decoded.ic
            }
            Pixel::Blank(_) => {
                mask[i].store(Bit::Blank as u8, Ordering::Relaxed);
                zero
            }
        })
    })?;
    Ok(Cover {
        size,
        words,
        mask: mask.into_iter().map(AtomicU8::into_inner).collect(),
    })
}
