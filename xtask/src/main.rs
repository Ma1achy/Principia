use std::path::{Path, PathBuf};
use std::process::ExitCode;

use xtask::controls::{Mode, Partition};
use xtask::deps::{self, CompileCheck, Metadata};
use xtask::workspace_manifest;

const USAGE: &str = "\
Usage: cargo xtask <command>

Commands:
  web-skeleton [--out <dir>]      build the v1 web skeleton's site into <dir> (target/web-skeleton by default): the gui
                                  crate for wasm32-unknown-unknown, its bindings by wasm-bindgen at the pinned version,
                                  and web/skeleton's files; deployed by hand only, through pages.yml (R-627)
  bench (<bench> | --all) [--bless]
                                  run a fixed benchmark headless on the GPU (or every registered one), write its
                                  profiler schema v1 trace to target/bench/<bench>.jsonl and compare it with
                                  fixtures/bench/<bench>/baseline.json through `prin profile diff`, every rise in a
                                  scope's p95 listed (telemetry §1.1); --bless writes the trace as the baseline first.
                                  Not in `ci` nor any hosted workflow: run on the human's Mac (R-186).
                                  `hover-computeic` is a CPU bench, engine's example: computeIC at t = 50 on
                                  one core timed against a 60 fps frame, printed; no kernel build, trace or
                                  baseline, and it never fails on the number
                                  `telemetry-overhead` is a CPU bench, engine's example: filling and writing one
                                  frame's record timed against 1 % of a 60 Hz frame; printed, never gated
                                  `path_cover` is a CPU bench, engine's example: one coarse cover of a blend (240 x
                                  135 samples) timed against its 4 ms chart-side target, and the whole frame; printed
                                  `contour_pass` is a CPU bench, engine's example: the contour sets' lines over the grid
                                  drawn while the view moves, 960 x 540, timed against 8.3 ms, half a frame; printed
                                  `dispatch-chunk` is engine's example on the GPU (kernel built first): the chunked
                                  survey's per-chunk durations on this machine's adapter against the chunk bound,
                                  printed, never gated; run it on the Mac (Metal), never on a hosted runner
  build-kernel [--bless]          compile crates/kernel to SPIR-V with rust-gpu (target/spirv/kernel.spv) and
                                  translate it to WGSL with naga (target/spirv/kernel.wgsl, and the read-back's
                                  entries apart in target/spirv/branch_read.wgsl, the parity
                                  harness's in target/spirv/parity.wgsl, the survey's in
                                  target/spirv/survey.wgsl; and each other pair's own module, built in parallel,
                                  as target/spirv/variants/<regularisation>/<stepper>/survey[_ftle].{spv,wgsl},
                                  PRIN_KERNEL_JOBS of them at a time); refuses when
                                  rust-gpu's backend needs another nightly than rust-toolchain.toml pins
                                  (canonical_spec §1 item 2); fails when a fragment snippet lifted from the
                                  translation (crates/render/wgsl/decode.wgsl, encode.wgsl, project.wgsl,
                                  crates/ledger/wgsl/shape.wgsl) differs from the checked-in file; --bless writes
                                  them (R-116)
  build-kernel --cache-dir <dir>  the same, but taking the four outputs from <dir>/<kernel source hash>/ when that
                                  entry is whole (the fragment snippets still checked against its SPIR-V), and
                                  storing them there after a build; plain build-kernel does the same with
                                  PRIN_KERNEL_CACHE=<dir> set, as CI sets it (TASK-M0-77)
  shards --list <json> --times <file> --shard <k>/<n>
  shards --filters <file> --ran <nextest log>
                                  print the nextest filters of CI's test shard k of n, a line each: the tests of
                                  <json>, a `cargo nextest list --message-format json`, balanced by the seconds in
                                  <file>, every test in one shard
  kernel-src-hash                 print the kernel's source hash, the key of the compiled kernel's cache in CI and on
                                  the Windows runner (TASK-M0-77)
  ci-cache-trim --root <dir> --target-cap-gb <n> --keep-kernels <n> [--keep <dir>]
                                  trim the Windows runner's compile cache: <dir>/target's folders, oldest first, to
                                  the cap, <dir>/kernel's entries to the newest n, never <dir> --keep names (TASK-M0-77)
  ci [--list | --partition <k>/<n>]
                                  run every registered per-push runner, in order (R-177); --list runs each
                                  runner's listing-only form, which runs no control (R-235); --partition runs
                                  shard k of n: controls on its slice, build-kernel, and the other runners in
                                  shard 1 only (R-360)
  codegen                         regenerate the checked-in generated files from the layout table; refuses when
                                  an entry lacks a §3.8 key, naming the field and the key (dd_generation_root §3.8)
  controls [--list] [--package <name>,...] [--partition <k>/<n>] [--manifest-path <Cargo.toml>]
                                  check that every test of each crate declaring the `controls` feature has a
                                  negative control that makes it fail (REQ-VAL-147, R-199, R-201); on this
                                  workspace or on <Cargo.toml>'s; a crate without the feature is skipped (R-176);
                                  --list lists each test's controls and checks the listing, running none (R-226);
                                  --package checks only the packages named, and refuses a name that isn't one
                                  declaring the feature;
                                  --partition runs, or lists, only the k-th of n slices of the controls, by a
                                  stable hash of the control name (R-360)
  deps [--metadata <file> | --manifest-path <Cargo.toml>]
                                  check the workspace crate graph against systems_architecture §7.1, and
                                  that no unit test of kernel or ledger uses validation, by compiling them
                                  without it (R-187, R-191); reads `cargo metadata --format-version 1` on
                                  this workspace or on <Cargo.toml>'s, or reads <file>, a metadata fixture
                                  (the compile check is then skipped)
  gate (<gate> [<flags>] | --all | --list)
                                  run the numerical gate <gate>, or every registered gate, on its inputs in
                                  fixtures/gates/<gate>/, against the threshold its gate.json names by requirement
                                  id, writing each report under target/gates/; fails naming each input whose outcome
                                  is not its expected one (TASK-M0-05); --list lists the gates and runs none; what
                                  follows a measurement gate's name is its flags, cross-backend-branches' --write-inputs,
                                  --record <file> [--cpu-f32] [--hardware-label <label>] and --compare <records>
                                  gate replication --target <id> [--propose | --render] scores an external target:
                                  PASS, EXPLAINED DIVERGENCE or UNEXPLAINED, exiting 0 on each; it fails on an unknown
                                  id or a target whose control does not fire. gate burrau-smoke runs SP-1; --target
                                  SP-2 and --target PL-8a run the other Burrau anchors, --propose after one its proposal
  golden (<suite> | --all | --list)
                                  render each case of fixtures/golden/<suite>/ (or of every suite) with native wgpu
                                  offscreen, compare it with its reference to the tolerance its requirement id
                                  gives, and write the difference image and summary under target/golden/ (R-110);
                                  --list loads and checks every case and lists it, opening no device
  golden bodyplane [--propose]    compare the kernel's body plane with the Python reference's recorded fixture,
                                  fixtures/golden/bodyplane/; --propose prints the calibration
  golden embed-roundtrip          embed a payload in a share PNG, read it back and compare it bitwise at every supported
                                  resolution, fixtures/golden/embed-roundtrip/
  golden repro <suite>/<case> --vary <field>=<a>,<b>
                                  render two arms differing in exactly one field (a pair differing in more is
                                  refused), and report the RGB values along the case's lines and one column per
                                  symptom per arm (philosophy §4.3a; pitfalls §8)
  lint builtin                    fail on a shipped node's id, or a match on `Builtin`, outside the registry and the
                                  saved-form reader (node SDK §4)
  lint constants                  fail on a numeric const or static in crates/{kernel,ledger,engine} not read
                                  from the constants register, naming file and line (dd_generation_root §3.8)
  lint wgsl                       parse the generated WGSL with naga and fail, naming the rule, on an extractBits
                                  argument not u32, any f64, `enable f16`, r/p/r_sh/p_sh not array<vec2<f32>, 3>,
                                  a word buffer not bound on its own and indexed per copy (REQ-RENDER-001), a
                                  buffer off the ledger's binding table (simstate_buffer @group(1) @binding(0),
                                  word_buffer @group(1) @binding(1)), a generated SIMSTATE_/WORD_GROUP or _BINDING
                                  constant unequal to its attribute, a binding in group 0 (bindings, R-343), or
                                  either buffer used outside the read side's sample_read (sample-only, R-343,
                                  R-378), a whole stored struct loaded from simstate_buffer, or the two buffers
                                  read at different indices (per-member, R-378); and,
                                  in every WGSL file under crates/render/frag/ and crates/render/shaders/ (the
                                  shared library, linted after the prelude), naming file, line and rule and a
                                  bit-pattern test as the fix: isinf or isnan, a comparison against an inf or NaN
                                  constant, a float compared with itself, or a comparison against a finite-max
                                  stand-in, ±65504 or ±3.40282347e38 (REQ-RENDER-083, R-351, R-352)
  lint compute-pipelines          fail on a compute pipeline created, or wgpu's passthrough used, outside the
                                  compute entry point (crates/engine/src/compute.rs), or a vertex or fragment
                                  pipeline beside its passthrough, naming file, line and identifier (R-297)
  lint no-alloc                   fail on `Vec`, `Box` or `dyn`, `std::` or `alloc::`, or `extern crate std` or
                                  `extern crate alloc`, in the kernel's physics and driver layers
                                  (crates/kernel/src/{physics,driver}), naming file, line and token
                                  (integrator_contract Part 2c rule 5; REQ-PERF-002)
  lint membrane [--site <dir>]    fail on an export of the browser build, or a message between its contexts, that is on
                                  neither list of crossings or carries an engine-sized type; with --site, on a
                                  browser function the built page imports that is on no platform crossing
  lint parity-tiers               fail on an integrator-suite test with no parity-tier tag, or a tag whose tier is
                                  not parity_contract §8's for its kind (crates/kernel/tests/parity_tiers.rs)
  screenshot (<suite> | --all)    run the GUI screenshot suite fixtures/screenshot/<suite>/, or every suite: a layout
                                  case renders its surface headless (native wgpu offscreen) and writes the capture
                                  beside a copy of its artboard under target/screenshot/, for layout comparison only
                                  (R-68); a presence-only case fails naming each listed control its surface lacks
                                  (R-129). Not in `ci`: GUI PRs and the gates run it (R-110, R-177)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["bench", "--all", bless @ ..] if bless.is_empty() || bless == ["--bless"] => {
            xtask::bench::run(
                &workspace_manifest(),
                xtask::bench::Which::All,
                !bless.is_empty(),
            )
        }
        ["bench", name, bless @ ..]
            if !name.starts_with('-') && (bless.is_empty() || bless == ["--bless"]) =>
        {
            xtask::bench::run(
                &workspace_manifest(),
                xtask::bench::Which::One(name),
                !bless.is_empty(),
            )
        }
        #[cfg(unix)]
        ["job", rest @ ..] => return xtask::jobq::cli(rest),
        ["build-kernel"] => match std::env::var(xtask::build_kernel::CACHE_ENV) {
            Ok(cache) if !cache.is_empty() => {
                xtask::build_kernel::run_cached(&workspace_manifest(), Path::new(&cache))
            }
            _ => xtask::build_kernel::run(&workspace_manifest()),
        },
        ["build-kernel", "--bless"] => xtask::build_kernel::run_with(&workspace_manifest(), true),
        ["build-kernel", "--cache-dir", cache] => {
            xtask::build_kernel::run_cached(&workspace_manifest(), Path::new(cache))
        }
        ["shards", "--list", list, "--times", times, "--shard", part] => {
            Partition::parse(part).and_then(|part| xtask::shards::run(list, times, part))
        }
        ["shards", "--filters", filters, "--ran", log] => xtask::shards::ran(filters, log),
        ["kernel-src-hash"] => {
            xtask::kernel_cache::source_hash(&workspace_root()).map(|hash| println!("{hash}"))
        }
        ["ci-cache-trim", rest @ ..] => xtask::kernel_cache::trim_cli(rest),
        ["ci"] => xtask::ci::run(xtask::ci::PROCESSES),
        ["ci", "--list"] => xtask::ci::list(xtask::ci::RUNNERS),
        ["ci", "--partition", slice] => Partition::parse(slice)
            .and_then(|slice| xtask::ci::run_partition(xtask::ci::PROCESSES, slice)),
        ["codegen"] => xtask::codegen::run(&workspace_manifest()),
        ["controls"] => xtask::controls::run(&workspace_manifest(), Mode::Run),
        ["controls", "--list"] => xtask::controls::run(&workspace_manifest(), Mode::List),
        ["controls", "--manifest-path", path] => xtask::controls::run(Path::new(path), Mode::Run),
        ["controls", "--list", "--manifest-path", path] => {
            xtask::controls::run(Path::new(path), Mode::List)
        }
        ["controls", rest @ ..] if rest.contains(&"--partition") || rest.contains(&"--package") => {
            controls_part(rest)
        }
        ["gate", "--all"] => xtask::gate::run(&workspace_manifest(), xtask::gate::Which::All),
        ["gate", "--list"] => xtask::gate::run(&workspace_manifest(), xtask::gate::Which::List),
        ["gate", name, flags @ ..] if !name.starts_with('-') => {
            xtask::gate::run(&workspace_manifest(), xtask::gate::Which::One(name, flags))
        }
        ["golden", rest @ ..] => xtask::golden::cli(&workspace_root(), rest),
        ["lint", "builtin"] => xtask::lint_builtin::run(&workspace_manifest()),
        ["lint", "constants"] => xtask::lint_constants::run(&workspace_manifest()),
        ["lint", "wgsl"] => xtask::lint_wgsl::run(&workspace_manifest()),
        ["lint", "compute-pipelines"] => xtask::lint_compute::run(&workspace_manifest()),
        ["lint", "no-alloc"] => xtask::lint_no_alloc::run(&workspace_manifest()),
        ["lint", "membrane"] => xtask::lint_membrane::run(&workspace_manifest(), None),
        ["lint", "membrane", "--site", site] => {
            xtask::lint_membrane::run(&workspace_manifest(), Some(Path::new(site)))
        }
        ["lint", "parity-tiers"] => xtask::lint_parity_tiers::run(&workspace_manifest()),
        ["web-skeleton"] => {
            xtask::web_skeleton::build("wasm-bindgen", &xtask::web_skeleton::default_out())
        }
        ["web-skeleton", "--out", out] => {
            xtask::web_skeleton::build("wasm-bindgen", Path::new(out))
        }
        ["screenshot", "--all"] => {
            xtask::screenshot::run(&workspace_root(), xtask::screenshot::Which::All)
        }
        ["screenshot", suite] if !suite.starts_with('-') => {
            xtask::screenshot::run(&workspace_root(), xtask::screenshot::Which::One(suite))
        }
        ["deps"] => run_deps(Source::Workspace(None)),
        ["deps", "--manifest-path", path] => run_deps(Source::Workspace(Some(Path::new(path)))),
        ["deps", "--metadata", path] => run_deps(Source::Fixture(PathBuf::from(path))),
        ["--help"] | ["-h"] => {
            println!("{USAGE}");
            #[cfg(unix)]
            println!("{}", xtask::jobq::USAGE);
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!(
                "xtask: unrecognised arguments: {}\n\n{USAGE}",
                args.join(" ")
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("xtask: {message}");
            ExitCode::FAILURE
        }
    }
}

/// `cargo xtask controls` with `--partition <k>/<n>` or `--package <name>,...` among `args`, and optionally `--list` and
/// `--manifest-path <Cargo.toml>`, in any order (R-360).
fn controls_part(args: &[&str]) -> Result<(), String> {
    let (mut mode, mut partition, mut only, mut manifest) =
        (Mode::Run, Partition::ALL, None, workspace_manifest());
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match *arg {
            "--list" => mode = Mode::List,
            "--partition" => {
                let slice = args.next().ok_or("controls: --partition takes k/n")?;
                partition = Partition::parse(slice)?;
            }
            "--package" => {
                let names = args.next().ok_or("controls: --package takes names")?;
                if only.replace(*names).is_some() {
                    return Err("controls: --package is given twice".to_owned());
                }
            }
            "--manifest-path" => {
                let path = args
                    .next()
                    .ok_or("controls: --manifest-path takes a path")?;
                manifest = PathBuf::from(path);
            }
            other => return Err(format!("controls: unrecognised argument `{other}`")),
        }
    }
    xtask::controls::run_packages(&manifest, mode, partition, only)
}

/// This workspace's root directory.
fn workspace_root() -> PathBuf {
    workspace_manifest()
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default()
}

enum Source<'a> {
    /// A workspace on disk: this one, or the one of the given `Cargo.toml`.
    Workspace(Option<&'a Path>),
    /// A metadata fixture, with no sources behind it.
    Fixture(PathBuf),
}

fn run_deps(source: Source<'_>) -> Result<(), String> {
    let (metadata, fixture) = match &source {
        Source::Workspace(None) => (Metadata::from_cargo()?, None),
        Source::Workspace(Some(manifest)) => (Metadata::from_cargo_at(manifest)?, None),
        Source::Fixture(path) => (Metadata::from_file(path)?, Some(path)),
    };
    let edges = metadata.edges()?;
    let violations = deps::check(&edges);
    for violation in &violations {
        eprintln!("xtask deps: {violation}");
    }
    // A fixture may describe a graph with no sources behind it; the workspace must have them.
    metadata.check_targets(fixture.is_none())?;
    let compiled = match fixture {
        Some(path) => {
            println!(
                "xtask deps: compile check skipped: {} is a metadata fixture, with no sources to compile \
                 (R-187, R-191)",
                path.display()
            );
            Ok(())
        }
        None => match deps::compile_check(&metadata) {
            Ok(CompileCheck::NotNeeded) => {
                println!(
                    "xtask deps: compile check not needed: neither kernel nor ledger takes validation as a \
                     dev-dependency (R-187, R-191)"
                );
                Ok(())
            }
            Ok(CompileCheck::Passed(crates)) => {
                let verb = if crates.len() == 1 {
                    "compiles"
                } else {
                    "compile"
                };
                println!(
                    "xtask deps: compile check passed: {} {verb} without the validation dev-dependency, so no \
                     unit test uses it (R-187, R-191)",
                    crates.join(" and ")
                );
                Ok(())
            }
            Err(message) => Err(message),
        },
    };
    if violations.is_empty() {
        compiled?;
        println!(
            "xtask deps: {} workspace edge(s), all in the allowed-edge table (systems_architecture §7.1)",
            edges.len()
        );
        return Ok(());
    }
    if let Err(message) = compiled {
        eprintln!("xtask deps: {message}");
    }
    Err(format!(
        "{} forbidden workspace edge(s) (REQ-SYS-004)",
        violations.len()
    ))
}
