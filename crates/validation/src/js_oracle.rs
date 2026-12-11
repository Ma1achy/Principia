//! The standalone IC Inspector page as an independent oracle (`docs/gui/reference/ic_inspector.html`): its `canonicalise`
//! and shape-sphere map, run under Node on the same states, against the engine's shape-sphere point
//! ([`engine::inspector::canonical::hopf`]). The page is a second implementation of the decode maths in another
//! language; their agreement on random states is what the Inspector's own use of the engine's decode is checked by.
//!
//! **What is compared.** The page mirrors a clockwise state (`β ∈ (0, π)`), so its point is `(n₁, n₂, |n₃|)`. The
//! engine's point is signed. [`compare`] folds the engine's `n₃` to `|n₃|` for the comparison, and says so; with
//! `fold: false` it compares the signed point, which a clockwise state must fail.
//!
//! Node is found on `PATH` or at `PRINCIPIA_NODE`. Where there is none the oracle is skipped, with a message that says
//! so, never passed silently.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use engine::inspector::canonical::hopf;
use engine::inspector::ic_edit::PlainIc;

/// The page, relative to the workspace root.
pub const PAGE: &str = "docs/gui/reference/ic_inspector.html";

/// The runner script, relative to this crate.
const RUNNER: &str = "js/run_oracle.mjs";

/// The node executable: `PRINCIPIA_NODE` if set, else `node` on `PATH`; `None` where neither runs.
pub fn node() -> Option<PathBuf> {
    let candidates = std::env::var_os("PRINCIPIA_NODE")
        .map(PathBuf::from)
        .into_iter()
        .chain([PathBuf::from("node")]);
    candidates.into_iter().find(|c| {
        Command::new(c)
            .arg("--version")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// The page's shape-sphere points for `ics`, run under `node`.
pub fn page_points(node: &Path, ics: &[PlainIc]) -> Result<Vec<[f64; 3]>, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let input = serde_json::Value::Array(
        ics.iter()
            .map(|ic| serde_json::json!({ "m": ic.m, "r": ic.r, "v": ic.v }))
            .collect(),
    );
    let mut child = Command::new(node)
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(RUNNER))
        .arg(root.join(PAGE))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("node did not start: {e}"))?;
    // A script that fails early closes its stdin: the broken pipe is then its stderr's to explain.
    let _ = child
        .stdin
        .take()
        .ok_or("no stdin")?
        .write_all(input.to_string().as_bytes());
    let out = child
        .wait_with_output()
        .map_err(|e| format!("waiting for node: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "the oracle failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("the oracle's output: {e}"))
}

/// The engine's shape-sphere points for `ics`, folded to `|n₃|` as the page's mirror makes them: what the page would
/// return if it agreed with the engine, for a run with no Node (the control's stand-in, never the test's page).
pub fn stand_in(ics: &[PlainIc]) -> Result<Vec<[f64; 3]>, String> {
    ics.iter()
        .map(|ic| {
            let n = hopf(ic.m, ic.r).ok_or("a state with no shape point")?.n;
            Ok([n[0], n[1], n[2].abs()])
        })
        .collect()
}

/// The largest component gap between the page's points `page` and the engine's over `ics`: with `fold`, the engine's
/// `n₃` taken as `|n₃|` (the page's convention), else signed.
pub fn gap(ics: &[PlainIc], page: &[[f64; 3]], fold: bool) -> Result<f64, String> {
    let mut worst = 0.0f64;
    for (ic, js) in ics.iter().zip(page) {
        let mut n = hopf(ic.m, ic.r).ok_or("a state with no shape point")?.n;
        if fold {
            n[2] = n[2].abs();
        }
        for k in 0..3 {
            worst = worst.max((n[k] - js[k]).abs());
        }
    }
    Ok(worst)
}

/// The number of `ics` whose engine `n₃` has the sign of the orientation, `(r₁ − r₀) × (r₂ − r₀)`, taken from the
/// positions alone: `ρ × λ = (r₁ − r₀) × (r₂ − r₀)`, so `n₃ = 2ρ̃×λ̃/I` is positive for an anticlockwise triangle. The
/// page's fold hides exactly this bit, so it is read here, off the page. With `flip`, `n₃` is negated first (a decode
/// that lands in the other hemisphere).
pub fn orientation_agrees(ics: &[PlainIc], flip: bool) -> Result<usize, String> {
    let mut agree = 0;
    for ic in ics {
        let n3 = hopf(ic.m, ic.r).ok_or("a state with no shape point")?.n[2];
        let n3 = if flip { -n3 } else { n3 };
        let area = (ic.r[1][0] - ic.r[0][0]) * (ic.r[2][1] - ic.r[0][1])
            - (ic.r[1][1] - ic.r[0][1]) * (ic.r[2][0] - ic.r[0][0]);
        agree += usize::from((n3 > 0.0) == (area > 0.0));
    }
    Ok(agree)
}

/// The largest component gap between the page's point and the engine's over `ics` ([`gap`]), the page run under Node.
/// `Ok(None)` where Node is absent (the message is printed).
pub fn compare(ics: &[PlainIc], fold: bool) -> Result<Option<f64>, String> {
    let Some(node) = node() else {
        eprintln!("js_oracle: skipped, no `node` on PATH and PRINCIPIA_NODE unset");
        return Ok(None);
    };
    gap(ics, &page_points(&node, ics)?, fold).map(Some)
}
