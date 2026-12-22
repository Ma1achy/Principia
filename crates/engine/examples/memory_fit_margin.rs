//! The evidence for the memory-fit margin and the fixed part of a process estimate (`engine::memory::estimate`): each
//! quality tier at three displays, allocated and written on this machine's GPU in a process of its own, and that
//! process's resident memory against the estimate. `cargo xtask bench memory-fit-margin`.
//!
//! A case holds what the estimate counts: the states, words, descriptors and carried states in 128 MiB buffers, the
//! reductions, the compositor's layers and three display-sized surfaces, and one quad's readback buffer at the
//! largest tier. Criterion, fixed before the run: the fixed part is a 1 × 1 case's memory less its own terms, to the
//! next 64 MiB; the margin is the largest of measured over estimated less one, with that fixed part, to the next 5 %
//! and at least 5 %. The register's constants PASS when every case measured fits in its estimate with the margin.
//!
//! A case estimated at over 60 % of the machine's available memory is skipped and named. Resident memory holds the
//! GPU's allocations only where the two share memory (a software adapter, an integrated GPU whose driver maps them),
//! so the allocator's own total is printed beside it where the backend reports one.

use std::process::Command;

use engine::memory::estimate::{Estimate, Settings};
use kernel::payload::SIM_STATE_FTLE_SIZE;
use ledger::constants::{MEMORY_FIT_MARGIN, MEMORY_FIXED_BYTES};
use render::compositor::{Compositor, LAYER_FORMAT};
use validation::gpu::GpuHarness;

const DISPLAYS: [[u32; 2]; 3] = [[1920, 1080], [2560, 1440], [3840, 2160]];
/// memory_tiers §4's tiers: the name, the render scale, `E`, the FTLE tier, the word.
const TIERS: [(&str, f64, u32, bool, bool); 6] = [
    ("Potato", 0.25, 0, false, false),
    ("Low", 0.5, 0, false, true),
    ("Medium", 0.75, 1, true, true),
    ("High", 1.0, 3, true, true),
    ("Ultra", 1.0, 7, true, true),
    ("Extreme", 1.0, 15, true, true),
];
const SHARD: u64 = 128 << 20;
const N: u32 = 64;
const FIXED_STEP: u64 = 64 << 20;
const MARGIN_STEP: f64 = 0.05;
const MOST_OF_AVAILABLE: f64 = 0.6;

fn settings(tier: usize, display: [u32; 2]) -> Settings {
    let (_, render_scale, copies, ftle, word) = TIERS[tier];
    Settings {
        display,
        render_scale,
        copies,
        ftle,
        word,
        carried: true,
        n: N,
        checkerboard: false,
    }
}

/// The smallest case: one pixel, with nothing optional on.
fn smallest() -> Settings {
    Settings {
        carried: false,
        ..settings(0, [1, 1])
    }
}

/// A command's output as a number.
fn asked(program: &str, args: &[&str]) -> u64 {
    let out = Command::new(program)
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("{program}: {e}"));
    let text = String::from_utf8_lossy(&out.stdout);
    text.trim()
        .parse()
        .unwrap_or_else(|e| panic!("{program} printed {text:?}: {e}"))
}

/// This process's resident memory, in bytes.
fn resident() -> u64 {
    1024 * asked("ps", &["-o", "rss=", "-p", &std::process::id().to_string()])
}

/// The memory a new process could take, in bytes: Linux's own figure, else the machine's whole memory.
fn available() -> u64 {
    match std::fs::read_to_string("/proc/meminfo") {
        Ok(text) => text
            .lines()
            .find_map(|l| l.strip_prefix("MemAvailable:"))
            .and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok())
            .map(|kib| kib * 1024)
            .expect("MemAvailable"),
        Err(_) => asked("sysctl", &["-n", "hw.memsize"]),
    }
}

/// Allocates and writes a case, then prints this process's resident memory and the allocator's total.
fn hold(s: &Settings) {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let (device, queue) = (h.device(), h.queue());
    let e = s.estimate();
    let mut encoder = device.create_command_encoder(&Default::default());
    let mut buffers = Vec::new();
    for bytes in [e.state, e.word, e.descriptor, e.carried, e.reduction] {
        let mut left = bytes.next_multiple_of(4);
        while left > 0 {
            let size = left.min(SHARD);
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("payload"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            encoder.clear_buffer(&buffer, 0, None);
            buffers.push(buffer);
            left -= size;
        }
    }
    let readback = u64::from(N * N * (TIERS[5].2 + 1)) * SIM_STATE_FTLE_SIZE as u64;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback"),
        size: readback,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.clear_buffer(&staging, 0, None);
    let compositor =
        Compositor::new(device, wgpu::TextureFormat::Rgba8Unorm).unwrap_or_else(|e| panic!("{e}"));
    let [w, height] = s.render_size();
    let layers = compositor.layers(device, w, height);
    let surfaces: Vec<wgpu::TextureView> = (0..3)
        .map(|_| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("display surface"),
                    size: wgpu::Extent3d {
                        width: s.display[0],
                        height: s.display[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: LAYER_FORMAT,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        })
        .collect();
    let targets = [layers.fresh(), layers.backdrop(), layers.scratch()];
    for view in targets.into_iter().chain(&surfaces) {
        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("write a target"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
    }
    queue.submit([encoder.finish()]);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the writes finish");
    let allocator = device
        .generate_allocator_report()
        .map_or(0, |r| r.total_reserved_bytes);
    println!("{} {allocator}", resident());
}

/// A case held in a process of its own: its resident memory and the allocator's total, in bytes.
fn measure(case: &[String]) -> (u64, u64) {
    let out = Command::new(std::env::current_exe().expect("this program"))
        .args(case)
        .output()
        .expect("a process for the case");
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<u64> = text
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect();
    match numbers[..] {
        [resident, allocator] if out.status.success() => (resident, allocator),
        _ => panic!(
            "case {case:?} failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ),
    }
}

/// An estimate's terms without the fixed part.
fn terms(e: &Estimate) -> u64 {
    e.process() - e.fixed
}

fn main() {
    let args: Vec<usize> = std::env::args()
        .skip(1)
        .map(|a| a.parse().expect("a case's index"))
        .collect();
    match args[..] {
        [] => {}
        [_] => return hold(&smallest()),
        [tier, display, ..] => return hold(&settings(tier, DISPLAYS[display])),
    }

    let adapter = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    println!("adapter: {:?}", adapter.adapter_info());
    drop(adapter);
    let mib = |bytes: u64| bytes as f64 / f64::from(1 << 20);
    let (bare, _) = measure(&["0".to_owned()]);
    let own = bare.saturating_sub(terms(&smallest().estimate()));
    let fixed = own.next_multiple_of(FIXED_STEP);
    println!(
        "fixed: {:.1} MiB measured at 1 × 1, {:.0} MiB to the next step",
        mib(own),
        mib(fixed)
    );
    println!("tier      display     estimate   resident  allocator   ratio   (MiB)");
    let (mut worst, mut held, mut over) = (f64::MIN, 0, 0);
    for (tier, row) in TIERS.iter().enumerate() {
        for (d, display) in DISPLAYS.iter().enumerate() {
            let e = settings(tier, *display).estimate();
            let estimate = terms(&e) + fixed;
            let name = format!("{:<9} {}x{}", row.0, display[0], display[1]);
            let room = available();
            if estimate as f64 > MOST_OF_AVAILABLE * room as f64 {
                println!(
                    "{name}  {:>9.1}   skipped: over 60 % of the {:.0} MiB available",
                    mib(estimate),
                    mib(room)
                );
                continue;
            }
            let (resident, allocator) = measure(&[tier.to_string(), d.to_string()]);
            let ratio = resident as f64 / estimate as f64;
            worst = worst.max(ratio);
            held += 1;
            over += usize::from(resident > e.with_margin());
            println!(
                "{name}  {:>9.1}  {:>9.1}  {:>9.1}  {ratio:.4}",
                mib(estimate),
                mib(resident),
                mib(allocator)
            );
        }
    }
    let margin = (((worst - 1.0) / MARGIN_STEP).ceil() * MARGIN_STEP).max(MARGIN_STEP);
    println!("largest measured over estimated: {worst:.4} over {held} cases");
    println!("proposed: fixed {fixed} bytes, margin {margin:.2}");
    println!(
        "the register's fixed {} bytes and margin {}: {} ({over} of {held} cases over)",
        MEMORY_FIXED_BYTES.number(),
        MEMORY_FIT_MARGIN.number(),
        if over == 0 { "PASS" } else { "FAIL" }
    );
}
