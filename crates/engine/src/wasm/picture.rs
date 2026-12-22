//! The legend's Chart position block as a message carries it: its texels as one hex string, six digits a texel, since as
//! JSON arrays they are most of a snapshot's bytes. `render` owns the types, so their wire forms are here.

use serde::{de::Error, Deserialize, Deserializer, Serialize, Serializer};

use crate::contract::legend::{ChartMark, ChartPicture, ChartShape};

#[derive(Serialize, Deserialize)]
struct PictureWire {
    shape: String,
    size: [u32; 2],
    texels: String,
}

/// The shapes and their wire names.
const SHAPES: [(&str, ChartShape); 3] = [
    ("plane", ChartShape::Plane),
    ("sphere", ChartShape::Sphere),
    ("simplex", ChartShape::Simplex),
];

pub fn serialize<S: Serializer>(p: &ChartPicture, s: S) -> Result<S::Ok, S::Error> {
    let name = SHAPES.iter().find(|(_, shape)| *shape == p.shape);
    PictureWire {
        shape: name.map_or("plane", |(n, _)| n).to_owned(),
        size: p.size.map(|n| n as u32),
        texels: p
            .texels
            .iter()
            .map(|[r, g, b]| format!("{r:02x}{g:02x}{b:02x}"))
            .collect(),
    }
    .serialize(s)
}

/// None past `usize`, 32 bits in the browser.
fn digits_of([w, h]: [usize; 2]) -> Option<usize> {
    w.checked_mul(h)?.checked_mul(6)
}

pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ChartPicture, D::Error> {
    let wire = PictureWire::deserialize(d)?;
    let shape = SHAPES.iter().find(|(n, _)| *n == wire.shape);
    let digits: Option<Vec<u8>> = wire
        .texels
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect();
    let size = wire.size.map(|n| n as usize);
    match (shape, digits) {
        (Some((_, shape)), Some(h)) if Some(h.len()) == digits_of(size) => Ok(ChartPicture {
            shape: *shape,
            size,
            texels: h
                .chunks_exact(6)
                .map(|t| [t[0] << 4 | t[1], t[2] << 4 | t[3], t[4] << 4 | t[5]])
                .collect(),
        }),
        _ => Err(D::Error::custom("not a chart picture")),
    }
}

/// The mark of the hovered system, for `#[serde(with)]`.
pub mod mark {
    use super::*;

    #[derive(Serialize, Deserialize)]
    enum MarkWire {
        At {
            #[serde(with = "crate::wasm::wide")]
            at: [f64; 2],
            inside: bool,
            readout: String,
        },
        Unmarked(String),
    }

    pub fn serialize<S: Serializer>(m: &Option<ChartMark>, s: S) -> Result<S::Ok, S::Error> {
        m.clone()
            .map(|m| match m {
                ChartMark::At {
                    at,
                    inside,
                    readout,
                } => MarkWire::At {
                    at,
                    inside,
                    readout,
                },
                ChartMark::Unmarked(why) => MarkWire::Unmarked(why),
            })
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<ChartMark>, D::Error> {
        Ok(Option::<MarkWire>::deserialize(d)?.map(|m| match m {
            MarkWire::At {
                at,
                inside,
                readout,
            } => ChartMark::At {
                at,
                inside,
                readout,
            },
            MarkWire::Unmarked(why) => ChartMark::Unmarked(why),
        }))
    }
}
