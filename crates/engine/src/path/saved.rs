//! Saved charts: "Save view as chart" commits the current view as a chart of its own ([`super::Map::Saved`]).
//!
//! **A latent view** ([`Saved::Oblique`]) is saved as the oblique chart `(z₀, q₁, q₂)`, the stored vectors exactly as
//! the view held them, never re-orthonormalised (under Lean each axis the pair may be skewed, and is kept so), its axes
//! affine: reopened, it is the [`Latent`] chart on those vectors, so it decodes the saved view bit for bit.
//!
//! **A curved view** ([`Saved::Curved`], [`Curved`]) is saved as its parent chart, its id and params: its registry id,
//! and the chart value by value, the hidden coordinates' values at the slice centre among its params
//! ([`ParentParams`]), so the definition alone decodes the view; its centre `s` in the parent's own parameters and its
//! tilt, the stored angles, targets and map with the targets' slider spans; `R` is recomputed from them
//! ([`TiltSpec::columns`]).
//!
//! **The serialisation** ([`Saved::to_words`], [`Saved::from_words`]): the definition as [`WORDS`] doubles, by value,
//! so it reads back bit for bit; a saved chart carries no links. The words: the kind (2 oblique, 3 curved), then `z₀`,
//! `q₁`, `q₂` for an oblique chart, the rest `+0`; or, for a curved one, the parent's registry index, `s`, `τ₁`, `τ₂`,
//! the map (0 Tip as sheet, 1 Lean each axis), `X`, `Y` and the two spans, then the parent's [`PARAMS`] words
//! ([`ParentParams`]): its form, which of its registry entry's charts it is, then its params, the rest `+0`. A word
//! list that is not one of these, or holds a non-finite value, reads as `None`; params that are not the named parent's
//! are refused on reading the parent ([`Curved::parent`]). Kinds 0 and 1 are unassigned.

use kernel::chart::parent::{index, params_of, ParentParams, Reader, PARAMS};
use kernel::chart::{Chart, Latent, REGISTRY};
use kernel::generated::constants::{SAVED_HEADER_WORDS, SAVED_OBLIQUE_WORDS};

use super::tilt::TiltSpec;
use crate::contract::sim_config::TiltMap;

/// The words of a curved chart's header: the kind, the parent's index, `s`, `τ₁`, `τ₂`, the map, `X`, `Y`, the spans
/// (the register's `saved_header_words`).
const HEADER: usize = SAVED_HEADER_WORDS;

/// The length of a saved chart's serialisation, in doubles: a curved chart's header and its parent's params, longer
/// than the kind and the oblique chart's 24.
pub const WORDS: usize = HEADER + PARAMS;

/// An oblique chart's words: the kind and `z₀`, `q₁`, `q₂` (the register's `saved_oblique_words`).
const OBLIQUE_WORDS: usize = SAVED_OBLIQUE_WORDS;

const _: () = assert!(OBLIQUE_WORDS <= WORDS);

/// A saved chart's kind, its word the index in declaration order (the module's note).
#[derive(Clone, Copy)]
#[repr(u32)]
enum Kind {
    /// An oblique chart.
    Oblique = 2,
    /// A curved chart.
    Curved,
}

impl Kind {
    /// The kind's word.
    #[inline]
    fn word(self) -> f64 {
        f64::from(self as u32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curved {
    /// The parent chart's index in [`REGISTRY`].
    pub parent: u32,
    /// The view's centre `s` in the parent's own parameters.
    pub centre: [f64; 2],
    /// The saved tilt: the stored angles, the map and the targets.
    pub tilt: TiltSpec,
    /// The targets' slider spans.
    pub span: [f64; 2],
    /// The parent chart by value ([`ParentParams`]): its form, then its params, the rest `+0`.
    pub params: [f64; PARAMS],
}

/// A saved chart's definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saved {
    /// A latent view, as the oblique chart `(z₀, q₁, q₂)`, the stored vectors exactly.
    Oblique(Latent<f64>),
    /// A curved view.
    Curved(Curved),
}

impl Saved {
    /// The latent view `view` saved as an oblique chart: its vectors as they are.
    pub fn latent(view: &Latent<f64>) -> Self {
        Saved::Oblique(*view)
    }

    /// The view of `parent` under `tilt` about `centre`, the targets' spans `span`, saved, `parent` by value
    /// ([`ParentParams`]); `None` where `parent` is the latent chart, which saves as an oblique one, or is not in the
    /// registry.
    pub fn curved<C: Chart + ParentParams>(
        parent: &C,
        tilt: TiltSpec,
        centre: [f64; 2],
        span: [f64; 2],
    ) -> Option<Self> {
        let index = REGISTRY.iter().position(|name| *name == parent.name())?;
        (parent.name() != REGISTRY[0]).then_some(Saved::Curved(Curved {
            parent: index as u32,
            centre,
            tilt,
            span,
            params: params_of(parent),
        }))
    }

    /// The oblique chart, reopened: the latent chart on the stored vectors; `None` for a curved one.
    pub fn oblique(&self) -> Option<Latent<f64>> {
        match self {
            Saved::Oblique(chart) => Some(*chart),
            Saved::Curved(_) => None,
        }
    }

    /// The definition as [`WORDS`] doubles (the module's note).
    pub fn to_words(&self) -> [f64; WORDS] {
        let mut words = [0.0; WORDS];
        match self {
            Saved::Oblique(chart) => {
                words[0] = Kind::Oblique.word();
                let vectors = chart.z0.iter().chain(&chart.q1).chain(&chart.q2);
                for (word, value) in words[1..].iter_mut().zip(vectors) {
                    *word = *value;
                }
            }
            Saved::Curved(c) => words = c.words(),
        }
        words
    }

    /// The definition [`Saved::to_words`] wrote, bit for bit; `None` where `words` is no definition: an unknown kind,
    /// a parent outside the registry or the latent chart, a map, target or form that is no index, a non-finite value,
    /// or an oblique chart's padding word other than `+0`. A curved chart's params are read on [`Curved::parent`].
    pub fn from_words(words: &[f64; WORDS]) -> Option<Self> {
        if !words.iter().all(|w| w.is_finite()) {
            return None;
        }
        let kind = words[0].to_bits();
        if kind == Kind::Oblique.word().to_bits()
            && words[OBLIQUE_WORDS..].iter().all(|w| w.to_bits() == 0)
        {
            let mut v = [[0.0; 8]; 3];
            for (k, vector) in v.iter_mut().enumerate() {
                vector.copy_from_slice(&words[1 + 8 * k..9 + 8 * k]);
            }
            Some(Saved::Oblique(Latent {
                z0: v[0],
                q1: v[1],
                q2: v[2],
            }))
        } else if kind == Kind::Curved.word().to_bits() {
            let any = u64::from(u32::MAX) + 1;
            index(words[HEADER], any)?;
            let mut params = [0.0; PARAMS];
            params.copy_from_slice(&words[HEADER..]);
            let parent = index(words[1], REGISTRY.len() as u64).filter(|&p| p != 0)?;
            let map = map_of(words[6])?;
            Some(Saved::Curved(Curved {
                parent,
                centre: [words[2], words[3]],
                tilt: TiltSpec {
                    tau1: words[4],
                    tau2: words[5],
                    map,
                    x: index(words[7], any)?,
                    y: index(words[8], any)?,
                },
                span: [words[9], words[10]],
                params,
            }))
        } else {
            None
        }
    }
}

/// A tilt map's word: 0 Tip as sheet, 1 Lean each axis.
fn map_word(map: TiltMap) -> f64 {
    match map {
        TiltMap::Sheet => 0.0,
        TiltMap::Lean => 1.0,
    }
}

/// The tilt map `x` writes; `None` where it is neither word.
fn map_of(x: f64) -> Option<TiltMap> {
    Some(match index(x, 2)? {
        0 => TiltMap::Sheet,
        _ => TiltMap::Lean,
    })
}

impl Curved {
    /// The head record of a curved chart.
    fn words(&self) -> [f64; WORDS] {
        let c = self;
        let mut words = [0.0; WORDS];
        let fields = [
            Kind::Curved.word(),
            f64::from(c.parent),
            c.centre[0],
            c.centre[1],
            c.tilt.tau1,
            c.tilt.tau2,
            map_word(c.tilt.map),
            f64::from(c.tilt.x),
            f64::from(c.tilt.y),
            c.span[0],
            c.span[1],
        ];
        words[..HEADER].copy_from_slice(&fields);
        words[HEADER..].copy_from_slice(&c.params);
        words
    }

    /// The parent, from the definition alone ([`Curved::params`]); `None` where `C` is not the saved parent: another
    /// registry entry or another of its charts, or words that are not `C`'s params.
    pub fn parent<C: Chart + ParentParams>(&self) -> Option<C> {
        let mut words = Reader::new(&self.params);
        words.expect(C::FORM as u32)?;
        let chart = C::read(&mut words)?;
        let named = REGISTRY.get(self.parent as usize) == Some(&chart.name());
        (named && words.rest_zero()).then_some(chart)
    }
}
