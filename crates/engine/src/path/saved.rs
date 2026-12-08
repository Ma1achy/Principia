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
//! ([`ParentParams`]): its form, which of its registry entry's charts it is, then its params, the rest `+0`; then the
//! later levels of a chart saved again, [`SAVED_LEVEL_WORDS`] each: present (0 or 1, a later one only after an earlier
//! one), `τ₁`, `τ₂`, the map, `X`, `Y`, the two spans and the centre, all `+0` where absent. A word
//! list that is not one of these, or holds a non-finite value, reads as `None`; params that are not the named parent's
//! are refused on reading the parent ([`Curved::parent`]). Kinds 0 and 1 are unassigned.

use kernel::chart::parent::{index, params_of, ParentParams, Reader, PARAMS};
use kernel::chart::{Chart, Latent, REGISTRY};
use kernel::generated::constants::{
    SAVED_AGAIN_LEVELS, SAVED_HEADER_WORDS, SAVED_LEVEL_WORDS, SAVED_OBLIQUE_WORDS,
};

use super::tilt::TiltSpec;
use crate::contract::sim_config::TiltMap;

/// The words of a curved chart's header: the kind, the parent's index, `s`, `τ₁`, `τ₂`, the map, `X`, `Y`, the spans
/// (the register's `saved_header_words`).
const HEADER: usize = SAVED_HEADER_WORDS;

/// The words of the later levels `R′`, `R″` of a curved chart saved again, after the parent's params.
const AGAIN_WORDS: usize = SAVED_AGAIN_LEVELS * SAVED_LEVEL_WORDS;

/// The length of a saved chart's serialisation, in doubles: a curved chart's header, its parent's params and its later
/// levels, longer than the kind and the oblique chart's 24.
pub const WORDS: usize = HEADER + PARAMS + AGAIN_WORDS;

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

/// One saved tilt of a chain: the stored tilt, the point of the saved chart's window it turns about and the targets'
/// slider spans.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// The saved tilt: the stored angles, targets and map.
    pub tilt: TiltSpec,
    /// The point of its window the tilt turns about, in the coordinates of the chart it tilts.
    pub centre: [f64; 2],
    /// The targets' slider spans.
    pub span: [f64; 2],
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
    /// The later levels `R′`, `R″` of a chart saved again, in order; a present level follows a present one.
    pub again: [Option<Level>; SAVED_AGAIN_LEVELS],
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
            again: [None; SAVED_AGAIN_LEVELS],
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
            params.copy_from_slice(&words[HEADER..HEADER + PARAMS]);
            let again = read_again(&words[HEADER + PARAMS..])?;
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
                again,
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
        words[HEADER..HEADER + PARAMS].copy_from_slice(&c.params);
        let later = &mut words[HEADER + PARAMS..];
        for (block, level) in later.chunks_exact_mut(SAVED_LEVEL_WORDS).zip(&c.again) {
            if let Some(l) = level {
                block.copy_from_slice(&level_words(l));
            }
        }
        words
    }

    /// Every level of the chain, outermost on the parent first: the saved tilt, then each later one.
    pub fn levels(&self) -> Vec<Level> {
        let first = Level {
            tilt: self.tilt,
            centre: self.centre,
            span: self.span,
        };
        std::iter::once(first)
            .chain(self.again.iter().flatten().copied())
            .collect()
    }

    /// This chart saved again with `level` as its next tilt, the chain `R·R′·R″`; `None` where the chain is full.
    pub fn saved_again(&self, level: Level) -> Option<Self> {
        let at = self.again.iter().position(Option::is_none)?;
        let mut next = *self;
        next.again[at] = Some(level);
        Some(next)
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

/// A later level's words: present, `τ₁`, `τ₂`, the map, `X`, `Y`, the spans, the centre.
fn level_words(l: &Level) -> [f64; SAVED_LEVEL_WORDS] {
    let mut words = [0.0; SAVED_LEVEL_WORDS];
    let fields = [
        1.0,
        l.tilt.tau1,
        l.tilt.tau2,
        map_word(l.tilt.map),
        f64::from(l.tilt.x),
        f64::from(l.tilt.y),
        l.span[0],
        l.span[1],
        l.centre[0],
        l.centre[1],
    ];
    words[..fields.len()].copy_from_slice(&fields);
    words
}

/// The later levels `words` write; `None` where a block is neither absent (all `+0`) nor a level, or a level follows
/// an absent one.
fn read_again(words: &[f64]) -> Option<[Option<Level>; SAVED_AGAIN_LEVELS]> {
    let any = u64::from(u32::MAX) + 1;
    let mut again = [None; SAVED_AGAIN_LEVELS];
    let mut gap = false;
    for (slot, block) in again.iter_mut().zip(words.chunks_exact(SAVED_LEVEL_WORDS)) {
        match block[0].to_bits() {
            0 => {
                gap = true;
                block.iter().all(|w| w.to_bits() == 0).then_some(())?;
            }
            bits if bits == 1.0_f64.to_bits() && !gap => {
                *slot = Some(Level {
                    tilt: TiltSpec {
                        tau1: block[1],
                        tau2: block[2],
                        map: map_of(block[3])?,
                        x: index(block[4], any)?,
                        y: index(block[5], any)?,
                    },
                    span: [block[6], block[7]],
                    centre: [block[8], block[9]],
                });
            }
            _ => return None,
        }
    }
    Some(again)
}
