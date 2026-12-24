//! Colour: the colour spaces of dd_colouring §3.1 ([`space`]), the combiners of §3.5 with `None` as the identity
//! of `combine` ([`combine`]; colour_composition §4.1), the field ramp of colour_composition §1.2, its compactions
//! (dd_colouring §3.6), ramps and invalid lane, in either slot ([`field_ramp`]; TASK-M1-09, TASK-M7-05), and the
//! default ramp per field role ([`defaults`]; TASK-M7-05), and the outcome state's canonical default palette of
//! colour_composition §1.4, with the `detail` view's twin, both keyed by state ([`outcome`]), and the
//! generated categorical palettes, the palette each categorical field resolves to and the categorical filter
//! ([`palette`]), and the published colour maps ([`lut`]) and the sphere each is laid round ([`lut_sphere`]), and the
//! Chazy flat stains, their ranks and the twin of what they draw ([`chazy`]), and the fields of the shape direction and
//! the places of the special configurations on its sphere ([`scalar_field`]).

pub mod chazy;
pub mod combine;
pub mod defaults;
pub mod field_ramp;
pub mod lut;
pub mod lut_sphere;
pub mod map_modes;
pub mod outcome;
pub mod palette;
pub mod scalar_field;
pub mod site_blend;
pub mod sites;
pub mod space;
pub mod stain_lib;
pub mod swatch;
