//! The tiers of an embedded record (`principia_dd_image_embedding.md` §6, "Tiers"): what the writer drops when the
//! image cannot hold the whole record, and in what order.
//!
//! A record holds every tier up to one of them, from the physics alone to all four. [`embed`] writes the most that gives at least one RGB tile, never part of a tier, and nothing where the physics alone does not fit. The
//! header's flags name the tiers held ([`Flags`](super::record::Flags)), so the reader reports the same set.

use miniz_oxide::deflate::compress_to_vec;

use super::writer::{self, EmbedError, Placed};
use super::Image;

/// DEFLATE's level 9: a record is written once and read often, and the smaller it is the smaller the image that holds
/// it.
const DEFLATE_LEVEL: u8 = 9;

/// A tier, in the order they are kept: a record that holds one holds every tier before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    /// Everything that decides which systems are integrated and how. Never dropped.
    Physics,
    /// The stain as built-ins and references, its parameters and the ramp's window. Dropped third.
    Colour,
    /// What is drawn over the stain and when it is read: overlays, playhead, hover. Dropped second.
    View,
    /// The text of each node no build ships. Dropped first.
    Source,
}

impl Tier {
    /// Every tier, in the order they are kept.
    pub const ALL: [Tier; 4] = [Tier::Physics, Tier::Colour, Tier::View, Tier::Source];

    /// The tier's name in a report.
    pub fn name(self) -> &'static str {
        match self {
            Tier::Physics => "physics",
            Tier::Colour => "colour",
            Tier::View => "view",
            Tier::Source => "custom source",
        }
    }
}

/// A record's JSON at each number of tiers it can hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tiered {
    /// The physics alone.
    pub physics: Vec<u8>,
    /// The physics and the colour.
    pub colour: Vec<u8>,
    /// The physics, the colour and the view.
    pub view: Vec<u8>,
    /// All four; `None` where the state has no custom source, so there is nothing to drop.
    pub source: Option<Vec<u8>>,
}

impl Tiered {
    /// The last tier the state has.
    pub fn had(&self) -> Tier {
        match self.source {
            Some(_) => Tier::Source,
            None => Tier::View,
        }
    }

    /// The JSON holding every tier up to `tier`; `None` where the state has no such tier.
    pub fn upto(&self, tier: Tier) -> Option<&[u8]> {
        match tier {
            Tier::Physics => Some(&self.physics),
            Tier::Colour => Some(&self.colour),
            Tier::View => Some(&self.view),
            Tier::Source => self.source.as_deref(),
        }
    }

    /// The JSON of every tier the state has.
    pub fn whole(&self) -> &[u8] {
        self.source.as_deref().unwrap_or(&self.view)
    }
}

/// What the tiered writer embedded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Embedded {
    /// The records placed.
    pub placed: Placed,
    /// The last tier the record holds, as its flags say.
    pub held: Tier,
    /// The last tier the state had.
    pub had: Tier,
}

impl std::fmt::Display for Embedded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&report(self.held, self.had))
    }
}

/// `held` of the tiers up to `had`, in words: "physics, colour, view · not embedded: custom source".
pub fn report(held: Tier, had: Tier) -> String {
    let names = |of: &dyn Fn(Tier) -> bool| {
        let names: Vec<&str> = Tier::ALL
            .into_iter()
            .filter(|&t| of(t))
            .map(Tier::name)
            .collect();
        names.join(", ")
    };
    let mut text = names(&|t| t <= held);
    if held < had {
        text.push_str(" · not embedded: ");
        text.push_str(&names(&|t| t > held && t <= had));
    }
    text
}

/// A record's JSON, compressed as the record carries it.
pub fn compress(json: &[u8]) -> Vec<u8> {
    compress_to_vec(json, DEFLATE_LEVEL)
}

/// Embeds the most tiers of `tiers` whose record gives `image` at least one RGB tile. Where the physics alone does not,
/// the image is left untouched and the error is the physics record's.
pub fn embed(image: &mut Image, tiers: &Tiered) -> Result<Embedded, EmbedError> {
    let had = tiers.had();
    let mut refused = None;
    for held in Tier::ALL.into_iter().rev() {
        let Some(json) = tiers.upto(held) else {
            continue;
        };
        match writer::embed(image, &compress(json), held) {
            Ok(placed) => return Ok(Embedded { placed, held, had }),
            Err(e) => refused = Some(e),
        }
    }
    Err(refused.expect("every record has a physics tier"))
}
