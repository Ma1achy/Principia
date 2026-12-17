//! Copy, paste, save and open of the IC the Inspector holds (ic_save §3.2): the `principia.ic/1` record
//! (`engine::ic_record`) on the clipboard and in `<label>.principia-ic.json`.
//!
//! - **Ctrl+C** in the Inspector puts the record's JSON on the clipboard; **Copy as text** (in Locate, after Keep) a
//!   table naming bodies 1, 2, 3. **Ctrl+V** opens a pasted record as Open IC… does. While a text field is typed in, both
//!   chords are the field's own: the app hands them here only when no text field holds the keyboard.
//! - **File › Save IC…** writes the record to the IC file's path; **File › Open IC…**, or a dropped file, reads one.
//!   Either way the IC opens in Create & locate, in its as-built frame, recovered (the residual shown), physics only
//!   (locating refused, naming the link) or corrupt (nothing opened, the reason shown).
//!
//! The record of an opened IC left unedited is the opened record itself, so a re-save keeps its `made` and its bytes.

use std::path::{Path, PathBuf};

use engine::contract::sim_config::SimConfig;
use engine::ic_record::{self, IcRecord, Opened, Outcome, Source};

use super::State;

/// Copy as text, in Locate after Keep.
pub const COPY_TEXT: (&str, &str) = ("in_copy_text", "Copy as text");
/// The IC file's path field, in the Create & locate tab.
pub const PATH: (&str, &str) = ("in_ic_path", "IC file");

/// What File asked of the Inspector's IC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    /// File › Save IC….
    Save,
    /// File › Open IC….
    Open,
}

/// The label a new record is given where the window holds no opened one.
pub const DEFAULT_LABEL: &str = "ic";

/// The label of the IC the window holds: the opened record's, else [`DEFAULT_LABEL`].
pub fn label(state: &State) -> String {
    state
        .ic_record
        .as_ref()
        .and_then(|o| o.record.as_ref())
        .map_or_else(|| DEFAULT_LABEL.to_owned(), |r| r.label.clone())
}

/// The record of the IC the window holds under `sim`, made at `made`: the opened record while its IC is unedited, else
/// a new one, built unless it is the picked pixel's own IC, unedited.
pub fn record(state: &State, sim: &SimConfig, made: &str) -> Result<IcRecord, String> {
    let ic = state.ic.as_ref().ok_or("no IC")?;
    if let Some(r) = state.ic_record.as_ref().and_then(|o| o.record.as_ref()) {
        if !state.edited() {
            return Ok(r.clone());
        }
    }
    let on_pick = state
        .picked_on
        .as_ref()
        .is_some_and(|(chart, plane)| *chart == sim.chart && *plane == sim.plane);
    let source = match &state.sample {
        Some(s) if on_pick && !state.edited() && state.ic_record.is_none() => Source::Pixel {
            chart: sim.chart.id,
            uv: s.at,
        },
        _ => Source::Built,
    };
    ic_record::record(ic, source, sim, &label(state), made).map_err(|r| r.to_string())
}

/// Ctrl+C: the record's JCS text.
pub fn copy_json(state: &State, sim: &SimConfig, made: &str) -> Result<String, String> {
    ic_record::to_json(&record(state, sim, made)?)
}

/// Copy as text: the table, bodies numbered 1, 2, 3.
pub fn copy_text(state: &State) -> Option<String> {
    state.ic.as_ref().map(ic_record::table)
}

/// Opens the record `text` in the window, in Create & locate: recovered or physics only, the IC loaded as built and
/// integrated as an edit is; corrupt, nothing changed but the line saying why.
pub fn open_text(state: &mut State, text: &str) {
    let opened = ic_record::open(text);
    state.said = Some(said(&opened));
    let Some(ic) = opened.ic() else {
        return;
    };
    let (rng, precision, path) = (state.rng, state.precision, state.ic_path.clone());
    *state = State {
        ic: Some(ic),
        home: Some(ic),
        create: true,
        sphere: true,
        ic_record: Some(opened),
        said: state.said.take(),
        rng,
        precision,
        ic_path: path,
        ..State::default()
    };
    // Integrated through `computeICState` as an edit is, once the app takes the request.
    state.edit.stale = true;
}

/// The line an open leaves: its outcome, the residual shown where recovered.
pub fn said(opened: &Opened) -> String {
    match &opened.outcome {
        Outcome::Recovered { residual } => format!("recovered · residual ‖Δz‖ {residual:.3e}"),
        Outcome::PhysicsOnly { .. } => format!(
            "physics only · {}",
            opened.locate_refused().unwrap_or_default()
        ),
        Outcome::Corrupt { why } => format!("corrupt · {why}"),
    }
}

/// Where the IC file goes: the path field's text, or, empty, `<label>.principia-ic.json` in `dir`.
pub fn path_in(state: &State, dir: Option<&Path>) -> Option<PathBuf> {
    let typed = state.ic_path.trim();
    if !typed.is_empty() {
        return Some(PathBuf::from(typed));
    }
    dir.map(|d| d.join(ic_record::file_name(&label(state))))
}

/// File › Save IC…: the record written to `path`, the folder made first. The path saved to, or why not.
pub fn save(state: &mut State, sim: &SimConfig, made: &str, path: &Path) -> Result<(), String> {
    let text = copy_json(state, sim, made)?;
    let said = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(said)?;
    }
    std::fs::write(path, text).map_err(said)?;
    state.ic_path = path.display().to_string();
    Ok(())
}

/// File › Open IC…, or a dropped file: the record at `path` opened ([`open_text`]).
pub fn open_path(state: &mut State, path: &Path) {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            state.ic_path = path.display().to_string();
            open_text(state, &text);
        }
        Err(e) => state.said = Some(format!("{}: {e}", path.display())),
    }
}

/// The folder saved ICs go in by default: `ics` beside the GUI's settings file; none where it has none.
pub fn default_dir() -> Option<PathBuf> {
    crate::settings::platform_path().and_then(|p| p.parent().map(|d| d.join("ics")))
}

/// `seconds` since the Unix epoch as an RFC 3339 UTC time, to the second: a record's `made`.
pub fn utc(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's days-to-civil: the proleptic Gregorian date of a day count from 1970-01-01.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

/// Now, as a record's `made`.
pub fn now() -> String {
    use crate::clock::time::{SystemTime, UNIX_EPOCH};
    utc(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()))
}
