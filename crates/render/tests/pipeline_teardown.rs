//! The render teardown, in a child process (TASK-M2-42, REQ-VAL-192). Render-crate tests used to pass their
//! assertions and then die by SIGSEGV on lavapipe, after libtest's `test result: ok`. The pipeline cache's compile
//! worker, a detached thread, held a clone of the device and every compiled pipeline; when it was their last holder,
//! it released them after the cache was gone: the device's and the instance's teardown, and with it the Vulkan
//! loader's dlclose of each driver and of `libvulkan.so.1`, ran on the worker while the main thread was in `exit`,
//! calling the exit handlers those libraries had registered. A handler whose library the worker had just unmapped
//! faulted. The cache's drop now joins the worker, so all of it happens before the drop returns.
//!
//! `pipeline_teardown_exits_by_status` runs that sequence, the harness dropped first and the cache last so that the
//! worker is the device's last holder, as this test binary re-run on that one test (as
//! `scratch_guard_keeps_a_failing_tests_scratch` runs its child), four children at once as a CI shard runs four tests.
//! The check fails when a child dies by a signal, naming it; when a child fails, as it does when a compiled pipeline
//! outlives the cache's drop; and when a child ran no test. Its negative controls (R-176) show each.

#![cfg(unix)]

use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Output};
use std::sync::Arc;
use std::time::Duration;

use render::assemble::{Kind, Node, Occupant, Stain, Tier};
use render::pipeline_cache::PipelineCache;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::spawn::Spawn;

/// Set in a child: what it runs ([`child`]).
const CHILD: &str = "PIPELINE_TEARDOWN_CHILD";

/// The test the children run.
const TEST: &str = "pipeline_teardown_exits_by_status";

fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
    Node {
        kind,
        occupant,
        inputs: inputs.to_vec(),
    }
}

/// `ftle` into a flat colour, the pass-through combiner, and OUT.
fn stain() -> Stain {
    let colour = "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.5, 0.25, 0.125); }";
    Stain::new(vec![
        node(Kind::Source, Occupant::Field("ftle".into()), &[]),
        node(Kind::Colour, Occupant::Custom(colour.into()), &[Some(0)]),
        node(
            Kind::Combiner,
            Occupant::Named("pass_through".into()),
            &[Some(1), None],
        ),
        node(Kind::Out, Occupant::None, &[Some(2)]),
    ])
    .unwrap_or_else(|e| panic!("{e}"))
}

/// The teardown sequence: the harness and a pipeline cache on its device, a stain compiled by the worker, then the
/// harness dropped and the cache last, so that only the cache and its worker still hold the device. The cache's drop
/// must release every pipeline the worker compiled before it returns; then the test returns to libtest, which exits.
/// With `leak`, the control, a clone of the compiled pipeline is kept past the drop, as a worker still running keeps
/// one.
fn sequence(leak: bool) {
    let h = GpuHarness::new().expect("a GPU device");
    let mut cache = PipelineCache::new(h.device());
    cache
        .request(&stain(), &[0, 1, 2, 3], Tier::FULL)
        .unwrap_or_else(|e| panic!("{e}"));
    cache.wait();
    let compiled = Arc::clone(cache.current().expect("the stain compiled"));
    let pipeline = Arc::downgrade(&compiled);
    let kept = leak.then_some(compiled);
    drop(h);
    drop(cache);
    assert!(
        pipeline.upgrade().is_none(),
        "a compiled pipeline outlived the cache's drop: another thread still holds it"
    );
    drop(kept);
}

/// Ends this process by SIGSEGV, and waits up to 10 s for it to land. The Rust runtime's own SIGSEGV handler, its
/// stack-overflow check, takes the first one sent and restores the default action, so a second one ends the process.
fn die_by_sigsegv() {
    let pid = std::process::id().to_string();
    for _ in 0..2 {
        let out = Command::new("kill")
            .args(["-s", "SEGV", &pid])
            .timed_output()
            .expect("kill ran");
        assert!(out.status.success(), "kill -s SEGV {pid} failed");
        std::thread::sleep(Duration::from_secs(1));
    }
    std::thread::sleep(Duration::from_secs(8));
    panic!("SIGSEGV never ended the child");
}

/// What a child runs, by `mode`: the teardown sequence, or, for the controls, the sequence keeping a pipeline past the
/// drop, a death by SIGSEGV or one by SIGABRT.
fn child(mode: &str) {
    match mode {
        "sequence" => sequence(false),
        "leak" => sequence(true),
        "segv" => die_by_sigsegv(),
        "abort" => std::process::abort(),
        other => panic!("no child mode {other}"),
    }
}

/// The signal's name where the check names it: SIGSEGV, the crash this check is for.
fn signal_name(signal: i32) -> &'static str {
    match signal {
        11 => " (SIGSEGV)",
        _ => "",
    }
}

/// What failed in a child's run, if anything: a signal, named; a failing status; or no test run.
fn verdict(out: &Output) -> Result<(), String> {
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    if let Some(signal) = out.status.signal() {
        return Err(format!(
            "the teardown child died by signal {signal}{}:\n{stdout}\n{stderr}",
            signal_name(signal)
        ));
    }
    if !out.status.success() {
        return Err(format!(
            "the teardown child failed, {}:\n{stdout}\n{stderr}",
            out.status
        ));
    }
    if !stdout.contains("test result: ok. 1 passed") {
        return Err(format!(
            "the teardown child ran no test:\n{stdout}\n{stderr}"
        ));
    }
    Ok(())
}

/// Runs `children` copies of `test` at once, each as this binary re-run on that one test with [`CHILD`] set to `mode`,
/// and panics with the first one's failure.
fn check(mode: &str, test: &str, children: usize) {
    let exe = std::env::current_exe().expect("the test binary");
    let outs: Vec<Output> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..children)
            .map(|_| {
                scope.spawn(|| {
                    Command::new(&exe)
                        .args([test, "--exact", "--nocapture", "--test-threads", "1"])
                        .env(CHILD, mode)
                        .timed_output()
                        .expect("the teardown child ran")
                })
            })
            .collect();
        runs.into_iter()
            .map(|r| r.join().expect("the child's thread"))
            .collect()
    });
    for out in &outs {
        if let Err(failure) = verdict(out) {
            panic!("{failure}");
        }
    }
}

#[test]
fn pipeline_teardown_exits_by_status() {
    match std::env::var(CHILD) {
        Ok(mode) => child(&mode),
        Err(_) => check("sequence", TEST, 4),
    }
}

negative_control!(
    pipeline_teardown_exits_by_status,
    "a child that dies by SIGSEGV fails the check, naming the signal",
    expected = "the teardown child died by signal 11 (SIGSEGV):",
    check("segv", TEST, 1)
);

#[cfg(feature = "controls")]
mod pipeline_teardown_other_signal {
    use super::*;
    negative_control!(
        pipeline_teardown_exits_by_status,
        "a child that dies by another signal, SIGABRT, fails the check, naming its number",
        expected = "the teardown child died by signal 6:",
        check("abort", TEST, 1)
    );
}

#[cfg(feature = "controls")]
mod pipeline_teardown_leak {
    use super::*;
    negative_control!(
        pipeline_teardown_exits_by_status,
        "a pipeline still held after the cache's drop, as by a worker left running, fails the check",
        expected = "a compiled pipeline outlived the cache's drop",
        check("leak", TEST, 1)
    );
}

#[cfg(feature = "controls")]
mod pipeline_teardown_no_test {
    use super::*;
    negative_control!(
        pipeline_teardown_exits_by_status,
        "a child whose filter matches no test fails the check",
        expected = "the teardown child ran no test",
        check("sequence", "pipeline_teardown_no_such_test", 1)
    );
}

mod teardown_by_status {

    use std::os::unix::process::ExitStatusExt;
    use std::process::{Command, Output};
    use std::sync::{Arc, Weak};
    use std::time::{Duration, Instant};

    use render::assemble::{Kind, Node, Occupant, Stain, Tier};
    use render::compositor::LAYER_FORMAT;
    use render::frame_record::RenderLoop;
    use render::pipeline_cache::{CompiledStain, PipelineCache};
    use validation::gpu::GpuHarness;
    use validation::negative_control;
    use validation::spawn::Spawn;

    /// Set in a child: the teardown variant it runs.
    const CHILD: &str = "TEARDOWN_STATUS_CHILD";

    /// The test the children run.
    const CHILD_TEST: &str = "teardown_by_status::teardown_children_exit_by_status";

    /// How long a drop may take before the check calls it hung: far above a lavapipe compile of these stains.
    const DROP_BOUND: Duration = Duration::from_secs(60);

    const KEYS: [u64; 4] = [0, 1, 2, 3];

    fn node(kind: Kind, occupant: Occupant, inputs: &[Option<usize>]) -> Node {
        Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        }
    }

    /// `ftle` into the flat colour `(r, 0.25, 0.125)`, the pass-through combiner, and OUT: a distinct stain per `r`.
    fn stain(r: f32) -> Stain {
        let colour =
            format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>({r:?}, 0.25, 0.125); }}");
        Stain::new(vec![
            node(Kind::Source, Occupant::Field("ftle".into()), &[]),
            node(Kind::Colour, Occupant::Custom(colour), &[Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(1), None],
            ),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ])
        .unwrap_or_else(|e| panic!("{e}"))
    }

    /// Compiles `stain(r)` on `cache` and waits for it: a weak handle on the compiled pipeline.
    fn compiled(cache: &mut PipelineCache, r: f32) -> Weak<CompiledStain> {
        cache
            .request(&stain(r), &KEYS, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        cache.wait();
        Arc::downgrade(cache.current().expect("the stain compiled"))
    }

    /// Queues `n` more distinct stains on `cache` without waiting: the worker is still busy with them.
    fn queue(cache: &mut PipelineCache, n: usize) {
        for i in 0..n {
            cache
                .request(&stain(0.01 * (i as f32 + 1.0)), &KEYS, Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"));
        }
    }

    /// Drops `owner` on another thread and waits up to [`DROP_BOUND`] for it to return.
    fn bounded_drop<T: Send + 'static>(owner: T) {
        let dropping = std::thread::spawn(move || drop(owner));
        let start = Instant::now();
        while !dropping.is_finished() && start.elapsed() < DROP_BOUND {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(
            dropping.is_finished(),
            "the drop did not return within {DROP_BOUND:?}"
        );
        dropping.join().expect("the drop's thread");
    }

    // ── In process ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// A cache with a compiled stain and `queued` more requests still with its worker, the harness dropped first: once the
    /// cache's drop returns, the compiled pipeline is gone. With `keep`, the control, the test keeps a clone past the drop,
    /// as a thread still holding the cache's state would.
    fn check_cache_releases(queued: usize, keep: bool) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = PipelineCache::new(h.device());
        let first = compiled(&mut cache, 0.5);
        queue(&mut cache, queued);
        let kept = if keep { first.upgrade() } else { None };
        drop(h);
        bounded_drop(cache);
        assert!(
            first.upgrade().is_none(),
            "a compiled pipeline outlived its cache's drop"
        );
        drop(kept);
    }

    #[test]
    fn teardown_cache_drop_releases_with_work_queued() {
        check_cache_releases(6, false);
    }

    negative_control!(
        teardown_cache_drop_releases_with_work_queued,
        "a pipeline still held past the drop fails the check",
        expected = "a compiled pipeline outlived its cache's drop",
        check_cache_releases(6, true)
    );

    #[test]
    fn teardown_cache_drop_releases_when_idle() {
        check_cache_releases(0, false);
    }

    negative_control!(
        teardown_cache_drop_releases_when_idle,
        "a pipeline still held past the drop fails the check",
        expected = "a compiled pipeline outlived its cache's drop",
        check_cache_releases(0, true)
    );

    /// The render loop, as `pipeline_runtime`'s rig holds it, the harness dropped before it, with a request still with
    /// the worker: once the loop's drop returns, what its cache compiled is gone. With `keep`, the control, a clone is kept.
    fn check_loop_releases(keep: bool) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, 4, 2)
            .unwrap_or_else(|e| panic!("{e}"));
        let first = compiled(rl.cache(), 0.5);
        queue(rl.cache(), 3);
        let kept = if keep { first.upgrade() } else { None };
        drop(h);
        bounded_drop(rl);
        assert!(
            first.upgrade().is_none(),
            "a compiled pipeline outlived the render loop's drop"
        );
        drop(kept);
    }

    #[test]
    fn teardown_render_loop_drop_releases() {
        check_loop_releases(false);
    }

    negative_control!(
        teardown_render_loop_drop_releases,
        "a pipeline still held past the render loop's drop fails the check",
        expected = "a compiled pipeline outlived the render loop's drop",
        check_loop_releases(true)
    );

    /// The bound itself can fire: a drop that never returns within it fails the check.
    struct Stuck(Duration);

    impl Drop for Stuck {
        fn drop(&mut self) {
            std::thread::sleep(self.0);
        }
    }

    #[test]
    fn teardown_bounded_drop_passes_a_quick_drop() {
        bounded_drop(Stuck(Duration::from_millis(1)));
    }

    #[cfg(feature = "controls")]
    mod bounded_drop_control {
        // The control's own bound: the stuck drop outlasts a shortened copy of the check.
        use super::*;

        fn bounded_drop_within(owner: Stuck, bound: Duration) {
            let dropping = std::thread::spawn(move || drop(owner));
            let start = Instant::now();
            while !dropping.is_finished() && start.elapsed() < bound {
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(
                dropping.is_finished(),
                "the drop did not return within {bound:?}"
            );
        }

        negative_control!(
            teardown_bounded_drop_passes_a_quick_drop,
            "a drop that outlasts the bound fails the check",
            expected = "the drop did not return within",
            bounded_drop_within(Stuck(Duration::from_secs(2)), Duration::from_millis(200))
        );
    }

    // ── In children ───────────────────────────────────────────────────────────────────────────────────────────────────

    /// The teardown variants a child runs, each ending by returning to libtest, which exits.
    fn variant(mode: &str) {
        match mode {
            // A compile still in flight when everything drops, the harness first.
            "inflight" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut cache = PipelineCache::new(h.device());
                queue(&mut cache, 1);
                drop(h);
                drop(cache);
            }
            // A compiled stain, then superseded requests and a prepare queued, the harness first.
            "queued" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut cache = PipelineCache::new(h.device());
                compiled(&mut cache, 0.5);
                queue(&mut cache, 5);
                cache
                    .prepare(&stain(0.75), &KEYS, Tier::FULL)
                    .unwrap_or_else(|e| panic!("{e}"));
                drop(h);
                drop(cache);
            }
            // Two caches on one device, each with a compile, dropped after the harness, the first cache first.
            "two_caches" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut a = PipelineCache::new(h.device());
                let mut b = PipelineCache::new(h.device());
                compiled(&mut a, 0.5);
                compiled(&mut b, 0.25);
                queue(&mut b, 2);
                drop(h);
                drop(a);
                drop(b);
            }
            // The render loop's cache, a request in flight, dropped after the harness, as the rig drops.
            "render_loop" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut rl = RenderLoop::new(h.device(), h.queue(), LAYER_FORMAT, 4, 2)
                    .unwrap_or_else(|e| panic!("{e}"));
                compiled(rl.cache(), 0.5);
                queue(rl.cache(), 2);
                drop(h);
                drop(rl);
            }
            // The normal order: the cache before the harness.
            "settled" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut cache = PipelineCache::new(h.device());
                compiled(&mut cache, 0.5);
                drop(cache);
                drop(h);
            }
            // The control: a real fault, as the crash was, after the work is done.
            "fault" => {
                let h = GpuHarness::new().expect("a GPU device");
                let mut cache = PipelineCache::new(h.device());
                compiled(&mut cache, 0.5);
                // SAFETY: none; this writes to an unmapped address on purpose, so that the child dies by a signal. Rust's
                // handler finds no guard page there, restores the default action and returns, and the write faults again.
                unsafe { std::ptr::write_volatile(16usize as *mut u8, 1) };
                unreachable!("the fault did not end the child");
            }
            other => panic!("no child mode {other}"),
        }
    }

    /// The signal's number, and its name where it is one the crash could be.
    fn signal_label(signal: i32) -> String {
        let name = match signal {
            11 => " (SIGSEGV)",
            6 => " (SIGABRT)",
            _ if signal == bus() => " (SIGBUS)",
            _ => "",
        };
        format!("{signal}{name}")
    }

    /// SIGBUS's number on this platform.
    fn bus() -> i32 {
        if cfg!(target_os = "linux") {
            7
        } else {
            10
        }
    }

    /// What failed in a child's run: a signal, named; a failing status; or no test run.
    fn failure(mode: &str, out: &Output) -> Option<String> {
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        if let Some(signal) = out.status.signal() {
            return Some(format!(
                "teardown child {mode} died by signal {}:\n{stdout}\n{stderr}",
                signal_label(signal)
            ));
        }
        if !out.status.success() {
            return Some(format!(
                "teardown child {mode} failed, {}:\n{stdout}\n{stderr}",
                out.status
            ));
        }
        if !stdout.contains("test result: ok. 1 passed") {
            return Some(format!(
                "teardown child {mode} ran no test:\n{stdout}\n{stderr}"
            ));
        }
        None
    }

    /// Runs every mode in `modes` as a child at once, each this binary re-run on [`CHILD_TEST`], each bounded by the
    /// confirmed spawn timeout; panics naming every child that failed.
    fn run_children(modes: &[&str]) {
        let exe = std::env::current_exe().expect("the test binary");
        let outs: Vec<(String, Output)> = std::thread::scope(|scope| {
            let runs: Vec<_> = modes
                .iter()
                .map(|&mode| {
                    let exe = &exe;
                    scope.spawn(move || {
                        let out = Command::new(exe)
                            .args([CHILD_TEST, "--exact", "--nocapture", "--test-threads", "1"])
                            .env(CHILD, mode)
                            .timed_output()
                            .unwrap_or_else(|e| {
                                panic!("teardown child {mode} did not finish: {e}")
                            });
                        (mode.to_string(), out)
                    })
                })
                .collect();
            runs.into_iter()
                .map(|r| r.join().expect("the child's thread"))
                .collect()
        });
        let failures: Vec<String> = outs
            .iter()
            .filter_map(|(mode, out)| failure(mode, out))
            .collect();
        assert!(failures.is_empty(), "{}", failures.join("\n----\n"));
    }

    #[test]
    fn teardown_children_exit_by_status() {
        match std::env::var(CHILD) {
            Ok(mode) => variant(&mode),
            Err(_) => run_children(&[
                "inflight",
                "queued",
                "two_caches",
                "render_loop",
                "settled",
                "inflight",
                "queued",
                "render_loop",
            ]),
        }
    }

    negative_control!(
        teardown_children_exit_by_status,
        "a child that faults among children that exit cleanly fails the check, naming SIGSEGV",
        expected = "teardown child fault died by signal 11 (SIGSEGV)",
        run_children(&["settled", "fault", "inflight"])
    );
}
