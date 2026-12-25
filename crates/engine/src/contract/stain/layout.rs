//! How a stain's graph is laid out: where each node is, which are collapsed to their title, and the comments drawn
//! round them. It is saved with the graph and undone with it, and nothing drawn reads it: neither the assembled code nor
//! a key of it ([`StainGraph::canonical`]) knows it is there.
//!
//! A node with no place is put by the editor. A graph with nothing laid out saves no layout at all.
//!
//! [`Clip`] is a piece of a graph on its own, what a copy takes and a paste adds.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::contract::stain::graph::{
    GraphError, NodeId, NodeKind, Occupant, StainGraph, StainNodes, Wire,
};

/// A place or a size on the canvas at zoom 1, in points, y down.
pub type Point = [f64; 2];

/// A comment's id, its own number apart from the nodes'.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct CommentId(pub u32);

/// A titled frame behind the nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comment {
    pub id: CommentId,
    pub title: String,
    /// Its colour, 8-bit sRGB.
    pub colour: [u8; 3],
    /// Its top-left corner.
    pub at: Point,
    pub size: Point,
}

impl Comment {
    /// Whether `p` is inside it, its edges in.
    pub fn holds(&self, p: Point) -> bool {
        (0..2).all(|k| p[k] >= self.at[k] && p[k] <= self.at[k] + self.size[k])
    }
}

/// The layout of a graph.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Saved", into = "Saved")]
pub struct Layout {
    /// Each placed node's top-left corner.
    pub places: BTreeMap<NodeId, Point>,
    pub collapsed: BTreeSet<NodeId>,
    /// The comments, the last drawn on top.
    pub comments: Vec<Comment>,
}

/// The saved form: a list of places, since a JSON object's keys are text and a node's id is a number.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Saved {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    places: Vec<Place>,
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    collapsed: BTreeSet<NodeId>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    comments: Vec<Comment>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    node: NodeId,
    at: Point,
}

impl TryFrom<Saved> for Layout {
    type Error = GraphError;

    fn try_from(s: Saved) -> Result<Layout, GraphError> {
        let mut places = BTreeMap::new();
        for p in s.places {
            if places.insert(p.node, p.at).is_some() {
                return Err(GraphError(format!("node {} has two places", p.node.0)));
            }
        }
        Ok(Layout {
            places,
            collapsed: s.collapsed,
            comments: s.comments,
        })
    }
}

impl From<Layout> for Saved {
    fn from(l: Layout) -> Saved {
        Saved {
            places: l
                .places
                .into_iter()
                .map(|(node, at)| Place { node, at })
                .collect(),
            collapsed: l.collapsed,
            comments: l.comments,
        }
    }
}

impl Layout {
    /// Whether nothing is laid out.
    pub fn is_empty(&self) -> bool {
        *self == Layout::default()
    }

    pub fn comment(&self, id: CommentId) -> Option<&Comment> {
        self.comments.iter().find(|c| c.id == id)
    }

    pub fn comment_mut(&mut self, id: CommentId) -> Option<&mut Comment> {
        self.comments.iter_mut().find(|c| c.id == id)
    }

    /// Adds a comment on top of the others, its id the least not taken.
    pub fn add_comment(
        &mut self,
        title: &str,
        colour: [u8; 3],
        at: Point,
        size: Point,
    ) -> CommentId {
        // Not one past the largest: a file can hold the largest number there is.
        let free = |id: &CommentId| self.comment(*id).is_none();
        let id = (0..=u32::MAX).map(CommentId).find(free);
        let id = id.expect("fewer comments than numbers");
        self.comments.push(Comment {
            id,
            title: title.to_owned(),
            colour,
            at,
            size,
        });
        id
    }

    /// Forgets node `id`.
    pub(crate) fn forget(&mut self, id: NodeId) {
        self.places.remove(&id);
        self.collapsed.remove(&id);
    }

    /// Whether it lays out the nodes `has` names: each node it places or collapses is one of them, each number finite,
    /// each comment's id its own and its size above zero.
    pub(crate) fn check(&self, has: impl Fn(NodeId) -> bool) -> Result<(), GraphError> {
        let finite = |p: &Point| p.iter().all(|v| v.is_finite());
        if let Some(id) = self
            .places
            .keys()
            .chain(&self.collapsed)
            .find(|id| !has(**id))
        {
            return Err(GraphError(format!("the layout names no node: {}", id.0)));
        }
        if let Some((id, _)) = self.places.iter().find(|(_, p)| !finite(p)) {
            return Err(GraphError(format!("node {}'s place is no point", id.0)));
        }
        let mut ids = BTreeSet::new();
        for c in &self.comments {
            if !ids.insert(c.id) {
                return Err(GraphError(format!("comment id {} is used twice", c.id.0)));
            }
            if !finite(&c.at) || !finite(&c.size) || c.size.iter().any(|v| *v <= 0.0) {
                return Err(GraphError(format!("comment {} is no rectangle", c.id.0)));
            }
        }
        Ok(())
    }

    /// The least corner of what is laid out, the nodes' places and the comments'; none where nothing is.
    pub fn corner(&self) -> Option<Point> {
        let all = self
            .places
            .values()
            .chain(self.comments.iter().map(|c| &c.at));
        all.copied().reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1])])
    }
}

/// Some of a graph's nodes, the wires between them, their layout, and some of its comments.
///
/// It is a graph itself, with an unwired `OUT` that is never pasted: so it is saved, read and checked as any graph is,
/// each node's code by value.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Clip(StainGraph);

/// What a paste added, in the order copied.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pasted {
    pub nodes: Vec<NodeId>,
    pub comments: Vec<CommentId>,
}

impl Clip {
    /// The clip as the graph it is, for what reads a graph's nodes.
    pub fn graph(&self) -> &StainGraph {
        &self.0
    }

    /// How many nodes it holds.
    pub fn nodes(&self) -> usize {
        self.0.nodes().filter(|n| n.kind != NodeKind::Out).count()
    }

    /// Whether a paste of it adds nothing.
    pub fn is_empty(&self) -> bool {
        self.nodes() == 0 && self.0.layout().comments.is_empty()
    }
}

impl StainGraph {
    /// Lays the graph out by `f`, kept only if the layout is one of this graph's nodes.
    pub fn arrange(&mut self, f: impl FnOnce(&mut Layout)) -> Result<(), GraphError> {
        let mut next = self.layout().clone();
        f(&mut next);
        self.set_layout(next)
    }

    /// Puts a reroute on the wire into in-port `port` of `to`, at `at`: one edit, so the graph is never without the wire,
    /// and no map changes its mode for it.
    pub fn insert_reroute(
        &mut self,
        to: NodeId,
        port: usize,
        at: Point,
    ) -> Result<NodeId, GraphError> {
        let from = self
            .feeder(to, port)
            .ok_or_else(|| GraphError(format!("node {}'s in-port {port} is not wired", to.0)))?;
        let mut next = self.clone();
        let id = next.add(NodeKind::Reroute, Occupant::None)?;
        next.connect(from, id, 0)?;
        next.connect(id, to, port)?;
        next.arrange(|l| {
            l.places.insert(id, at);
        })?;
        *self = next;
        Ok(id)
    }

    /// A copy of `nodes`, but for `OUT`, with the wires between them and their layout, and of `comments`.
    pub fn clip(
        &self,
        nodes: &BTreeSet<NodeId>,
        comments: &BTreeSet<CommentId>,
    ) -> Result<Clip, GraphError> {
        let taken = |id: NodeId| {
            nodes.contains(&id) && self.node(id).is_some_and(|n| n.kind != NodeKind::Out)
        };
        let out = StainGraph::new();
        let bare = out.nodes().cloned().map(|mut n| {
            n.id = self.out();
            n
        });
        let kept = self.nodes().filter(|n| taken(n.id)).cloned();
        let wires = self
            .wires()
            .into_iter()
            .filter(|w| taken(w.from) && taken(w.to))
            .collect();
        let was = self.layout();
        let layout = Layout {
            places: was
                .places
                .iter()
                .filter(|(id, _)| taken(**id))
                .map(|(id, p)| (*id, *p))
                .collect(),
            collapsed: was
                .collapsed
                .iter()
                .copied()
                .filter(|id| taken(*id))
                .collect(),
            comments: was
                .comments
                .iter()
                .filter(|c| comments.contains(&c.id))
                .cloned()
                .collect(),
        };
        let mut g = StainGraph::from_parts(bare.chain(kept).collect(), wires)?;
        g.set_layout(layout)?;
        Ok(Clip(g))
    }

    /// Adds `clip` with its top-left corner at `at`, every id its own: the nodes, the wires between them, their layout
    /// and the comments. One edit.
    pub fn paste(&mut self, clip: &Clip, at: Point) -> Result<Pasted, GraphError> {
        let of = clip.graph();
        let corner = of.layout().corner().unwrap_or(at);
        let moved = |p: &Point| [p[0] - corner[0] + at[0], p[1] - corner[1] + at[1]];
        let copied: Vec<_> = of.nodes().filter(|n| n.kind != NodeKind::Out).collect();
        let first = self.next_id();
        let ids: BTreeMap<NodeId, NodeId> = copied
            .iter()
            .zip(first.0..)
            .map(|(n, id)| (n.id, NodeId(id)))
            .collect();
        let nodes = copied.iter().map(|n| {
            let mut copy = (*n).clone();
            copy.id = ids[&n.id];
            copy
        });
        let wires = of.wires().into_iter().filter_map(|w| {
            Some(Wire {
                from: *ids.get(&w.from)?,
                to: *ids.get(&w.to)?,
                port: w.port,
            })
        });
        let mut next = self.with(StainNodes {
            nodes: nodes.collect(),
            wires: wires.collect(),
        })?;
        let mut made = Pasted {
            nodes: ids.values().copied().collect(),
            comments: Vec::new(),
        };
        let laid = of.layout();
        next.arrange(|l| {
            let places = laid.places.iter();
            l.places
                .extend(places.filter_map(|(id, p)| Some((*ids.get(id)?, moved(p)))));
            let collapsed = laid.collapsed.iter();
            l.collapsed
                .extend(collapsed.filter_map(|id| ids.get(id).copied()));
            for c in &laid.comments {
                let id = l.add_comment(&c.title, c.colour, moved(&c.at), c.size);
                made.comments.push(id);
            }
        })?;
        *self = next;
        Ok(made)
    }
}
