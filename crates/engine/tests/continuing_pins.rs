//! The kernel's own modules as the Metal and DX12 paths translate them (`engine::compute::continuing_misreads`):
//! no loop's continuing block or `break if` reads a value its body computes, which naga's MSL and HLSL writers would
//! print re-evaluated after the continuing block's stores, and every `break if` is evaluated inside the continuing
//! block, where the MSL writer still names its values. Every WGSL module `cargo xtask build-kernel` writes under
//! `target/spirv` is read; no device is opened.
//!
//! **The criterion, fixed before the run:** none in any module, pinned. **The control** is the survey's module as
//! parsed, which has such loops (its march loops among them): the check must find them there.

use std::path::{Path, PathBuf};

use engine::compute::continuing_misreads;
use validation::negative_control;

fn spirv() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv")
}

fn modules(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir).unwrap_or_else(|e| {
        panic!(
            "{}: {e}: run `cargo xtask build-kernel` first",
            dir.display()
        )
    });
    for entry in entries {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            modules(&path, out);
        } else if path.extension().is_some_and(|x| x == "wgsl") {
            out.push(path);
        }
    }
}

/// Each module in `paths`, read `pinned` or as parsed: no loop's continuing block reads its body.
fn check(paths: &[PathBuf], pinned: bool) {
    for path in paths {
        let wgsl =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let reads = continuing_misreads(&wgsl, pinned)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let parsed = continuing_misreads(&wgsl, false).map_or(0, |r| r.len());
        eprintln!(
            "{}: {parsed} misreads as parsed, {} {}",
            path.display(),
            reads.len(),
            if pinned { "pinned" } else { "checked" }
        );
        assert!(
            reads.is_empty(),
            "{}: {} loops' continuing blocks or breaks are misread, the first {}",
            path.display(),
            reads.len(),
            reads[0]
        );
    }
}

#[test]
fn kernel_continuing_blocks_read_no_body_value() {
    let mut paths = Vec::new();
    modules(&spirv(), &mut paths);
    paths.sort();
    assert!(
        paths.iter().any(|p| p.ends_with("survey.wgsl")) && paths.len() > 1,
        "target/spirv holds {} modules, not the survey's and its variants'",
        paths.len()
    );
    check(&paths, true);
}

negative_control!(
    kernel_continuing_blocks_read_no_body_value,
    "the survey's module as parsed, not pinned",
    expected = "loops' continuing blocks or breaks are misread",
    check(&[spirv().join("survey.wgsl")], false)
);

// Built where there is a DXC to run: Linux (`PRIN_DXC`) and Windows with the `dx12` feature (the DX12 path's own).
#[cfg(any(target_os = "linux", all(windows, feature = "dx12")))]
mod dxc {
    //! Every compute entry point of every WGSL module `cargo xtask build-kernel` writes under `target/spirv`,
    //! translated to HLSL as the DX12 path with compute fast-math off translates it (`engine::compute::dx12_hlsl`),
    //! compiles under DXC with the target and flags that path passes, IEEE strictness on, and passes DXC's validator.
    //! No device is opened.
    //!
    //! DXC: on Windows with the `dx12` feature, the path's own compile (`dx12_compile`); on Linux the `dxc` executable
    //! `PRIN_DXC` names, which CI's kernel job installs (`.github/scripts/install_dxc.sh`), and without it the test
    //! fails. Elsewhere there is no DXC to run and the module is not built (the `cfg` above). Each entry's HLSL is kept
    //! under `target/hlsl-dxc` (CI uploads it), so a line a DX12 run's DXC names can be read off it; a failing entry's
    //! DXC message is printed with the HLSL lines around each line it names.
    //!
    //! **The criterion, fixed before the run:** no entry point fails to compile. **The control** is the kernel's HLSL
    //! with its switches kept (`dx12_hlsl_switches_kept`): the decode stages' dense switches of constant bools, which
    //! DXC before 1.10 makes a bitmap its validator refuses, must fail.

    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Mutex;

    use engine::compute::{compute_entries, dx12_hlsl, ComputeError};
    use validation::negative_control;

    use super::modules;

    fn target() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")
    }

    /// `source`'s entry point `name` compiled by the DX12 path's own compile, or DXC's messages.
    #[cfg(all(windows, feature = "dx12"))]
    fn compile(source: &str, name: &str, _scratch: &Path) -> Result<(), String> {
        engine::compute::dx12_compile(source, name)
            .map(drop)
            .map_err(|e| e.0)
    }

    /// `source`'s entry point `name` compiled by `PRIN_DXC` with the DX12 path's target and flags, its files in the
    /// directory `scratch`, or DXC's messages.
    #[cfg(not(all(windows, feature = "dx12")))]
    fn compile(source: &str, name: &str, scratch: &Path) -> Result<(), String> {
        let dxc = PathBuf::from(std::env::var_os("PRIN_DXC").expect(
            "PRIN_DXC is not set: it names a dxc executable; CI's kernel job installs one (.github/scripts/install_dxc.sh)",
        ));
        let (hlsl, dxil) = (scratch.join("hlsl.hlsl"), scratch.join("out.dxil"));
        std::fs::write(&hlsl, source).expect("the HLSL is written");
        let _ = std::fs::remove_file(&dxil);
        let out = std::process::Command::new(&dxc)
            .args(["-E", name, "-T", engine::compute::DXC_TARGET])
            .args(engine::compute::DXC_FLAGS)
            .arg(engine::compute::DXC_IEEE)
            .arg("-Fo")
            .arg(&dxil)
            .arg(&hlsl)
            .output()
            .unwrap_or_else(|e| panic!("{}: {e}", dxc.display()));
        let wrote = std::fs::metadata(&dxil).is_ok_and(|m| m.len() > 0);
        if out.status.success() && wrote {
            Ok(())
        } else {
            Err(format!(
                "dxc {} (DXIL written: {wrote}): {}{}",
                out.status,
                String::from_utf8_lossy(&out.stderr),
                String::from_utf8_lossy(&out.stdout)
            ))
        }
    }

    /// The HLSL lines around each `hlsl.hlsl:<line>:` DXC's `message` names.
    fn context(source: &str, message: &str) -> String {
        let lines: Vec<&str> = source.lines().collect();
        let mut out = String::new();
        for (i, _) in message.match_indices("hlsl.hlsl:") {
            let rest = &message[i + "hlsl.hlsl:".len()..];
            let Some(n) = rest.split(':').next().and_then(|n| n.parse::<usize>().ok()) else {
                continue;
            };
            let (from, to) = (n.saturating_sub(13), (n + 6).min(lines.len()));
            out.push_str(&format!("--- HLSL lines {}..={to}:\n", from + 1));
            for (k, line) in lines.iter().enumerate().take(to).skip(from) {
                let mark = if k + 1 == n { ">" } else { " " };
                out.push_str(&format!("{mark}{:5} {line}\n", k + 1));
            }
        }
        out
    }

    type Translate = fn(&str, &str) -> Result<(String, String), ComputeError>;

    /// Each compute entry point of each module in `paths`, translated by `translate` and compiled: none fails. The
    /// HLSL is kept under `target/<kept>`, and the entries are shared out among threads, each with a scratch directory
    /// under `target/<kept>-scratch`: a test and its control run side by side in one process, so they don't share a
    /// directory.
    fn check(paths: &[PathBuf], translate: Translate, kept: &str) {
        let scratch_root = target().join(format!("{kept}-scratch"));
        let kept = target().join(kept);
        let mut work = Vec::new();
        for path in paths {
            let wgsl =
                std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let entries =
                compute_entries(&wgsl).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let stem = path
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            std::fs::create_dir_all(kept.join(&stem)).expect("the kept directory is made");
            let wgsl = std::sync::Arc::new(wgsl);
            work.extend(entries.into_iter().map(|e| (stem.clone(), wgsl.clone(), e)));
        }
        let next = AtomicUsize::new(0);
        let failed = Mutex::new(Vec::new());
        let threads = std::thread::available_parallelism().map_or(2, usize::from);
        std::thread::scope(|scope| {
            for t in 0..threads {
                let (work, next, failed, kept) = (&work, &next, &failed, &kept);
                let scratch = scratch_root.join(t.to_string());
                scope.spawn(move || {
                    std::fs::create_dir_all(&scratch).expect("the scratch directory is made");
                    while let Some((stem, wgsl, entry)) =
                        work.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let (source, name) = translate(wgsl, entry)
                            .unwrap_or_else(|e| panic!("{stem}: `{entry}`: {e}"));
                        std::fs::write(kept.join(stem).join(format!("{entry}.hlsl")), &source)
                            .expect("the HLSL is kept");
                        if let Err(message) = compile(&source, &name, &scratch) {
                            eprintln!(
                                "{stem}: `{entry}` fails: {message}\n{}",
                                context(&source, &message)
                            );
                            failed
                                .lock()
                                .expect("no thread panicked holding it")
                                .push(format!("{stem}::{entry}"));
                        }
                    }
                });
            }
        });
        let mut failed = failed.into_inner().expect("no thread panicked holding it");
        failed.sort();
        let compiled = work.len();
        eprintln!(
            "{compiled} entry points translated and compiled, {} failed",
            failed.len()
        );
        assert!(compiled > 0, "no compute entry point under target/spirv");
        assert!(
            failed.is_empty(),
            "{} of {compiled} entry points' HLSL fails under DXC: {}",
            failed.len(),
            failed.join(", ")
        );
    }

    fn kernel_modules() -> Vec<PathBuf> {
        let mut paths = Vec::new();
        modules(&target().join("spirv"), &mut paths);
        paths.sort();
        assert!(
            paths.iter().any(|p| p.ends_with("kernel.wgsl")) && paths.len() > 1,
            "target/spirv holds {} modules, not the kernel's and the others",
            paths.len()
        );
        paths
    }

    #[test]
    fn dx12_hlsl_compiles_under_dxc() {
        check(&kernel_modules(), dx12_hlsl, "hlsl-dxc");
    }

    negative_control!(
        dx12_hlsl_compiles_under_dxc,
        "the kernel's HLSL with its switches kept, not made if chains",
        expected = "entry points' HLSL fails under DXC",
        check(
            &[target().join("spirv/kernel.wgsl")],
            engine::compute::dx12_hlsl_switches_kept,
            "hlsl-dxc-control",
        )
    );
}
