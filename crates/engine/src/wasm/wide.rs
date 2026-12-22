//! The numbers the canonical serialisation cannot carry as numbers: a non-finite `f64`; `-0`, which it writes as `0`; and
//! a `u64`, which it writes as a string and serde would not read back as an integer. Used as
//! `#[serde(with = "crate::wasm::wide")]`.
//!
//! Don't fall back to serde_json's own writing of a NaN: it writes `null`, which an `Option<f64>` reads back as `None`.

use serde::{de, Deserialize, Deserializer, Serialize, Serializer};

/// A value with a form the canonical serialisation carries exactly.
pub trait Wide: Sized {
    type Wire: Serialize + for<'de> Deserialize<'de>;
    fn widen(&self) -> Self::Wire;
    fn narrow(wire: Self::Wire) -> Result<Self, String>;
}

/// A number, or the word for one JSON has no number for.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
pub enum Number {
    Finite(f64),
    Word(String),
}

impl Wide for f64 {
    type Wire = Number;
    fn widen(&self) -> Number {
        let negative_zero = *self == 0.0 && self.is_sign_negative();
        if self.is_finite() && !negative_zero {
            Number::Finite(*self)
        } else {
            Number::Word(self.to_string())
        }
    }
    fn narrow(wire: Number) -> Result<Self, String> {
        match wire {
            Number::Finite(v) => Ok(v),
            Number::Word(w) if ["NaN", "inf", "-inf", "-0"].contains(&w.as_str()) => {
                w.parse().map_err(|_| format!("{w:?} is no number"))
            }
            Number::Word(w) => Err(format!("{w:?} is no number")),
        }
    }
}

impl Wide for f32 {
    type Wire = Number;
    fn widen(&self) -> Number {
        f64::from(*self).widen()
    }
    fn narrow(wire: Number) -> Result<Self, String> {
        f64::narrow(wire).map(|v| v as f32)
    }
}

impl Wide for u64 {
    type Wire = String;
    fn widen(&self) -> String {
        self.to_string()
    }
    fn narrow(wire: String) -> Result<Self, String> {
        wire.parse().map_err(|_| format!("{wire:?} is no count"))
    }
}

impl<T: Wide> Wide for Option<T> {
    type Wire = Option<T::Wire>;
    fn widen(&self) -> Self::Wire {
        self.as_ref().map(T::widen)
    }
    fn narrow(wire: Self::Wire) -> Result<Self, String> {
        wire.map(T::narrow).transpose()
    }
}

impl<T: Wide> Wide for Vec<T> {
    type Wire = Vec<T::Wire>;
    fn widen(&self) -> Self::Wire {
        self.iter().map(T::widen).collect()
    }
    fn narrow(wire: Self::Wire) -> Result<Self, String> {
        wire.into_iter().map(T::narrow).collect()
    }
}

impl<T: Wide, const N: usize> Wide for [T; N] {
    type Wire = Vec<T::Wire>;
    fn widen(&self) -> Self::Wire {
        self.iter().map(T::widen).collect()
    }
    fn narrow(wire: Self::Wire) -> Result<Self, String> {
        let all: Vec<T> = Vec::narrow(wire)?;
        let got = all.len();
        all.try_into()
            .map_err(|_| format!("{got} values where {N} belong"))
    }
}

pub fn serialize<T: Wide, S: Serializer>(value: &T, s: S) -> Result<S::Ok, S::Error> {
    value.widen().serialize(s)
}

pub fn deserialize<'de, T: Wide, D: Deserializer<'de>>(d: D) -> Result<T, D::Error> {
    T::narrow(T::Wire::deserialize(d)?).map_err(de::Error::custom)
}
