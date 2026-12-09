//! `cargo xtask bench time-column`: what a time-axis column costs on the default occupant (Heggie × RK4), against the
//! plain render it replaces, with the row store's bytes beside it. A measurement: it reports, and never fails on the
//! number.
//!
//! **The criterion, written before the run** (the chart-composition checks' C2 and C3, re-measured on the default
//! occupant at `Δ_sync` row spacing): a column that stops on every boundary costs at most 1.05 times one render to the
//! same top (C2, median of 5 interleaved); and a column costs at most a quarter of the renders that read the same rows
//! one by one (C3, `H/4` columns' worth of renders, measured on a sample of the rows and scaled).
//!
//! **What it times.** 16 columns of a field marched on one thread to `T = 13`: `Column::poll` to done over every
//! boundary, a `Marcher::sample` to the top, and a sample of renders ending on single boundaries (`with_top`). The
//! store's bytes are the entries held times the record's size. **The GPU arm is not here:** the host's lanes are the
//! only dispatch on main, so a device column has no path to measure yet; run it on the owner's Mac once a device
//! dispatch runs the column's slots.

use std::hint::black_box;
use std::time::Instant;

use engine::contract::sim_config::{
    EscapeRule, Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use engine::field::rows::Column;
use engine::field::{Marcher, Poll, Record};
use engine::first_slice::Quad;
use kernel::chart::Latent;

/// The horizon the plan quotes a column's cost at.
const T: f64 = 13.0;
/// The columns timed.
const SIZE: [usize; 2] = [4, 4];
/// Interleaved passes.
const PASSES: usize = 5;
/// Rows sampled for the naive cost, spread over the boundaries.
const SAMPLED: usize = 8;

fn sim() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    let mut sim = SimConfig {
        horizon: Horizon { t: T },
        ..quad.sim_key()
    };
    sim.integrator = Integrator {
        regularisation: Regularisation::Heggie,
        stepper: Stepper::Rk4,
    };
    sim.escape.rule = EscapeRule::Fewbody;
    sim.escape.stop_on_escape = false;
    sim
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() -> Result<(), String> {
    let sim = sim();
    let marcher = Marcher::new(&sim, SIZE, true).map_err(|e| e.to_string())?;
    let top = marcher.top();
    let columns = SIZE[0] * SIZE[1];
    let rows: Vec<u32> = (0..=top).collect();
    println!(
        "{columns} columns, T = {T}, {top} boundaries at the sync quantum, a row on every one (the default occupant's rows)"
    );

    let (mut column_ms, mut render_ms) = (Vec::new(), Vec::new());
    let mut held = 0usize;
    for _ in 0..PASSES {
        let start = Instant::now();
        held = 0;
        for i in 0..columns {
            let mut column = Column::new(i, rows.len());
            column.window(&rows).map_err(|e| format!("{e:?}"))?;
            while column.poll(&marcher, u32::MAX).map_err(|e| e.to_string())? != Poll::Done {}
            held += column.store().len();
        }
        column_ms.push(start.elapsed().as_secs_f64() * 1e3);
        let start = Instant::now();
        for i in 0..columns {
            black_box(marcher.sample(i).map_err(|e| e.to_string())?);
        }
        render_ms.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let (column, render) = (median(column_ms), median(render_ms));
    println!(
        "column to the top with every row: {:.2} ms for {columns} columns; one render to the top: {:.2} ms; ratio {:.2} (C2 limit 1.05)",
        column, render, column / render
    );

    let sampled: Vec<u32> = (0..SAMPLED as u32)
        .map(|s| (top * (s + 1)) / (SAMPLED as u32 + 1))
        .collect();
    let ending: Vec<Marcher> = sampled
        .iter()
        .map(|&row| {
            Marcher::new(&sim, SIZE, true)
                .map(|m| m.with_top(row))
                .map_err(|e| e.to_string())
        })
        .collect::<Result<_, _>>()?;
    let start = Instant::now();
    for i in 0..columns {
        for m in &ending {
            black_box(m.sample(i).map_err(|e| e.to_string())?);
        }
    }
    let naive = start.elapsed().as_secs_f64() * 1e3 / SAMPLED as f64 * rows.len() as f64;
    println!(
        "{} renders ending on single rows, scaled to {} rows: {:.2} ms, {:.1} columns' worth (C3 wants at least {:.1})",
        SAMPLED * columns,
        rows.len(),
        naive,
        naive / column,
        rows.len() as f64 / 4.0
    );
    println!(
        "row store: {} entries over {columns} columns, {} B each, {:.1} KB; the GPU arm waits for a device dispatch",
        held,
        std::mem::size_of::<Record>(),
        (held * std::mem::size_of::<Record>()) as f64 / 1024.0
    );
    Ok(())
}
