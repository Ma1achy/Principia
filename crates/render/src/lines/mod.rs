//! The line engine: styled lines over the finished figure (principia_lines.md). Polylines are drawn with dashes by arc
//! length, outline first and then stroke, in the ink smart ink picks against the figure under them, and labelled along
//! their length without overlapping. Everything here is CPU geometry in base px: [`model`] is the data (styles, the
//! library, a line's reference to a style, the sets and the axes), [`polyline`] cuts a polyline into dashes and
//! tessellates them, [`ink`] chooses the colour, [`label`] places the text, and [`draw`] turns a styled line into a
//! backend-neutral [`draw::Drawing`] that [`pass`] rasterises over a finished frame, between the gamut clamp and the
//! colour-vision simulation. The GUI draws the same `Drawing` through egui.
//!
//! No line setting is part of the sim key: nothing here reads or writes one, so editing a line never re-integrates.

pub mod axes;
pub mod contour;
pub mod draw;
pub mod expr;
pub mod ink;
pub mod label;
pub mod model;
pub mod pass;
pub mod polyline;
pub mod trace;
