//! A patched quad's samples: `x = x₀ + J_D·δ`, summed in f64 and narrowed once into the record an exact sample has.
//!
//! `δ` comes from the sample's index and the quad's half-width, never from `uv − c`: at depth `uv` has rounded to the
//! spacing of f64 at the centre, and the subtraction gives that rounding back.

use std::convert::Infallible;
use std::num::NonZeroUsize;

use kernel::stage::decode::{descriptor_words, tag, write_descriptor, DecodeOut};

use super::linearise::{components, from_components, Linearised};
use crate::decode_dispatch::Words;
use crate::field::record::narrow_descriptor;
use crate::forward_table::build_with;

/// Sample `i`'s offset from the centre of a quad of `size` samples and half-widths `half`: `h·(2t − 1)`, `t = (x + ½)/w`,
/// rows from the bottom up, as `first_slice::Quad::at` places the exact sample.
pub fn delta(half: [f64; 2], size: [usize; 2], i: usize) -> [f64; 2] {
    delta_at(half, size, i, [0.0; 2])
}

/// [`delta`] of the sample's copy `off` footprints from its centre (`field::ensemble::offset`).
pub fn delta_at(half: [f64; 2], size: [usize; 2], i: usize, off: [f64; 2]) -> [f64; 2] {
    let at = [i % size[0], i / size[0]];
    [0, 1].map(|k| half[k] * (2.0 * ((at[k] as f64 + 0.5 + off[k]) / size[k] as f64) - 1.0))
}

impl Linearised {
    /// The start at offset `d` from the centre, with the centre's descriptor and tag. A component the offset does not
    /// move is the centre's own: `-0 + 0` is `+0`, so the sum would change the sign of a zero in part of the quad.
    pub fn at(&self, d: [f64; 2]) -> DecodeOut<f64> {
        let x0 = components(&self.centre.ic);
        let [du, dv] = &self.slopes;
        let x = core::array::from_fn(|k| {
            let moved = du[k] * d[0] + dv[k] * d[1];
            if moved == 0.0 {
                x0[k]
            } else {
                x0[k] + moved
            }
        });
        DecodeOut {
            ic: from_components(&x),
            ..self.centre
        }
    }
}

/// The records of a patched quad of `size` samples on `threads` threads, in the layout the exact decode writes. Every
/// sample has the centre's tag and descriptor.
pub fn table(patch: &Linearised, size: [usize; 2], threads: NonZeroUsize) -> Words {
    let samples = size[0] * size[1];
    let ic = match build_with(samples, threads, |i| {
        Ok::<_, Infallible>(patch.at(delta(patch.half, size, i)).ic)
    }) {
        Ok(ic) => ic,
        Err(never) => match never {},
    };
    let mut descriptor = vec![0; descriptor_words()];
    write_descriptor(
        &mut descriptor,
        0,
        &narrow_descriptor(&patch.centre.descriptor),
    );
    Words {
        ic,
        tags: vec![tag(patch.centre.degenerate); samples],
        descriptors: descriptor.repeat(samples),
    }
}
