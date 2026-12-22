//! Tier S on the scenes (parity contract § "Tier S"): a whole march compared by how it ends, never by where its bodies
//! are, since a chaotic march cannot match pointwise across precisions.
//!
//! **The criteria.** On a scene marked regular the device's end is the CPU f64 arm's: the same class and detail, `t_end`
//! within one landing, `total_substeps` within 1%, `I_max` within one stored level, and the step cap's bit the CPU f32
//! arm's. No allowance: the mark says that f32's rounding cannot move the end. On a chaotic scene the same differences are
//! reported, explained by the mark's own measurement, the f64 march's end changing at a move of a few f32 ulps. On either,
//! the copies of one start end alike whichever lane marched them.
//!
//! **Domain** (pitfalls §10): the scenes, to `T = 50`, under the two pairs of `three_arm`, on one adapter.

use std::fmt;

use super::scenes::{Mark, Scene};
use super::Verdict;
use crate::three_arm::{End, Occupant, SUBSTEPS};

/// The stored fields compared at a march's end, each with its tier and what holds it on a regular scene.
pub const FIELDS: [(&str, &str, &str); 5] = [
    ("class", "S", "equal to f64's"),
    ("t_end", "S", "within one landing of f64's"),
    ("substeps", "S", "within 1% of f64's"),
    ("i_max", "S", "within one level of f64's"),
    ("capped", "S", "equal to CPU f32's"),
];

/// One scene's ends.
#[derive(Clone, Debug)]
pub struct Row {
    /// The scene's name.
    pub name: String,
    /// Its mark under the pair.
    pub mark: Mark,
    /// The device's end.
    pub gpu: End,
    /// The CPU f32 arm's.
    pub f32: End,
    /// The CPU f64 arm's.
    pub f64: End,
    /// Whether every copy ended alike on the device.
    pub lanes: bool,
    /// The [`FIELDS`] outside their criterion.
    pub off: Vec<&'static str>,
}

impl Row {
    /// How it reads.
    pub fn verdict(&self) -> Verdict {
        match (self.lanes, self.off.is_empty(), self.mark) {
            (true, true, _) => Verdict::Pass,
            (true, false, Mark::Chaotic) => Verdict::Explained,
            _ => Verdict::Unexplained,
        }
    }
}

/// One pair's scenes compared.
#[derive(Clone, Debug)]
pub struct Report {
    /// The pair.
    pub occupant: Occupant,
    /// A row a scene.
    pub rows: Vec<Row>,
}

/// The device's ends, one a slot of [`super::scenes::slots`], against the CPU's, one a scene.
pub fn judge(
    scenes: &[Scene],
    occupant: Occupant,
    landing: u32,
    gpu: &[End],
    f32s: &[End],
    f64s: &[End],
) -> Report {
    let rows = scenes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let (g, a, b) = (gpu[i], f32s[i], f64s[i]);
            let within = [
                g.class == b.class,
                g.t_end.abs_diff(b.t_end) <= landing,
                f64::from(g.substeps.abs_diff(b.substeps)) <= SUBSTEPS * f64::from(b.substeps),
                g.i_max.abs_diff(b.i_max) <= 1,
                g.capped == a.capped,
            ];
            Row {
                name: s.name.clone(),
                mark: s.mark(occupant),
                gpu: g,
                f32: a,
                f64: b,
                lanes: gpu.iter().skip(i).step_by(scenes.len()).all(|e| *e == g),
                off: FIELDS
                    .iter()
                    .zip(within)
                    .filter(|(_, ok)| !ok)
                    .map(|(f, _)| f.0)
                    .collect(),
            }
        })
        .collect();
    Report { occupant, rows }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tier S, the scenes under {:?}:", self.occupant)?;
        for r in &self.rows {
            let end = |e: &End| format!("{:?} at {}, {} steps", e.class, e.t_end, e.substeps);
            write!(
                f,
                "\n  {} ({:?}): {}{}: GPU {}; f32 {}; f64 {}",
                r.name,
                r.mark,
                r.verdict(),
                if r.off.is_empty() {
                    String::new()
                } else {
                    format!(" in {}", r.off.join(", "))
                },
                end(&r.gpu),
                end(&r.f32),
                end(&r.f64),
            )?;
            if !r.lanes {
                f.write_str("; its copies end differently in different lanes")?;
            }
        }
        Ok(())
    }
}

impl Report {
    /// Panics, with the report, on an UNEXPLAINED scene, or where no scene is marked regular and so none is held.
    pub fn check(&self) {
        assert!(
            self.rows.iter().any(|r| r.mark == Mark::Regular),
            "no scene is marked regular, so nothing is held"
        );
        assert!(
            self.rows
                .iter()
                .all(|r| r.verdict() != Verdict::Unexplained),
            "a scene's end is not the CPU's\n{self}"
        );
    }
}
