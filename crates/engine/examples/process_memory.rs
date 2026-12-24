//! The evidence for the share of the free memory the quads may hold and for where the cache's pressure begins
//! (`engine::memory::{budget, pressure}`): each quality tier on devices of 1, 2 and 4 GiB, its quads and kept marches
//! held to their shares in a process of its own, and that process's peak memory. `cargo xtask bench process-memory`.
//!
//! A case fits the tier to the device, marches one real `64²` quad a landing, stores its body under new keys until the
//! cache has turned over once past its share, holds real kept marches to theirs, and copies out one picture of the
//! view, as the canvas is given it. The process's fixed part, which opens no GPU here, is counted at the register's
//! figure, `MEMORY_FIXED_BYTES`.
//!
//! Criteria, fixed before the run:
//! - *The share.* A process at its cap, fixed part and all, takes at most its device's free memory less the fit's
//!   margin, at every case. Each case gives the largest share that would: what is left of the free memory over what a
//!   byte of the cap took. PASS where the register's share is at most the least of them; the share left over is what
//!   the rest of the machine has to grow into before the next reading.
//! - *The onset.* At the least cache a tier's whole view fits, the room between the onset and the cap holds the quads
//!   one frame may deliver (`Settings::in_flight`). PASS where the register's onset leaves that at every tier; the
//!   largest onset that does is printed.

use std::process::Command;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{Cancel, CpuKept, Kept};
use engine::field_service::Body;
use engine::first_slice::Quad as SliceQuad;
use engine::memory::budget::{self, Limits, Shares};
use engine::memory::estimate;
use engine::quadtree::cache::{quad_bytes, QuadCache, QuadKey, Source};
use engine::quadtree::planner::Settings;
use engine::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;
use ledger::constants::{
    MEMORY_CAP_FRACTION, MEMORY_FIT_MARGIN, MEMORY_FIXED_BYTES, MEMORY_PRESSURE_ONSET,
};

const N: usize = 64;
const DEVICES_GIB: [u64; 3] = [1, 2, 4];
/// The samples the app refines a view to, on a figure of any size.
const VIEW: [u32; 2] = [256; 2];

fn view(tier: usize) -> estimate::Settings {
    estimate::Settings {
        display: VIEW,
        render_scale: 1.0,
        copies: engine::field::ensemble::copies(budget::TIERS[tier]),
        ftle: true,
        word: true,
        carried: true,
        n: N as u32,
        checkerboard: false,
    }
}

fn anchor() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(4.0),
        ..quad.sim_key()
    }
}

/// This process's peak resident memory, in bytes: Linux's own record of it, else what is resident now.
fn peak() -> u64 {
    if let Ok(text) = std::fs::read_to_string("/proc/self/status") {
        return text
            .lines()
            .find_map(|l| l.strip_prefix("VmHWM:"))
            .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
            .map_or(0, |kib| kib * 1024);
    }
    let out = Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .expect("ps");
    let kib: u64 = String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .expect("ps prints a number");
    kib * 1024
}

fn fitted(tier: usize, gib: u64) -> (budget::Fit, Shares, usize) {
    let limits = Limits {
        available: gib << 30,
        samples: usize::MAX,
    };
    let fit = budget::fit(&view(tier), &limits, &mut budget::reserve);
    let cap = budget::cap(limits.available);
    (fit, Shares::of(cap, fit.view), cap)
}

/// Holds a case and prints the process's memory before it and at its peak, and the bytes accounted.
fn hold(tier: usize, gib: u64) {
    let (fit, shares, _) = fitted(tier, gib);
    let anchor = anchor();
    let quad = |i: usize| Quad {
        address: QuadAddress {
            level: 12,
            i: (i % 4096) as i32,
            j: (i / 4096) as i32,
        },
        n: N,
    };
    let before = peak();
    let mut marches: Vec<CpuKept> = Vec::new();
    let mut kept = 0;
    let mut body = None;
    loop {
        let mut march =
            CpuKept::new(&quad(marches.len()).sim(&anchor), [N; 2], 0).expect("a kept march");
        let stored = march
            .to(Some(1), &Cancel::new())
            .expect("the landing")
            .expect("not cancelled");
        body.get_or_insert(stored);
        if kept + march.bytes() > shares.marches {
            break;
        }
        kept += march.bytes();
        marches.push(march);
    }
    let body = Body::Stored(body.expect("a body"));
    let mut cache = QuadCache::with_budget(shares.cache);
    for i in 0..2 * shares.cache / quad_bytes(N) {
        let key = QuadKey::from(&anchor, &quad(i), Source::cpu());
        assert!(cache.insert(key, body.clone()));
    }
    let picture: Vec<Body> = (0..16 * (fit.copies + 1)).map(|_| body.clone()).collect();
    println!(
        "{before} {} {} {kept} {}",
        peak(),
        cache.bytes(),
        picture.len()
    );
}

fn measure(tier: usize, gib: u64) -> [u64; 5] {
    let out = Command::new(std::env::current_exe().expect("this program"))
        .args([tier.to_string(), gib.to_string()])
        .output()
        .expect("a process for the case");
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<u64> = text
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    numbers.try_into().unwrap_or_else(|_| {
        panic!(
            "tier {tier} on {gib} GiB failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        )
    })
}

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("a case's index"))
        .collect();
    if let [tier, gib] = args[..] {
        return hold(tier as usize, gib);
    }
    let mib = |b: u64| b as f64 / f64::from(1 << 20);
    let verdict = |ok: bool| if ok { "PASS" } else { "FAIL" };
    let (fraction, margin) = (MEMORY_CAP_FRACTION.number(), MEMORY_FIT_MARGIN.number());
    let fixed = MEMORY_FIXED_BYTES.number() as u64;
    println!(
        "tier      device  runs E    cap   quads  marches   peak  of free  largest share   (MiB)"
    );
    let mut least = f64::MAX;
    let mut over = 0;
    for tier in 0..budget::TIERS.len() {
        for gib in DEVICES_GIB {
            let (fit, _, cap) = fitted(tier, gib);
            let [before, peak, quads, marches, _] = measure(tier, gib);
            let free = gib << 30;
            let process = peak - before + fixed;
            let room = free as f64 * (1.0 - margin);
            let share = (room - fixed as f64) / (peak - before) as f64 * fraction;
            least = least.min(share);
            over += usize::from(process as f64 > room);
            println!(
                "{:<9} {gib} GiB   {:>2} → {:<2} {:>6.0} {:>6.0} {:>7.0} {:>7.0}   {:.3}    {share:.3}",
                format!("{:?}", budget::TIERS[tier]),
                view(tier).copies,
                fit.copies,
                mib(cap as u64),
                mib(quads),
                mib(marches),
                mib(process),
                process as f64 / free as f64,
            );
        }
    }
    println!(
        "the share: the least largest {least:.3}, the register's {fraction}: {} ({over} cases over their free memory less the margin)",
        verdict(over == 0 && fraction <= least)
    );
    let burst = Settings::default().in_flight * quad_bytes(N);
    let onset = MEMORY_PRESSURE_ONSET.number();
    // The room above an onset `o` where a view of `v` bytes just fits is v/o − v, so the largest o is v/(v + burst).
    let largest = (0..budget::TIERS.len())
        .map(|tier| budget::view_bytes(&view(tier)))
        .map(|v| v as f64 / (v + burst) as f64)
        .fold(f64::MAX, f64::min);
    println!(
        "the onset: a frame delivers up to {:.1} MiB, the largest onset with room for it at every tier {largest:.3}, the register's {onset}: {}",
        mib(burst as u64),
        verdict(onset <= largest)
    );
}
