//! The readback on this machine's GPU, with no kernel module: a spinning shader stands in for a round of the march.
//!
//! Run these a process a test, as `cargo nextest` does: tests that share a process share its one device, and on lavapipe
//! another test's `submit` holds the device's lock until the dispatch before it is done.
//!
//! Pass criteria, written before the runs:
//!
//! - While a worker waits for a dispatch of at least [`LONG`], another thread that destroys a buffer on the same device,
//!   as a frame's `present` does to its texture, is never held longer than a quarter of the dispatch. Control: the worker
//!   waiting in the driver, which holds it for the rest of the dispatch.
//! - Words asked of k buffers of unequal sizes, and of ranges within them, come back by position, each section its own
//!   range's words. Control: the sections asked for in another order than they are checked in.
//! - Two readbacks waiting at once are each answered with their own words, the later submitted taken first, and a readback
//!   given up answers again when used again. Control: the two answers taken for each other.
//! - A readback whose staging buffer is gone, as on a lost device, answers with an error, and giving it up raises none.
//!   Control: the buffer unmapped with no error scope about it.
//! - No source of the engine or of the window's frame waits in the driver but those [`WAITS`] names, none of which the
//!   march or a frame calls. Control: a file with such a wait in it.

use std::path::Path;
use std::time::{Duration, Instant};

use super::Readback;
use crate::compute::{pipeline, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;
use validation::gpu::GpuHarness;

/// The shortest dispatch the first criterion is judged on.
const LONG: Duration = Duration::from_millis(400);

/// One thread that adds `count` times, the sum written so no compiler drops the loop.
const SPIN: &str = "
@group(0) @binding(0) var<storage, read_write> spin: array<u32, 2>;
@compute @workgroup_size(1)
fn main() {
    var x = spin[0];
    for (var i = 0u; i < spin[1]; i++) { x = x * 1664525u + 1013904223u; x ^= x >> 13u; }
    spin[0] = x;
}";

fn harness() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn buffer(h: &GpuHarness, words: &[u32]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    h.device()
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        })
}

/// The spinning dispatch, recorded over a buffer that says how long.
struct Spin {
    kernel: ComputeKernel,
}

impl Spin {
    fn new(h: &GpuHarness) -> Self {
        let shader = ComputeShader {
            label: "spin",
            wgsl: SPIN,
            entry: "main",
        };
        // Whole numbers only, so the setting changes nothing; on, no backend asks a feature of the device for it.
        let kernel = pipeline(h.device(), &shader, FastMath::On).unwrap_or_else(|e| panic!("{e}"));
        Self { kernel }
    }

    fn record(&self, h: &GpuHarness, over: &wgpu::Buffer) -> wgpu::CommandEncoder {
        let bindings = self
            .kernel
            .bind(h.device(), &[&[over]])
            .unwrap_or_else(|e| panic!("{e}"));
        let mut encoder = h.device().create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.kernel.set(&mut pass, &bindings);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder
    }

    /// A loop count whose dispatch took twice [`LONG`] or more, doubled up to it, so no dispatch runs for seconds. A
    /// stall of the machine can make a shorter one look it, so [`check_holds_up_no_thread`] judges by its own dispatch.
    fn long(&self, h: &GpuHarness) -> u32 {
        let mut count = 1 << 16;
        loop {
            let over = buffer(h, &[1, count]);
            let begun = Instant::now();
            Readback::whole(h.device(), &[&over])
                .read_after(h.queue(), self.record(h, &over))
                .wait(h.device())
                .expect("the spin's words");
            if begun.elapsed() >= LONG * 2 {
                return count;
            }
            count = count.checked_mul(2).expect("a loop count");
        }
    }
}

/// The longest another thread's `destroy` took while a worker was in `wait` for a dispatch of `count` loops, and how long
/// that dispatch took.
fn held_up(
    h: &GpuHarness,
    spin: &Spin,
    count: u32,
    wait: fn(super::Pending<'_>, &wgpu::Device),
) -> (Duration, Duration) {
    let over = buffer(h, &[1, count]);
    let readback = Readback::whole(h.device(), &[&over]);
    std::thread::scope(|s| {
        let begun = Instant::now();
        let pending = readback.read_after(h.queue(), spin.record(h, &over));
        let device = h.device();
        let worker = s.spawn(move || {
            wait(pending, device);
            begun.elapsed()
        });
        // Until the worker is inside its wait.
        std::thread::sleep(LONG / 8);
        let mut worst = Duration::ZERO;
        while !worker.is_finished() {
            let call = Instant::now();
            buffer(h, &[0]).destroy();
            worst = worst.max(call.elapsed());
            std::thread::sleep(Duration::from_millis(1));
        }
        (worst, worker.join().expect("the worker"))
    })
}

fn check_holds_up_no_thread(wait: fn(super::Pending<'_>, &wgpu::Device)) {
    let h = harness();
    let spin = Spin::new(&h);
    let mut count = spin.long(&h);
    let (worst, dispatch) = loop {
        let (worst, dispatch) = held_up(&h, &spin, count, wait);
        if dispatch >= LONG {
            break (worst, dispatch);
        }
        println!("readback: {dispatch:?} is too short to judge; twice the loops");
        count = count.checked_mul(2).expect("a loop count");
    };
    println!(
        "readback: a dispatch of {:.0} ms held another thread's destroy {:.2} ms at worst (line {:.0} ms)",
        dispatch.as_secs_f64() * 1e3,
        worst.as_secs_f64() * 1e3,
        dispatch.as_secs_f64() * 250.0
    );
    assert!(
        worst <= dispatch / 4,
        "a thread that destroys a buffer waited for the GPU"
    );
}

#[test]
fn a_waiting_readback_holds_up_no_other_thread() {
    check_holds_up_no_thread(|pending, device| {
        pending.wait(device).expect("the words");
    });
}

validation::negative_control!(
    a_waiting_readback_holds_up_no_other_thread,
    "the worker waits in the driver",
    expected = "a thread that destroys a buffer waited for the GPU",
    {
        check_holds_up_no_thread(|pending, device| {
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the wait");
            pending
                .ready(device)
                .expect("the words")
                .expect("the words");
        });
    }
);

/// Buffers of unequal sizes, each word naming its buffer and place.
fn named(h: &GpuHarness) -> Vec<(Vec<u32>, wgpu::Buffer)> {
    [5u32, 1, 64, 3]
        .iter()
        .enumerate()
        .map(|(b, &n)| {
            let words: Vec<u32> = (0..n).map(|i| (b as u32 + 1) << 16 | i).collect();
            let held = buffer(h, &words);
            (words, held)
        })
        .collect()
}

fn check_positional(order: [usize; 4]) {
    let h = harness();
    let all = named(&h);
    let encoder = |h: &GpuHarness| h.device().create_command_encoder(&Default::default());
    let buffers: Vec<_> = order.iter().map(|&b| &all[b].1).collect();
    let got = Readback::whole(h.device(), &buffers)
        .read_after(h.queue(), encoder(&h))
        .wait(h.device())
        .expect("the words");
    let want: Vec<_> = all.iter().map(|(w, _)| w.clone()).collect();
    assert_eq!(got, want, "a section holds another's words");
    let ranges = Readback::new(h.device(), &[(&all[2].1, 40, 8), (&all[0].1, 4, 12)])
        .read_after(h.queue(), encoder(&h))
        .wait(h.device())
        .expect("the words");
    assert_eq!(
        ranges,
        [all[2].0[10..12].to_vec(), all[0].0[1..4].to_vec()],
        "a range holds other words than its own"
    );
}

#[test]
fn readback_positional() {
    check_positional([0, 1, 2, 3]);
}

validation::negative_control!(
    readback_positional,
    "the sections asked for in another order than they are checked in",
    expected = "a section holds another's words",
    {
        check_positional([1, 0, 2, 3]);
    }
);

fn check_two_at_once(swapped: bool) {
    let h = harness();
    let all = named(&h);
    let encoder = |h: &GpuHarness| h.device().create_command_encoder(&Default::default());
    let (first, second) = (
        Readback::whole(h.device(), &[&all[0].1]),
        Readback::whole(h.device(), &[&all[2].1]),
    );
    let one = first.read_after(h.queue(), encoder(&h));
    let two = second.read_after(h.queue(), encoder(&h));
    let two = two.wait(h.device()).expect("the words");
    let one = one.wait(h.device()).expect("the words");
    let (one, two) = if swapped { (two, one) } else { (one, two) };
    assert_eq!(
        one[0], all[0].0,
        "a readback was answered with another's words"
    );
    assert_eq!(
        two[0], all[2].0,
        "a readback was answered with another's words"
    );
    drop(first.read_after(h.queue(), encoder(&h)));
    let again = first
        .read_after(h.queue(), encoder(&h))
        .wait(h.device())
        .expect("a readback given up answers when used again");
    assert_eq!(
        again[0], all[0].0,
        "the readback used again reads other words"
    );
}

#[test]
fn two_readbacks_at_once_are_each_answered_with_their_own_words() {
    check_two_at_once(false);
}

validation::negative_control!(
    two_readbacks_at_once_are_each_answered_with_their_own_words,
    "the two answers taken for each other",
    expected = "a readback was answered with another's words",
    {
        check_two_at_once(true);
    }
);

fn check_lost(give_up: fn(&Readback)) {
    let h = harness();
    let words = buffer(&h, &[1, 2, 3]);
    let readback = Readback::whole(h.device(), &[&words]);
    let pending = readback.read_after(
        h.queue(),
        h.device().create_command_encoder(&Default::default()),
    );
    readback.staging.destroy();
    let answer = pending.wait(h.device());
    println!("readback: a lost buffer answers {answer:?}");
    assert!(answer.is_err(), "a lost buffer was read");
    give_up(&readback);
}

#[test]
fn a_readback_whose_buffer_is_lost_answers_with_an_error() {
    check_lost(|_| ());
}

validation::negative_control!(
    a_readback_whose_buffer_is_lost_answers_with_an_error,
    "the buffer unmapped with no error scope",
    expected = "wgpu error: Validation Error",
    {
        check_lost(|readback| readback.staging.unmap());
    }
);

/// The files that wait in the driver, and when: the decode kernel's own dispatches and the bring-up check, which only
/// tests and gates run; the capture command and the bench, which draw no window; and the image export, asked for by hand.
const WAITS: [&str; 5] = [
    "engine/src/bringup.rs",
    "engine/src/decode_dispatch.rs",
    "gui/src/bench.rs",
    "gui/src/capture.rs",
    "gui/src/share.rs",
];

/// The files under `dir`, tests left out, that ask the driver to wait.
fn waiting(dir: &Path, found: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("{}: {e}", dir.display())) {
        let path = entry.expect("a directory entry").path();
        let name = path.to_string_lossy().replace('\\', "/");
        if path.is_dir() {
            if !name.ends_with("/tests") {
                waiting(&path, found);
            }
        } else if name.ends_with(".rs") && !name.ends_with("/tests.rs") {
            let code = std::fs::read_to_string(&path).expect("a source file");
            let waits = |line: &str| {
                let code = line.split("//").next().unwrap_or_default();
                code.contains("wait_indefinitely") || code.contains("PollType::Wait")
            };
            if code.lines().any(waits) {
                found.push(name);
            }
        }
    }
}

fn check_no_wait(dirs: &[&Path]) {
    let mut found = Vec::new();
    for dir in dirs {
        waiting(dir, &mut found);
    }
    assert!(
        !dirs.is_empty()
            && found
                .iter()
                .filter(|f| WAITS.iter().any(|w| f.ends_with(w)))
                .count()
                == WAITS.len(),
        "a file listed as waiting does not: {found:?}"
    );
    found.retain(|f| !WAITS.iter().any(|w| f.ends_with(w)));
    assert!(found.is_empty(), "waits in the driver: {found:?}");
}

#[test]
fn no_march_or_frame_waits_in_the_driver() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    check_no_wait(&[&crates.join("engine/src"), &crates.join("gui/src")]);
}

validation::negative_control!(
    no_march_or_frame_waits_in_the_driver,
    "a source file that waits in the driver",
    expected = "waits in the driver",
    {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let planted = std::env::temp_dir().join(format!("prin-waits-{}", std::process::id()));
        std::fs::create_dir_all(&planted).expect("a folder");
        std::fs::write(
            planted.join("march.rs"),
            "device.poll(wgpu::PollType::wait_indefinitely());",
        )
        .expect("a file");
        check_no_wait(&[
            &crates.join("engine/src"),
            &crates.join("gui/src"),
            &planted,
        ]);
    }
);
