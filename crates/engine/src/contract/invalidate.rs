//! What a change of the view does to what is already computed, read off the keys ([`super::keys`]).
//!
//! | The change | The quads held | The picture |
//! |---|---|---|
//! | in no key | [`Quads::Kept`] | as it is |
//! | the render key's | [`Quads::Kept`] | recoloured |
//! | a pan or a zoom | [`Quads::Readdressed`] | the same quads elsewhere |
//! | the identity's: the chart or the plane | [`Quads::NewPicture`] | new quads; the old stay good for their own picture |
//! | the signature's | [`Quads::Invalidated`] | new quads; none held is served |
//!
//! Don't list settings here: a setting's blast radius is which key it is on, so a list beside the keys would go stale the
//! day a field joins one.
//!
//! The plan is unclear here; chose "invalidated" to mean never served, not dropped, because a cached quad carries its own
//! signature: setting the value back finds it again, and the byte budget evicts it otherwise.
//!
//! The playhead's landing is not a change of either part: a quad at another landing is the same march, gone on.

use super::keys::{in_plane, RenderKey, SimKey};
use super::render_state::{GraphError, RenderState};
use super::sim_config::SimConfig;
use crate::quadtree::cache::{QuadKey, Source};
use crate::quadtree::QuadAddress;

/// A view's state, and how its quads are computed.
#[derive(Clone, Debug)]
pub struct View {
    /// The sim config.
    pub sim: SimConfig,
    /// The render state.
    pub render: RenderState,
    /// `N`, the texels across a quad.
    pub n: usize,
    /// What computes the quads.
    pub source: Source,
}

/// What a change does to the quads held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quads {
    /// Nothing: the view shows the quads it did.
    Kept,
    /// The view shows other cells of the plane it is on; every quad held is still one of them.
    Readdressed,
    /// The view is another picture, whose quads march from `t = 0`; those held are still good for the one they are of.
    NewPicture,
    /// The quads are computed another way: none held, of any picture, is served, and the view's march from `t = 0`.
    Invalidated,
}

/// The blast radius of a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blast {
    /// What it does to the quads held.
    pub quads: Quads,
    /// Whether the colour pass runs again on the records: a change of the render key, which marches nothing.
    pub recolours: bool,
}

impl Blast {
    /// The blast radius of the change from `before` to `after`; an error where a stain graph has no canonical form.
    pub fn of(before: &View, after: &View) -> Result<Self, GraphError> {
        Ok(Self {
            quads: quads(before, after),
            recolours: RenderKey::of(&before.render)? != RenderKey::of(&after.render)?,
        })
    }
}

fn quads(before: &View, after: &View) -> Quads {
    // As a front end anchors its quads: a pan or a zoom keeps the anchor, and so the key.
    let same_plane = in_plane(&before.sim, &after.sim);
    let anchor = if same_plane { &before.sim } else { &after.sim };
    let (was, now) = (root_key(&before.sim, before), root_key(anchor, after));
    // The signature first: a change of both leaves nothing held that is served.
    if was.signature() != now.signature() {
        Quads::Invalidated
    } else if was.identity() != now.identity() {
        Quads::NewPicture
    } else if same_plane && before.sim.plane != after.sim.plane {
        Quads::Readdressed
    } else {
        Quads::Kept
    }
}

/// The root quad's key under `anchor`, as `view` computes it. Don't make it with [`QuadKey::from`]: that keys the
/// address the plane's repeats give the root, which a link's change can move, and the change would read as another
/// picture.
fn root_key(anchor: &SimConfig, view: &View) -> QuadKey {
    QuadKey {
        sim: SimKey::of(anchor),
        address: QuadAddress::root(),
        n: view.n,
        source: view.source.clone(),
        copy: 0,
        landing: None,
        checkered: false,
    }
}
