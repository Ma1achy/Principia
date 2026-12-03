//! The scattering chart's four axes as registry rows (design § 3.2; definitions in [`super::super::scattering`]):
//! `v_∞/v_crit`, `b/b_max`, the binary's phase at the single's pericentre passage and its orientation. Bodies 0 and 1 are
//! the binary, body 2 the single. A row reads the start a state is ([`read`]) and its inverse rebuilds the state from
//! that start with one number replaced, the masses, the binary and the single's distance held, so the whole
//! configuration and momentum are rewritten: kind 4. A state that is no binary and a single on a hyperbola has no value
//! (NaN) and no inverse.
//!
//! The orientation of a circular binary is no number: its inverse refuses, and its forward reads 0.

use super::super::axis::AxisKind;
use super::super::scattering::{read, Params, Reading};
use super::{base, no_slope, Extension, Inverse, Row, Scale};
use kernel::chart::BlockTouch;
use kernel::decode::Ic;

const SHAPE_AND_MOMENTUM: BlockTouch = BlockTouch {
    config: true,
    momentum: true,
    mass: false,
};

fn value(ic: &Ic<f64>, f: fn(&Params) -> f64) -> f64 {
    read(ic).map_or(f64::NAN, |r| f(&r.params))
}

fn set(ic: &Ic<f64>, f: impl FnOnce(&mut Params)) -> Option<Ic<f64>> {
    let Reading {
        mut params,
        setup,
        distance,
    } = read(ic)?;
    f(&mut params);
    setup.decode_at(params, distance).ok()
}

fn v_inf(ic: &Ic<f64>) -> f64 {
    value(ic, |p| p.v_inf)
}
fn set_v_inf(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set(ic, |p| p.v_inf = x)
}
fn impact(ic: &Ic<f64>) -> f64 {
    value(ic, |p| p.b)
}
fn set_impact(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set(ic, |p| p.b = x)
}
fn phase(ic: &Ic<f64>) -> f64 {
    value(ic, |p| p.phase)
}
fn set_phase(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set(ic, |p| p.phase = x)
}
fn orientation(ic: &Ic<f64>) -> f64 {
    value(ic, |p| p.orientation)
}
fn set_orientation(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (read(ic)?.setup.e > 0.0).then_some(())?;
    set(ic, |p| p.orientation = x)
}

const HOLDS: &str = "the masses, the binary's elements and the single's distance from its centre of mass; the other \
three scattering numbers";

const fn axis(name: &'static str, f: super::Forward, i: super::Invert) -> Row {
    Row {
        kind: Some(AxisKind::CoupledCurve),
        inverse: Inverse::Closed { on_pair: None },
        extension: Extension::Bounded,
        scale: Scale::Free,
        holds: HOLDS,
        forward: Some(f),
        invert: Some(i),
        ..base(name, SHAPE_AND_MOMENTUM)
    }
}

/// The rows of this module.
pub static ROWS: &[Row] = &[
    no_slope(axis("v_∞/v_crit", v_inf, set_v_inf)),
    no_slope(axis("b/b_max", impact, set_impact)),
    no_slope(Row {
        extension: Extension::Periodic,
        angle_like: true,
        ..axis("binary phase", phase, set_phase)
    }),
    no_slope(Row {
        extension: Extension::Periodic,
        angle_like: true,
        ..axis("orientation u", orientation, set_orientation)
    }),
];
