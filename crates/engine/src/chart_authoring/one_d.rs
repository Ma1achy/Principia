//! The 1D chart (design `principia_chart_composition.md` § 10.1; chart_decoder_contract Part 5, annotation axes): one
//! swept axis and one annotation axis, as the Euclid plane has it. It is a 1-swept family rendered in 2D, well-posed as
//! 1 + 7, labelled `1-swept family`, and it admits statistics per value along the swept axis only
//! (`kernel::chart::admit_statistic`).
//!
//! **It lowers as its 2D twin does.** [`OneD`] wraps the chart the two axes build and holds the annotation coordinate
//! at one value before the twin's `Φ`, its validation and its decode: the coordinate is unread, so every point of a line
//! across the annotation axis is one system, and the twin's pair is used as it is, with no registry pair of its own.
//!
//! **The descriptor.** The twin's, with the annotation axis replaced by [`AxisDescriptor::annotation`] and the DOF
//! that axis wrote moved into the slice, held where the held coordinate puts them. The validator then counts it as any
//! other chart, so `swept()` is 1 and `frozen()` 7 because the check says so, not because this module does.

use kernel::chart::{Axis, Chart, ChartOut, Float, LzHold, ValidationResult};
use kernel::decode::Decoded;
use kernel::generated::links::{LinkParams, LinkReal, Selection};
use kernel::payload::PayloadReal;

use super::axis::{blocks, dof, AxisDescriptor, AxisKind};
use super::descriptor::{Authored, ChartDescriptor, Convention, Coupling, Frozen};

/// The 1D chart: the twin `C`, its `annotation` axis held at `held` (the module's note).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OneD<C: Chart> {
    /// The 2D chart the two axes build.
    pub twin: C,
    /// The axis that is annotation-only.
    pub annotation: Axis,
    /// The chart coordinate the annotation axis is held at.
    pub held: C::Param,
}

impl<C: Chart> OneD<C> {
    /// The twin's chart point for `(u, v)`: the annotation coordinate replaced by the held value, the swept one kept.
    pub fn point<R: From<C::Param>>(&self, u: R, v: R) -> (R, R) {
        match self.annotation {
            Axis::Horizontal => (R::from(self.held), v),
            Axis::Vertical => (u, R::from(self.held)),
        }
    }

    /// The swept axis.
    pub fn swept(&self) -> Axis {
        match self.annotation {
            Axis::Horizontal => Axis::Vertical,
            Axis::Vertical => Axis::Horizontal,
        }
    }
}

impl<C: Chart> Chart for OneD<C>
where
    f64: From<C::Param>,
{
    type Param = C::Param;

    fn map<F: Float + From<Self::Param>>(&self, u: F, v: F) -> ChartOut<F> {
        let (u, v) = self.point(u, v);
        self.twin.map(u, v)
    }

    fn forbids_energy_normalisation(&self) -> bool {
        self.twin.forbids_energy_normalisation()
    }

    fn lz_hold(&self) -> LzHold {
        self.twin.lz_hold()
    }

    fn name(&self) -> &str {
        self.twin.name()
    }

    fn axis_extension(&self) -> [kernel::chart::energy::Sides; 2] {
        self.twin.axis_extension()
    }

    fn requires_per_pixel_mass(&self) -> bool {
        self.twin.requires_per_pixel_mass()
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let (u, v) = self.point(u, v);
        self.twin.phi_finite(u, v)
    }

    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        self.validate_params(u, v, &LinkParams::DEFAULT)
    }

    fn validate_params(&self, u: f64, v: f64, p: &LinkParams<f64>) -> ValidationResult {
        let (u, v) = self.point(u, v);
        self.twin.validate_params(u, v, p)
    }

    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<Self::Param>,
    {
        let (u, v) = self.point(u, v);
        self.twin.decode::<S, R>(u, v)
    }

    fn decode_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<Self::Param>,
    {
        let (u, v) = self.point(u, v);
        self.twin.decode_params::<S, R>(u, v, p)
    }
}

impl<C> Authored for OneD<C>
where
    C: Authored,
    f64: From<C::Param>,
{
    /// The twin's descriptor with the annotation axis made annotation-only and its DOF held (the module's note).
    fn descriptor(&self) -> ChartDescriptor {
        let mut d = self.twin.descriptor();
        let k = match self.annotation {
            Axis::Horizontal => 0,
            Axis::Vertical => 1,
        };
        let gone = d.axes[k];
        d.axes[k] = AxisDescriptor::annotation(gone.name());
        d.annotation = true;
        d.slice.extend(held_by(&gone));
        if let Some(r) = gone.residual().filter(|r| r.pins > 0) {
            for block in blocks(gone.touches()) {
                d.conventions.push(Convention {
                    block,
                    pins: r.pins,
                    statement: r.statement,
                });
            }
        }
        if gone.kind() == Some(AxisKind::CoupledCurve) {
            d.coupling = Coupling::none();
        }
        d
    }
}

/// What the slice holds in place of the axis `gone`: the DOF it wrote, at the value the held coordinate gives them.
fn held_by(gone: &AxisDescriptor) -> Vec<Frozen> {
    match gone.kind() {
        None => vec![],
        // A latent direction writes one DOF across its blocks; a curve every DOF of the blocks it ties.
        Some(AxisKind::RawLatent) => vec![Frozen::Complement {
            touches: gone.touches(),
            dof: 1,
        }],
        Some(AxisKind::CoupledCurve) => vec![Frozen::Complement {
            touches: gone.touches(),
            dof: dof(gone.touches()),
        }],
        Some(AxisKind::DerivedInBlock | AxisKind::CrossBlockInvariant) => blocks(gone.touches())
            .map(|block| Frozen::Held {
                quantity: gone.name(),
                block,
                dof: 1,
            })
            .collect(),
    }
}
