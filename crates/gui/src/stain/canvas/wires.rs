//! Wires as things the pointer works on: picking one by its curve, grabbing one at its head, and what releasing a
//! grabbed head does.

use super::*;

/// How near a wire's curve a click must land to select it, in points.
pub const WIRE_HIT: f32 = 6.0;

/// Segments a curve is cut into to find the nearest point to the pointer.
const SAMPLES: usize = 24;

/// The cubic Bézier through `c` at `t`.
fn bezier(c: &[Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let (a, b, d, e) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    pos2(
        a * c[0].x + b * c[1].x + d * c[2].x + e * c[3].x,
        a * c[0].y + b * c[1].y + d * c[2].y + e * c[3].y,
    )
}

/// The distance from `p` to the segment `a`–`b`.
fn gap(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (p - (a + ab * t)).length()
}

impl Canvas {
    /// The wire under `at`: the one whose curve passes nearest within [`WIRE_HIT`] of it, by the node and in-port it
    /// feeds. The caller has looked for a node and a port first: a wire runs under the nodes.
    pub fn wire_at(nodes: &[Drawn], at: Pos2, zoom: f32) -> Option<(NodeId, u32)> {
        let mut best: Option<(f32, (NodeId, u32))> = None;
        for to in nodes {
            for (port, source) in to.sources.iter().enumerate() {
                let Some(from) = source.and_then(|s| nodes.iter().find(|d| d.id == s)) else {
                    continue;
                };
                let curve = wire(from.out_port(zoom), to.in_port(port, zoom), zoom);
                let mut last = curve[0];
                for k in 1..=SAMPLES {
                    let next = bezier(&curve, k as f32 / SAMPLES as f32);
                    let far = gap(last, next, at);
                    if far <= WIRE_HIT && best.is_none_or(|(b, _)| far < b) {
                        best = Some((far, (to.id, u32::try_from(port).ok()?)));
                    }
                    last = next;
                }
            }
        }
        best.map(|(_, w)| w)
    }

    /// The node feeding in-port `port` of `to`, and the wire's type, where the port is wired.
    pub fn head_of(nodes: &[Drawn], to: NodeId, port: u32) -> Option<(NodeId, PortType)> {
        let d = nodes.iter().find(|d| d.id == to)?;
        let k = port as usize;
        Some(((*d.sources.get(k)?)?, *d.ins.get(k)?))
    }

    /// The wire grabbed at its head, by the node and in-port it feeds, while it is dragged.
    pub fn detaching(&self) -> Option<(NodeId, u32)> {
        match self.gesture {
            Gesture::Detach { to, port, .. } => Some((to, port)),
            _ => None,
        }
    }

    /// A grabbed head released at `at`. The plan is unclear here; chose: released on another in-port the wire moves
    /// there; on its own, nothing; anywhere else it is removed and no create menu opens, because a drag off a head
    /// means detach, where a drag off an out-port means author. A press that never became a drag selects the node.
    pub(super) fn release_detach(&mut self, at: Pos2, nodes: &[Drawn]) {
        let Gesture::Detach {
            from,
            to,
            port,
            origin,
            ..
        } = self.gesture
        else {
            return;
        };
        self.targets = None;
        if (at - origin).length() <= DRAG_THRESHOLD {
            self.selection = BTreeSet::from([to]);
            return;
        }
        match Self::port_at(nodes, at, self.view.zoom) {
            Some(PortAt::In(t, p)) if (t, p) == (to, port) => {}
            Some(PortAt::In(t, p)) => self.asked.push(Ask::Redirect {
                from,
                old_to: to,
                old_port: port,
                to: t,
                port: p,
            }),
            _ => self.asked.push(Ask::Unwire { to, port }),
        }
    }
}
