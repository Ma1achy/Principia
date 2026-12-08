//! A frame's record, by value (design § 17.5; export contract Part 3, "A morph's frames are recorded"): `(A, B, family,
//! s)`, `A` and `B` whole views, `s` as its f64 bits, and three optional fields, absent unless set: the alignment, the
//! retime table's hash and, under a lock, the anchor's words. Absent, the bytes are stage 1's. The easing is not in it:
//! timing changes no frame's content (Theorem 5).
//!
//! **The serialisation.** JSON with every float written exactly (serde_json's `float_roundtrip`) and the saved chart's
//! words and `s` as IEEE bits in hex, not the canonical JCS text: JCS writes `−0` as `0`, and a record must give back
//! the bits the end rule compares.
//!
//! **The version.** Every record leads with its format's version, [`RECORD_VERSION`]. A reader accepts that version
//! only: a record of another version, or none, is refused whole rather than read with a guess at its keys.

use serde::{Deserialize, Serialize};

use super::saved::{Saved, WORDS};

use super::anchor::Anchor;
use super::blend::{Blend, Leaves};
use super::{
    BlendPath, CurvedTilt, Family, KernelMap, Map, PathError, Pin, Pivot, Retime, Segment, View,
};
use crate::contract::sim_config::SimConfig;

/// § 17.10's alignment `T`, a rotation about the window's centre and an offset: content, not timing ([`super::align`]).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Align {
    /// The rotation, in radians.
    pub rotation: f64,
    /// The offset, in the window's `[0,1]²` addresses.
    pub offset: [f64; 2],
}

/// The map as text: the saved chart by its words, in hex; a blend by its ends, its path, and its share and turn as
/// IEEE bits in hex.
#[derive(Serialize, Deserialize)]
pub(crate) enum MapText {
    Latent,
    Kernel(KernelMap),
    Saved(Vec<String>),
    Blend(Box<BlendText>),
}

/// A blend as text.
#[derive(Serialize, Deserialize)]
pub(crate) struct BlendText {
    a: ViewText,
    b: ViewText,
    path: BlendPath,
    s: String,
    turn: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    rehold: bool,
}

/// A view as text.
#[derive(Serialize, Deserialize)]
struct ViewText {
    map: MapText,
    sim: SimConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pin: Option<Pin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tilt: Option<CurvedTilt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pivot: Option<Pivot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor: Option<AnchorText>,
}

/// The lock's anchor as text: its fifteen words in hex and the `assumed` label, written only where set.
#[derive(Serialize, Deserialize)]
struct AnchorText {
    words: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    assumed: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    slid: bool,
}

fn anchor_text(a: &Anchor) -> AnchorText {
    AnchorText {
        words: a.words.iter().map(|w| format!("{w:016x}")).collect(),
        assumed: a.assumed,
        slid: a.slid,
    }
}

fn anchor_of(t: AnchorText) -> Result<Anchor, PathError> {
    let words: Vec<u64> = t
        .words
        .iter()
        .map(|w| u64::from_str_radix(w, 16).map_err(|e| PathError::Record(e.to_string())))
        .collect::<Result<_, _>>()?;
    Ok(Anchor {
        words: words
            .try_into()
            .map_err(|_| PathError::Record("the anchor's word count".into()))?,
        assumed: t.assumed,
        slid: t.slid,
    })
}

fn hex(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}

fn unhex(s: &str) -> Result<f64, PathError> {
    u64::from_str_radix(s, 16)
        .map(f64::from_bits)
        .map_err(|e| PathError::Record(e.to_string()))
}

pub(crate) fn map_text(m: &Map) -> MapText {
    match m {
        Map::Latent => MapText::Latent,
        Map::Kernel(k) => MapText::Kernel(*k),
        Map::Saved(saved) => MapText::Saved(saved.to_words().iter().map(|w| hex(*w)).collect()),
        Map::Blend(blend) => MapText::Blend(Box::new(BlendText {
            a: view_text(&blend.a),
            b: view_text(&blend.b),
            path: blend.path,
            s: hex(blend.s()),
            turn: hex(blend.turn()),
            rehold: blend.rehold(),
        })),
    }
}

fn view_text(v: &View) -> ViewText {
    let map = map_text(&v.map);
    ViewText {
        map,
        sim: v.sim.clone(),
        pin: v.pin,
        tilt: v.tilt,
        pivot: v.pivot,
        anchor: v.anchor.as_ref().map(anchor_text),
    }
}

pub(crate) fn map_of(m: MapText) -> Result<Map, PathError> {
    Ok(match m {
        MapText::Latent => Map::Latent,
        MapText::Kernel(k) => Map::Kernel(k),
        MapText::Saved(words) => {
            let words: Vec<f64> = words.iter().map(|w| unhex(w)).collect::<Result<_, _>>()?;
            let words: [f64; WORDS] = words
                .try_into()
                .map_err(|_| PathError::Record("a saved chart's word count".into()))?;
            Map::Saved(Box::new(Saved::from_words(&words).ok_or_else(|| {
                PathError::Record("a saved chart's words".into())
            })?))
        }
        MapText::Blend(text) => {
            let BlendText {
                a,
                b,
                path,
                s,
                turn,
                rehold,
            } = *text;
            let blend = Blend::new(view_of(a)?, view_of(b)?, path, unhex(&s)?)?;
            let blend = match unhex(&turn)? {
                turn if turn.to_bits() == 0 => blend,
                turn => blend.turned(turn)?,
            };
            let blend = blend.reholding(rehold);
            if blend.s().to_bits() != u64::from_str_radix(&s, 16).unwrap_or(u64::MAX) {
                return Err(PathError::Record("a blend's share is not canonical".into()));
            }
            Map::Blend(Box::new(blend))
        }
    })
}

fn view_of(t: ViewText) -> Result<View, PathError> {
    let map = map_of(t.map)?;
    Ok(View {
        map,
        sim: t.sim,
        pin: t.pin,
        tilt: t.tilt,
        pivot: t.pivot,
        anchor: t.anchor.map(anchor_of).transpose()?,
    })
}

/// The view's bytes.
pub(super) fn view_bytes(v: &View) -> Vec<u8> {
    serde_json::to_vec(&view_text(v)).expect("a view serialises")
}

/// The record format's version. Change it with any change to the record's keys or their meaning.
pub const RECORD_VERSION: &str = "path-record-1";

/// The record as text.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RecordText {
    version: String,
    a: ViewText,
    b: ViewText,
    family: Family,
    s: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    align: Option<Align>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    retime_hash: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    anchor_words: Option<Vec<String>>,
}

/// A frame's record, by value.
#[derive(Clone, Debug, PartialEq)]
pub struct FrameRecord {
    /// The view at `s = 0`.
    pub a: View,
    /// The view at `s = 1`.
    pub b: View,
    /// The family.
    pub family: Family,
    /// The path parameter's bits, `−0` canonicalised to `+0`.
    pub s_bits: u64,
    /// The alignment of `B` to `A` the frame reads `B` through.
    pub align: Option<Align>,
    /// The re-timing table's hash; `s` is the eased fraction the table is applied to.
    pub retime_hash: Option<u64>,
    /// Under a lock, the anchor's words, `(m, r, p)`: not built (stage 2).
    pub anchor_words: Option<[u64; 15]>,
}

impl FrameRecord {
    /// The record's bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let text = RecordText {
            version: RECORD_VERSION.to_string(),
            a: view_text(&self.a),
            b: view_text(&self.b),
            family: self.family.clone(),
            s: format!("{:016x}", self.s_bits),
            align: self.align,
            retime_hash: self.retime_hash.map(|h| format!("{h:016x}")),
            anchor_words: self
                .anchor_words
                .map(|w| w.iter().map(|x| format!("{x:016x}")).collect()),
        };
        serde_json::to_vec(&text).expect("a record serialises")
    }

    /// The record `bytes` hold. A key the record does not define, and a version other than [`RECORD_VERSION`], are
    /// refused. A locked view without its lock's record
    /// is a lock not yet recorded, and reads as that.
    pub fn read(bytes: &[u8]) -> Result<Self, PathError> {
        let t: RecordText =
            serde_json::from_slice(bytes).map_err(|e| PathError::Record(e.to_string()))?;
        if t.version != RECORD_VERSION {
            return Err(PathError::Record(format!(
                "record version {:?} is not version {RECORD_VERSION:?}",
                t.version
            )));
        }
        let bits =
            |s: &str| u64::from_str_radix(s, 16).map_err(|e| PathError::Record(e.to_string()));
        let anchor_words = match t.anchor_words {
            None => None,
            Some(w) => Some(
                w.iter()
                    .map(|x| bits(x))
                    .collect::<Result<Vec<_>, _>>()?
                    .try_into()
                    .map_err(|_| PathError::Record("the anchor's word count".into()))?,
            ),
        };
        let record = FrameRecord {
            a: view_of(t.a)?,
            b: view_of(t.b)?,
            family: t.family,
            s_bits: bits(&t.s)?,
            align: t.align,
            retime_hash: t.retime_hash.as_deref().map(bits).transpose()?,
            anchor_words,
        };
        Ok(record)
    }

    /// The frame the record names: its segment rebuilt from `A` and the family, refused ([`PathError::Rebuilt`]) where
    /// that does not reach the record's `B`, then its frame at `s`. A record that names a re-timing table, an alignment
    /// or the stored anchor needs the decoder to rebuild them: [`FrameRecord::frame_with`].
    pub fn frame(&self) -> Result<View, PathError> {
        if self.align.is_some() || self.retime_hash.is_some() || self.anchor_words.is_some() {
            return Err(PathError::Refused(
                "a record with a table, an alignment or an anchor is read with the decoder: frame_with",
            ));
        }
        Segment::rebuilt(&self.a, &self.b, &self.family)?.frame(f64::from_bits(self.s_bits))
    }

    /// The frame the record names, read through `leaves`: the segment rebuilt, aligned by the recorded alignment, its
    /// re-timing table recomputed from `(A, B, path)` and refused ([`PathError::Rebuilt`]) where its hash is not the
    /// recorded one, and the frame at the table's `g` of the recorded `s`. The same bits as the frame the segment showed.
    /// [`PathError::Refused`] for an alignment or a table on a family that is not the blend's, and for the stored anchor.
    pub fn frame_with<L: Leaves>(&self, leaves: &L) -> Result<View, PathError> {
        if self.anchor_words.is_some() {
            return Err(PathError::NotBuilt("the stored anchor"));
        }
        let mut segment = Segment::rebuilt(&self.a, &self.b, &self.family)?;
        if let Some(t) = self.align {
            segment = segment.aligned(t)?;
        }
        if let Some(hash) = self.retime_hash {
            segment = segment.retimed(leaves)?;
            let rebuilt = segment.timing.retime.as_ref().map(Retime::hash);
            if rebuilt != Some(hash) {
                return Err(PathError::Rebuilt);
            }
        }
        segment.at_eased(f64::from_bits(self.s_bits))
    }
}
