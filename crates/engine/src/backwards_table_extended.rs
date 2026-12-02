//! The backwards table on an extended chart: an invariant chart with its spin edges unfolded.
//!
//! **What it holds.** The table is [`crate::backwards_table::Table`] baked on the square `[0, 1]²`, sheet 1 only
//! ([`bake`]). The chart past the square shows sheet 2 ([`crate::edge::unfold`]), which is the time reverse of sheet 1
//! at the mirrored spin: sheet 2 at `s′` is sheet 1 at `1 − s′` with every momentum negated, same positions. So a
//! state of either sheet is looked up as itself and as its time reverse ([`crate::backwards_table::Table::find_either`]),
//! and where the reverse is the nearer the state is on sheet 2 at the mirror of the node's point ([`address`]). Don't
//! bake a second table for sheet 2: the reverse of every node is already in this one, and the metric is invariant
//! under `p → −p`.
//!
//! **Period.** A pixel past the square is a repeat of one inside the unfold's period, so two samples a whole period
//! of 2 apart in `s̃` resolve to the same point and sheet; a return is the same place when its [`Address`] is the
//! sample's resolved one, which covers the period-equivalent cells.
//!
//! The plan is unclear here (what a node "returns to" for a sheet-2 sample, whose own cell is not in a table of sheet 1
//! only): chose the mirror cell read as the time reverse, because that is the one cell holding the same state.

use crate::backwards_table::{forward_of, Found, Route, Table, Vector};
use crate::edge::unfold;
use crate::edge::{Kind, Resolved, Sheet};
use kernel::chart::invariant::InvariantChart;
use kernel::decode::Ic;

/// A chart point and the sheet it is read on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Address {
    /// The chart point, in the square.
    pub at: [f64; 2],
    /// The sheet.
    pub sheet: Sheet,
}

/// One pixel of the extended chart: where it resolved, the state it shows and that state's block vector.
#[derive(Clone, Debug)]
pub struct Sample {
    /// The pixel's own chart point past the edges, resolved onto the square and a sheet.
    pub resolved: Address,
    /// The canonical state, as decoded.
    pub ic: Ic<f64>,
    /// Its block vector, none where a blend would not carry it.
    pub blocks: Option<Vector>,
}

/// The pixel at `at` of the warped chart with its `s` edges unfolded.
pub fn sample<C: InvariantChart<Param = f64>>(chart: &C, at: [f64; 2]) -> Sample {
    let r: Resolved = unfold::resolve(at, 0, Kind::Unfold, [true, true]);
    let d = unfold::decode(chart, &r);
    Sample {
        resolved: Address {
            at: r.at,
            sheet: r.sheet,
        },
        blocks: forward_of(&d.ic, d.degenerate),
        ic: d.ic,
    }
}

/// The table of sheet 1 over the square: `side × side` nodes, `keys × keys` key cells.
pub fn bake<C: InvariantChart<Param = f64>>(chart: &C, side: usize, keys: usize) -> Table {
    Table::bake(side, keys, |p| sample(chart, p).blocks)
}

/// Where a found node says the state is: sheet 1 at the node's point, or, where the time reverse was nearer, sheet 2 at
/// the point with `s` mirrored (`1 − s`, `L_z → −L_z`).
pub fn address(table: &Table, found: &Found) -> Address {
    let [s, t] = table.point(found.node);
    match found.reversed {
        false => Address {
            at: [s, t],
            sheet: Sheet::One,
        },
        true => Address {
            at: [1.0 - s, t],
            sheet: Sheet::Two,
        },
    }
}

/// A state's block vector looked up as itself and as its time reverse, and the address it names.
pub fn lookup(table: &Table, q: &Vector, route: Route) -> Option<(Found, Address)> {
    let found = table.find_either(q, route)?;
    Some((found, address(table, &found)))
}

/// The state at `address`: the chart's decode there on its sheet.
pub fn state_at<C: InvariantChart<Param = f64>>(chart: &C, address: &Address) -> Ic<f64> {
    let r = Resolved {
        at: address.at,
        sheet: address.sheet,
        applied: None,
        count: crate::edge::Count::System,
    };
    unfold::decode(chart, &r).ic
}

/// The node of `table` a state at `address` is held by: the node whose cell contains the point, on sheet 2 the node
/// whose cell contains the mirror point, whose time reverse the state is.
pub fn nearest_node(table: &Table, address: &Address) -> usize {
    let side = table.side();
    let cell = |c: f64| ((c * side as f64) as usize).min(side - 1);
    let [s, t] = address.at;
    let s = match address.sheet {
        Sheet::One => s,
        Sheet::Two => 1.0 - s,
    };
    cell(t) * side + cell(s)
}
