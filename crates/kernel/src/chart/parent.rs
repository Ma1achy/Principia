//! A chart's parameters as words: how a registered chart is written by value and read back, bit for bit, which a saved
//! chart's definition (`engine::path::saved`) holds as its parent.
//!
//! **The parent's params** ([`ParentParams`]): each value field in declaration order, an enum as its index in
//! declaration order ([`Mapping`], [`ShapeMap`]), a body or other index as itself; each type-level parameter as a
//! code, ahead of the fields: a mixed axis's [`axis_code`] (its [`mixed::Coordinate`] and whether it is derived), an
//! energy axis's [`Quantity`] index; a wrapped chart's params where the wrapper's field is. The link selection a chart
//! is built for is never written: a saved chart carries no links; the links are `SimConfig`'s own group.

use super::burrau::{Burrau, EuclidPlane};
use super::burrau_acute::{BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz};
use super::construction::{HeldK, HeldLz, RestStart};
use super::energy::{Mapped, Mapping, Quantity};
use super::invariant::{Invariant, InvariantLE, InvariantLK};
use super::jacobi_ac::JacobiAc;
use super::latent::Latent;
use super::mass_simplex::MassSimplex;
use super::mixed;
use super::shape_sphere::{ShapeMap, ShapeSphere};
use super::side_ratio::SideRatio;
use super::suvakov_plane::SuvakovPlane;
use crate::generated::constants::SAVED_PARENT_WORDS;

/// The words a parent's params take ([`ParentParams`]): its form, then the longest params, the shape sphere's (the
/// register's `saved_parent_words`).
pub const PARAMS: usize = SAVED_PARENT_WORDS;

/// Which of the charts one registry name covers a parent is ([`ParentParams::FORM`]), its word the index in
/// declaration order: the entry's own chart, then the others that share its name ([`Chart::name`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Form {
    /// The registry entry's own chart.
    Own,
    /// The second: an invariant chart's [`Mapped`], `BurrauThetaLz`'s [`HeldK`], `Mixed`'s [`MixedEnergy`].
    ///
    /// [`MixedEnergy`]: super::physical::MixedEnergy
    Second,
    /// The third: `Mixed`'s [`MixedMassRatio`].
    ///
    /// [`MixedMassRatio`]: super::physical::MixedMassRatio
    Third,
}

/// A saved curved view: its parent, slice centre and tilt.
/// The words of a parent's params ([`ParentParams::write`]), in order.
pub struct Writer<'a> {
    words: &'a mut [f64],
    at: usize,
}

impl<'a> Writer<'a> {
    /// A writer over `words`, from the first.
    pub fn new(words: &'a mut [f64]) -> Self {
        Writer { words, at: 0 }
    }

    /// The value `x`, as it is.
    #[inline]
    pub fn put(&mut self, x: f64) {
        self.words[self.at] = x;
        self.at += 1;
    }

    /// Each of `xs`, in order.
    #[inline]
    pub fn all(&mut self, xs: &[f64]) {
        for &x in xs {
            self.put(x);
        }
    }

    /// The index or code `k`, as its double.
    #[inline]
    pub fn code(&mut self, k: u32) {
        self.put(f64::from(k));
    }

    /// The mapping's index in declaration order.
    #[inline]
    pub fn mapping(&mut self, m: Mapping) {
        self.code(m as u32);
    }
}

/// The words of a parent's params ([`ParentParams::read`]), in order.
pub struct Reader<'a> {
    words: &'a [f64],
    at: usize,
}

impl<'a> Reader<'a> {
    /// A reader over `words`, from the first.
    pub fn new(words: &'a [f64]) -> Self {
        Reader { words, at: 0 }
    }

    /// The next word; `None` past the last.
    #[inline]
    pub fn take(&mut self) -> Option<f64> {
        let x = *self.words.get(self.at)?;
        self.at += 1;
        Some(x)
    }

    /// The next `N` words.
    #[inline]
    pub fn array<const N: usize>(&mut self) -> Option<[f64; N]> {
        let mut out = [0.0; N];
        for x in &mut out {
            *x = self.take()?;
        }
        Some(out)
    }

    /// The next word as an index below `below`; `None` where it is not exactly one.
    #[inline]
    pub fn code(&mut self, below: u64) -> Option<u32> {
        index(self.take()?, below)
    }

    /// The next word, which must be the code `k`.
    #[inline]
    pub fn expect(&mut self, k: u32) -> Option<()> {
        (self.take()?.to_bits() == f64::from(k).to_bits()).then_some(())
    }

    /// The next word as a mapping.
    #[inline]
    pub fn mapping(&mut self) -> Option<Mapping> {
        Some(match self.code(2)? {
            0 => Mapping::Warped,
            _ => Mapping::Linear,
        })
    }

    /// Whether every word left is `+0`.
    #[inline]
    pub fn rest_zero(&self) -> bool {
        self.words[self.at..].iter().all(|w| w.to_bits() == 0)
    }
}

/// A saved curved chart's parent, by value (the module's note): its params as words, in the
/// layout the module's note gives, and back. Every chart a saved chart can have as its parent has it, and each chart a parent wraps.
pub trait ParentParams: Sized {
    /// Which of its registry entry's charts the parent is: the charts that share a name ([`Chart::name`]) have
    /// distinct forms.
    const FORM: Form = Form::Own;
    /// The params, in order ([`params_len`] words).
    fn write(&self, words: &mut Writer<'_>);
    /// The chart [`ParentParams::write`] wrote; `None` where the words are not its params.
    fn read(words: &mut Reader<'_>) -> Option<Self>;
}

/// The code of the mixed axis `Q`: its [`mixed::Coordinate`]'s index, plus 8 for a derived quantity.
pub fn axis_code<Q: mixed::Quantity>() -> u32 {
    Q::COORDINATE as u32 + if Q::DERIVED { 8 } else { 0 }
}

/// The code of the physical quantity `q`: its index in declaration order ([`Quantity::ALL`]).
pub fn quantity_code(q: Quantity) -> u32 {
    q as u32
}

/// `parent`'s form and params, as [`Curved::params`] holds them. Panics where they pass [`PARAMS`] words, which no
/// parent's do (`saved_chart_parent_round_trip`).
pub fn params_of<C: ParentParams>(parent: &C) -> [f64; PARAMS] {
    let mut words = [0.0; PARAMS];
    let mut writer = Writer {
        words: &mut words,
        at: 0,
    };
    writer.code(C::FORM as u32);
    parent.write(&mut writer);
    words
}

/// The words `parent`'s params take, its form not counted ([`ParentParams::write`]). Panics where they pass
/// [`PARAMS`] words, as [`Saved::curved`] would.
pub fn params_len<C: ParentParams>(parent: &C) -> usize {
    let mut words = [0.0; PARAMS];
    let mut writer = Writer {
        words: &mut words,
        at: 0,
    };
    parent.write(&mut writer);
    writer.at
}

/// The latent chart is never a curved parent, saving as an oblique chart (a saved latent view is the oblique chart, never a curved parent): it writes
/// nothing and reads as `None`.
impl ParentParams for Latent<f64> {
    fn write(&self, _: &mut Writer<'_>) {}
    fn read(_: &mut Reader<'_>) -> Option<Self> {
        None
    }
}

/// `map`, `n₀`, `e₁`, `e₂`, `scale`, `inertia`, `phase`, `z_mass`, `z_mom`.
impl ParentParams for ShapeSphere<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.code(self.map as u32);
        for v in [&self.n0, &self.e1, &self.e2] {
            w.all(v);
        }
        w.all(&[self.scale, self.inertia, self.phase]);
        w.all(&self.z_mass);
        w.all(&self.z_mom);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        let map = match r.code(2)? {
            0 => ShapeMap::Spherical,
            _ => ShapeMap::Exponential,
        };
        Some(ShapeSphere {
            map,
            n0: r.array()?,
            e1: r.array()?,
            e2: r.array()?,
            scale: r.take()?,
            inertia: r.take()?,
            phase: r.take()?,
            z_mass: r.array()?,
            z_mom: r.array()?,
        })
    }
}

/// `z_cfg`, `z_mass`, `k_max`, `γ_K`.
impl ParentParams for Invariant<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.z_cfg);
        w.all(&self.z_mass);
        w.all(&[self.k_max, self.gamma_k]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(Invariant {
            z_cfg: r.array()?,
            z_mass: r.array()?,
            k_max: r.take()?,
            gamma_k: r.take()?,
        })
    }
}

/// The invariant charts: their [`Invariant`]'s.
macro_rules! invariant_params {
    ($($chart:ident),*) => {$(
        impl ParentParams for $chart<f64> {
            fn write(&self, w: &mut Writer<'_>) {
                self.0.write(w);
            }
            fn read(r: &mut Reader<'_>) -> Option<Self> {
                Invariant::read(r).map($chart)
            }
        }
    )*};
}

invariant_params!(InvariantLE, InvariantLK);

/// The chart's, then each axis's mapping. The second form: the mapped chart shares its chart's name. The link
/// selection `S` is not written: a saved chart carries no links.
impl<C: ParentParams, S> ParentParams for Mapped<C, S> {
    const FORM: Form = Form::Second;
    fn write(&self, w: &mut Writer<'_>) {
        self.chart.write(w);
        w.mapping(self.mapping[0]);
        w.mapping(self.mapping[1]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        let chart = C::read(r)?;
        Some(Mapped::new(chart, [r.mapping()?, r.mapping()?]))
    }
}

/// `θ_range`, `K`, `λ_L`.
impl ParentParams for BurrauThetaLz<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.theta_range);
        w.all(&[self.k, self.lz_fraction]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(BurrauThetaLz {
            theta_range: r.array()?,
            k: r.take()?,
            lz_fraction: r.take()?,
        })
    }
}

/// The chart's, `K_max`, `γ_K`, the mapping. The second form: it shares `BurrauThetaLz`'s name.
impl ParentParams for HeldK<f64> {
    const FORM: Form = Form::Second;
    fn write(&self, w: &mut Writer<'_>) {
        self.chart.write(w);
        w.all(&[self.k_max, self.gamma_k]);
        w.mapping(self.mapping);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(HeldK {
            chart: BurrauThetaLz::read(r)?,
            k_max: r.take()?,
            gamma_k: r.take()?,
            mapping: r.mapping()?,
        })
    }
}

/// `ν_range`, `K_max`, `γ_K`.
impl ParentParams for Burrau<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.nu_range);
        w.all(&[self.k_max, self.gamma_k]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(Burrau {
            nu_range: r.array()?,
            k_max: r.take()?,
            gamma_k: r.take()?,
        })
    }
}

/// `θ_range`, `K_max`, `γ_K`.
impl ParentParams for BurrauThetaK<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.theta_range);
        w.all(&[self.k_max, self.gamma_k]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(BurrauThetaK {
            theta_range: r.array()?,
            k_max: r.take()?,
            gamma_k: r.take()?,
        })
    }
}

/// The chart's, the held `L_z`, the mapping.
impl<C: ParentParams> ParentParams for HeldLz<C, f64> {
    fn write(&self, w: &mut Writer<'_>) {
        self.chart.write(w);
        w.put(self.lz);
        w.mapping(self.mapping);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(HeldLz {
            chart: C::read(r)?,
            lz: r.take()?,
            mapping: r.mapping()?,
        })
    }
}

/// `ν₀`, `ε_m`.
impl ParentParams for MassSimplex<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&[self.nu0, self.eps_m]);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(MassSimplex {
            nu0: r.take()?,
            eps_m: r.take()?,
        })
    }
}

/// `L`, the window's centre and half-widths.
impl ParentParams for JacobiAc<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.put(self.l);
        w.all(&self.centre);
        w.all(&self.half);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(JacobiAc {
            l: r.take()?,
            centre: r.array()?,
            half: r.array()?,
        })
    }
}

/// `m₃`, the window's centre and half-widths.
impl ParentParams for SuvakovPlane<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.put(self.m3);
        w.all(&self.centre);
        w.all(&self.half);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(SuvakovPlane {
            m3: r.take()?,
            centre: r.array()?,
            half: r.array()?,
        })
    }
}

/// The masses, the window's centre and half-widths.
impl ParentParams for SideRatio<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.m);
        w.all(&self.centre);
        w.all(&self.half);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(SideRatio {
            m: r.array()?,
            centre: r.array()?,
            half: r.array()?,
        })
    }
}

/// `m_range`, `ν_range`.
impl ParentParams for EuclidPlane<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.m_range);
        w.all(&self.nu_range);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(EuclidPlane {
            m_range: r.array()?,
            nu_range: r.array()?,
        })
    }
}

/// `θ_range`, `m_target`.
impl ParentParams for BurrauThetaDeltaM<f64> {
    fn write(&self, w: &mut Writer<'_>) {
        w.all(&self.theta_range);
        w.all(&self.m_target);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(BurrauThetaDeltaM {
            theta_range: r.array()?,
            m_target: r.array()?,
        })
    }
}

/// The chart's, `z_mom`.
impl<C: ParentParams> ParentParams for RestStart<C, f64> {
    fn write(&self, w: &mut Writer<'_>) {
        self.chart.write(w);
        w.all(&self.z_mom);
    }
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(RestStart {
            chart: C::read(r)?,
            z_mom: r.array()?,
        })
    }
}

/// The index `x` writes, below `below`: `None` unless `x` is exactly the double of a `u32` below it.
pub fn index(x: f64, below: u64) -> Option<u32> {
    let k = x as u32;
    (f64::from(k).to_bits() == x.to_bits() && u64::from(k) < below).then_some(k)
}
