//! The two keys, the cache identity and the payload compatibility signature, as typed hashable values derived from
//! `SimConfig` and `RenderState`: the recompute rule made mechanical.
//!
//! - [`SimKey`]: what the field is a function of. A change re-integrates, or is a new identity that integrates fresh
//!   beside the old one ([`SliceIdentity`] against [`CompatSignature`]).
//! - [`RenderKey`]: what only recolours. A change never reaches a compute dispatch.
//! - [`CacheIdentity`]: which region of which chart, `(slice identity, quad address)`. [`CompatSignature`]: which
//!   physics a payload was computed under. A lookup needs both to match. There is no IC-keyed lookup.
//!
//! **One source of fields.** Each key is built by destructuring `SimConfig` or `RenderState` with no `..`, so a field
//! added to either fails to compile here until it is placed: in a key, or in the short list of fields that are in
//! neither (and why). A group's bytes are its canonical serialisation ([`canonical`]), so a field added to a group
//! enters its key with no edit here, and the march's loop values are read through [`SimUniforms::of`], the one
//! function the marches use too. Don't hash a group by listing its fields by hand: a list is a second source.
//!
//! **In neither key.** The chart's window, the lock and the slice frame (navigation: a pan, a zoom, a lock or a
//! tilt-target pick reads or re-addresses the one plane and recomputes nothing; the plane itself is on the key), the
//! playhead and the hover (a render read of the same buffers).
//!
//! **Pass the anchor, not the view.** A quad address is in the frame of the plane's anchor `(z₀, q₁, q₂)`, so an
//! identity holds that frame's exact bits. A view that is a pan and a zoom of its anchor keeps the anchor's key:
//! [`anchored`] says which of the two a key is made from. Don't round the plane into the key to make a pan "equal":
//! two frames on one plane address different quads under the same `(level, i, j)`.
//!
//! **Not built, because nothing carries them yet:** the compute fast-math setting, the quality tier's components
//! (`Quality` is empty) and the build constants' digest. Each joins by its group's serialisation or a part below.

use std::hash::Hash;
use std::sync::OnceLock;

use ledger::version::fnv1a64;
use serde::Serialize;

use crate::contract::canonical;
use crate::contract::render_state::RenderState;
use crate::contract::sim_config::{Chart, SimConfig};
use crate::contract::sim_uniforms::SimUniforms;
use crate::embed_payload::decoder_identity;
use crate::tile::{QuadAddress, ViewMap};

/// The versions a key is made under: the decode's identity and the ledger's content hash. Internal, so a test varies
/// each one; the keys read [`Versions::current`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Versions {
    /// The decode and the latent chart as this build computes them ([`decoder_identity`]).
    pub decoder: u64,
    /// The ledger's content hash, the payload schema version.
    pub schema: u64,
}

impl Versions {
    /// This build's.
    pub fn current() -> Self {
        // The decoder identity decodes a set of probes: once per process.
        static DECODER: OnceLock<u64> = OnceLock::new();
        Self {
            decoder: *DECODER.get_or_init(decoder_identity),
            schema: kernel::payload::PAYLOAD_SCHEMA_VERSION,
        }
    }
}

/// One component of a key. A key part left out ([`Build::omit`]) is what a control drops to show its test needs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// The chart's mapping.
    Chart,
    /// The anchor `(z₀, q₁, q₂)`.
    Plane,
    /// The decode's identity.
    Decode,
    /// The ledger's content hash.
    Schema,
    /// Each block's link id, its entry's hash and its parameter values.
    Links,
    /// The integrator occupant, regularisation and stepper.
    Integrator,
    /// The kernel variant.
    Variant,
    /// The wrapper's loop values: `T`, `dt`, `N_max`, `r_coll`, the thresholds and the stop option.
    March,
    /// The escape rule and its parameters.
    Escape,
    /// The collision group.
    Collision,
    /// The quality tier's sim-key components.
    Tier,
    /// An ensemble copy's index.
    Copy,
    /// The stain graph.
    Stain,
    /// The overlay set.
    Overlays,
    /// The palette and compaction.
    Palette,
    /// The debug view.
    DebugView,
}

/// How a key is built: under which versions, and with which part dropped (a control's seam; `None` in production).
#[derive(Clone, Copy, Debug)]
pub struct Build {
    /// The versions.
    pub versions: Versions,
    /// A part to leave out of the key.
    pub omit: Option<Part>,
}

impl Build {
    /// Production: this build's versions, every part.
    pub fn current() -> Self {
        Self {
            versions: Versions::current(),
            omit: None,
        }
    }

    /// `value`'s digest as `part`, or 0 where `part` is omitted.
    fn digest<T: Serialize + std::fmt::Debug + ?Sized>(&self, part: Part, value: &T) -> u64 {
        if self.omit == Some(part) {
            return 0;
        }
        // A value with no canonical text (a NaN) is keyed by its debug text: a key is total, and a refused value is
        // dispatch's to report, not the key's.
        let text = canonical::to_string(value).unwrap_or_else(|_| format!("{value:?}"));
        fnv1a64(text.as_bytes())
    }

    /// A version as `part`, or 0 where `part` is omitted.
    fn version(&self, part: Part, v: u64) -> u64 {
        if self.omit == Some(part) {
            0
        } else {
            v
        }
    }

    /// `bytes`' digest as `part`, or 0 where `part` is omitted.
    fn bytes(&self, part: Part, bytes: &[u8]) -> u64 {
        if self.omit == Some(part) {
            0
        } else {
            fnv1a64(bytes)
        }
    }
}

/// Which slice of which chart: the chart's mapping and the plane's anchor. Two quads on different planes are different
/// identities even at one `(level, i, j)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SliceIdentity {
    /// The chart's mapping.
    pub chart: u64,
    /// The anchor's `z₀`, `q₁`, `q₂`, by their exact values.
    pub plane: u64,
}

impl SliceIdentity {
    /// The identity of the plane anchored at `anchor`.
    pub fn of(anchor: &SimConfig) -> Self {
        Self::build(anchor, &Build::current())
    }

    /// [`SliceIdentity::of`] as built by `build`.
    pub fn build(anchor: &SimConfig, build: &Build) -> Self {
        let SimConfig {
            chart,
            plane,
            // The slice frame names the gesture's targets; the kernel reads the plane.
            slice: _,
            // The lock re-centres the plane through a plane edit of its own.
            lock: _,
            links: _,
            integrator: _,
            kernel_variant: _,
            horizon: _,
            collision: _,
            escape: _,
            quality: _,
        } = anchor;
        // The window is the view's rectangle of a nonlinear chart: a pan or a zoom, not an identity.
        let Chart { window: _, mapping } = chart;
        Self {
            chart: build.digest(Part::Chart, mapping),
            plane: build.digest(Part::Plane, plane),
        }
    }
}

/// Which physics a payload was computed under: the component digests of everything the compute reads other than the
/// plane. Equal signatures are the only ones whose payloads are interchangeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CompatSignature {
    /// The decode's identity.
    pub decode: u64,
    /// The ledger's content hash.
    pub schema: u64,
    /// The links: ids, entry hashes, parameter values.
    pub links: u64,
    /// The integrator occupant.
    pub integrator: u64,
    /// The kernel variant.
    pub variant: u64,
    /// The wrapper's loop values: `T`, `dt`, the thresholds, `N_max`, `r_coll` and the stop option.
    pub march: u64,
    /// The escape rule.
    pub escape: u64,
    /// The collision group.
    pub collision: u64,
    /// The quality tier's sim-key components.
    pub tier: u64,
    /// An ensemble copy's index; `None` is the nominal, whose signature has no ensemble size in it.
    pub copy: Option<u32>,
}

impl CompatSignature {
    /// The nominal's signature under `sim`.
    pub fn of(sim: &SimConfig) -> Self {
        Self::build(sim, None, &Build::current())
    }

    /// The signature of ensemble copy `k` under `sim`: the nominal's with the copy's index.
    pub fn of_copy(sim: &SimConfig, k: u32) -> Self {
        Self::build(sim, Some(k), &Build::current())
    }

    /// [`CompatSignature::of`] and [`CompatSignature::of_copy`] as built by `build`.
    pub fn build(sim: &SimConfig, copy: Option<u32>, build: &Build) -> Self {
        let SimConfig {
            // The plane is the identity's.
            chart: _,
            plane: _,
            slice: _,
            lock: _,
            links,
            integrator,
            kernel_variant,
            // `T` and the thresholds are the march's, through `SimUniforms::of`.
            horizon: _,
            collision,
            escape,
            quality,
        } = sim;
        let mut link_text = Vec::new();
        for (block, choice) in links.blocks() {
            link_text.extend(block.as_bytes());
            // A link of an unknown id has no hash: 0, and the id says the rest.
            link_text.extend(
                ledger::version::entry_hash(&choice.id)
                    .unwrap_or(0)
                    .to_be_bytes(),
            );
        }
        let links_digest = build.bytes(Part::Links, &link_text) ^ build.digest(Part::Links, links);
        Self {
            decode: build.version(Part::Decode, build.versions.decoder),
            schema: build.version(Part::Schema, build.versions.schema),
            links: links_digest,
            integrator: build.digest(Part::Integrator, integrator),
            variant: build.digest(Part::Variant, kernel_variant),
            march: build.bytes(Part::March, &SimUniforms::of(sim).sim_key_bytes()),
            escape: build.digest(Part::Escape, escape),
            collision: build.digest(Part::Collision, collision),
            tier: build.digest(Part::Tier, quality),
            copy: copy.filter(|_| build.omit != Some(Part::Copy)),
        }
    }
}

/// The sim key: the slice's identity and the nominal's signature. Any difference is a change of what is computed; which
/// of the two differs says how ([`SimKey::re_integrates`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SimKey {
    /// Which slice of which chart.
    pub identity: SliceIdentity,
    /// Which physics.
    pub signature: CompatSignature,
}

impl SimKey {
    /// The key of the plane anchored at `anchor`.
    pub fn of(anchor: &SimConfig) -> Self {
        Self::build(anchor, &Build::current())
    }

    /// [`SimKey::of`] as built by `build`.
    pub fn build(anchor: &SimConfig, build: &Build) -> Self {
        Self {
            identity: SliceIdentity::build(anchor, build),
            signature: CompatSignature::build(anchor, None, build),
        }
    }

    /// Whether `other` differs in the signature: every payload of this key's signature is stale and the march
    /// re-boots from `t = 0`. A key that differs in the identity alone is a new plane: the old one's payloads stay
    /// valid and the new one's integrate fresh.
    pub fn re_integrates(&self, other: &SimKey) -> bool {
        self.signature != other.signature
    }
}

/// The render key: what recolours. The playhead and the hover are in neither key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RenderKey {
    /// The stain graph: nodes, wires and per-node parameters.
    pub stain: u64,
    /// The overlay set.
    pub overlays: u64,
    /// The palette and compaction.
    pub palette: u64,
    /// The debug view.
    pub debug_view: u64,
}

impl RenderKey {
    /// The key of `render`.
    pub fn of(render: &RenderState) -> Self {
        Self::build(render, &Build::current())
    }

    /// [`RenderKey::of`] as built by `build`.
    pub fn build(render: &RenderState, build: &Build) -> Self {
        let RenderState {
            stain_graph,
            overlays,
            palette,
            // The playhead and the hover read the buffers the sim key made.
            playhead: _,
            hover: _,
            debug_view,
        } = render;
        Self {
            stain: build.digest(Part::Stain, stain_graph),
            overlays: build.digest(Part::Overlays, overlays),
            palette: build.digest(Part::Palette, palette),
            debug_view: build.digest(Part::DebugView, debug_view),
        }
    }
}

/// A cached quad's identity: its slice and its address in that slice's anchor frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CacheIdentity {
    /// Which slice of which chart.
    pub slice: SliceIdentity,
    /// Which quad of the anchor's plane.
    pub quad: QuadAddress,
}

impl CacheIdentity {
    /// The quad `quad` of the plane anchored at `anchor`.
    pub fn new(anchor: &SimConfig, quad: QuadAddress) -> Self {
        Self {
            slice: SliceIdentity::of(anchor),
            quad,
        }
    }
}

/// The config a key is made from, for `view` against its `anchor`: the anchor where the view is a pan and a zoom of it
/// and equal in everything else, the view itself where it is anything more. An anchor with no area, a tilt, a
/// rotation, a slice off the plane, a flip, or a change to any other key part is a new anchor.
pub fn anchored<'a>(anchor: &'a SimConfig, view: &'a SimConfig) -> &'a SimConfig {
    let same_but_plane = |build: &Build| {
        let key = |sim| {
            (
                SliceIdentity::build(sim, build).chart,
                CompatSignature::build(sim, None, build),
            )
        };
        key(anchor) == key(view)
    };
    let omit_plane = Build {
        omit: Some(Part::Plane),
        ..Build::current()
    };
    if ViewMap::between(&anchor.plane, &view.plane).is_some() && same_but_plane(&omit_plane) {
        anchor
    } else {
        view
    }
}

#[cfg(test)]
mod tests;
