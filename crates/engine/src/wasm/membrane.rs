//! An edit in, the snapshot out: the two crossings of engine state that are messages. The third, the canvas, crosses once
//! as a browser handle and carries none.
//!
//! [`Host`] is the engine's side, in its worker: it holds the engine, applies each edit it is sent, reads the input at the
//! top of a frame, and says when a snapshot is due, at most one in [`SNAPSHOT_PERIOD_MS`]. [`Remote`] is the GUI's side, an
//! [`EngineInterface`] over the last snapshot it was sent, so the GUI draws every frame without waiting. Both speak text,
//! JSON in the canonical serialisation, which refuses a non-finite number where a field has no form for one.
//!
//! **The GUI's own edits show at once.** Up to a period passes before a snapshot answers an edit, and a drag writes each
//! frame's value from the state it reads: from the last snapshot alone, all but one frame's motion a period would be lost.
//! So [`Remote`] writes the edits not yet answered over the snapshot, and a snapshot says how many it answers.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::contract::canonical;
use crate::contract::interface::EngineInterface;
use crate::contract::log::{LogEntry, Severity, Source as LogSource};
use crate::contract::set_field::{HistoryKey, SetField};
use crate::contract::snapshot::Snapshot;
use crate::contract::store;
use crate::wasm::input::{Cell, Cells, Input, Motion, Source};

/// The least time between two snapshots, in milliseconds.
pub const SNAPSHOT_PERIOD_MS: f64 = ledger::constants::SNAPSHOT_PERIOD_MS.number();
/// The most bytes of a snapshot's text: under one 64 × 64 quad's stored records.
pub const SNAPSHOT_MAX_BYTES: usize = ledger::constants::SNAPSHOT_MAX_BYTES.number() as usize;

/// One call of the GUI's on the engine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Call {
    SetField(SetField),
    SetFieldUnder { edit: SetField, key: HistoryKey },
    EndKey(HistoryKey),
    Undo,
    Redo,
}

/// What the engine posts back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Update {
    /// The calls the engine had taken in.
    pub calls: u32,
    pub snapshot: Snapshot,
}

/// Why a message was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Refused {}

/// `value` as a message's text.
pub fn encode<T: Serialize>(value: &T) -> Result<String, Refused> {
    canonical::to_string(value).map_err(|e| Refused(e.to_string()))
}

/// The message `text` holds.
pub fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, Refused> {
    serde_json::from_str(text).map_err(|e| Refused(e.to_string()))
}

/// The engine's side.
pub struct Host<E> {
    engine: E,
    source: Box<dyn Source>,
    input: Input,
    calls: u32,
    posted_at: Option<f64>,
    /// The log entries of snapshots refused, which the next one carries.
    unsent: Vec<LogEntry>,
}

impl<E: EngineInterface> Host<E> {
    pub fn new(engine: E, source: impl Source + 'static) -> Self {
        Self {
            engine,
            source: Box::new(source),
            input: Input::default(),
            calls: 0,
            posted_at: None,
            unsent: Vec::new(),
        }
    }

    /// Reads the input from `source` from now on. The engine, its unsent log and the time of the last post stay.
    pub fn read_from(&mut self, source: impl Source + 'static) {
        self.source = Box::new(source);
    }

    pub fn engine(&mut self) -> &mut E {
        &mut self.engine
    }

    /// Applies the call `text` holds, sent with the input at `cells`. `on_motion` is given the motion that came before it,
    /// first.
    pub fn receive(
        &mut self,
        cells: Cells,
        text: &str,
        on_motion: impl FnOnce(&mut E, Motion),
    ) -> Result<(), Refused> {
        let received = cells[Cell::Edits as usize];
        // Counted before it is read: a refused call is still answered, or the GUI would hold its edit over every snapshot.
        self.calls = received as u32;
        if let Some(motion) = self.input.advance(cells, received) {
            on_motion(&mut self.engine, motion);
        }
        match decode(text)? {
            Call::SetField(edit) => self.engine.set_field(edit),
            Call::SetFieldUnder { edit, key } => self.engine.set_field_under(edit, key),
            Call::EndKey(key) => self.engine.end_key(key),
            Call::Undo => self.engine.undo(),
            Call::Redo => self.engine.redo(),
        }
        Ok(())
    }

    /// The top of a frame: the motion since the last, if any.
    pub fn motion(&mut self) -> Option<Motion> {
        let cells = self.source.newest()?;
        self.input.advance(cells, self.calls as i32)
    }

    /// The snapshot to post at `now`, in milliseconds, or none before one is due.
    ///
    /// A snapshot past [`SNAPSHOT_MAX_BYTES`], or with a number that has no form, goes without its legend and its sample,
    /// the two parts sized by what is on screen, then without its oldest log entries, and logs what was left out. The
    /// state itself is never cut: one that alone is past the limit is refused,
    /// and its log waits for the next.
    ///
    /// The period runs from the post, so say when that was with [`Host::posted`]. Don't count from `now`: a text slow to
    /// write is posted late, and the next would follow it by less than a period.
    pub fn post(&mut self, now: f64) -> Result<Option<String>, Refused> {
        if self
            .posted_at
            .is_some_and(|at| now - at < SNAPSHOT_PERIOD_MS)
        {
            return Ok(None);
        }
        self.posted_at = Some(now);
        let mut update = Update {
            calls: self.calls,
            snapshot: self.engine.snapshot(),
        };
        let taken = std::mem::take(&mut update.snapshot.log);
        update.snapshot.log = std::mem::take(&mut self.unsent);
        update.snapshot.log.extend(taken);
        let why = match within_size(&update) {
            Ok(text) => return Ok(Some(text)),
            Err(why) => why,
        };
        update.snapshot.legend = Default::default();
        update.snapshot.sample = None;
        let log = std::mem::take(&mut update.snapshot.log);
        let left_out = |gone: usize| {
            LogEntry {
            severity: Severity::Error,
            at: store::now_ms(),
            source: LogSource::App,
            message: format!(
                "the legend, the sample and the oldest {gone} log entries were left out of a snapshot: {why}"
            ),
        }
        };
        // Measured with every entry counted gone, the longest that line can be.
        update.snapshot.log = vec![left_out(log.len())];
        let state = match within_size(&update) {
            Ok(text) => text.len(),
            Err(why) => {
                self.unsent = log;
                return Err(why);
            }
        };
        let mut room = SNAPSHOT_MAX_BYTES - state;
        let mut kept = 0;
        for entry in log.iter().rev() {
            // The entry and its comma.
            let size = encode(entry)?.len() + 1;
            if size > room {
                break;
            }
            room -= size;
            kept += 1;
        }
        let gone = log.len() - kept;
        update.snapshot.log = log.into_iter().skip(gone).collect();
        update.snapshot.log.push(left_out(gone));
        within_size(&update).map(Some)
    }
    /// The last text [`Host::post`] gave was posted at `now`, on the same clock.
    pub fn posted(&mut self, now: f64) {
        self.posted_at = Some(now);
    }
}

/// The text of `update`, refused past [`SNAPSHOT_MAX_BYTES`]. Post nothing that has not been through here.
fn within_size(update: &Update) -> Result<String, Refused> {
    let text = encode(update)?;
    if text.len() > SNAPSHOT_MAX_BYTES {
        return Err(Refused(format!(
            "it is {} bytes, past {SNAPSHOT_MAX_BYTES}",
            text.len()
        )));
    }
    Ok(text)
}

/// The GUI's side: the last snapshot, its own edits over it.
pub struct Remote {
    /// The last snapshot, with the edits not yet answered written over it.
    shown: Snapshot,
    /// The calls sent and not yet answered, with their numbers.
    unanswered: VecDeque<(u32, Call)>,
    calls: u32,
    send: Box<dyn FnMut(String)>,
}

impl Remote {
    /// A GUI's side showing `first` until a snapshot arrives; `send` posts a call's text.
    pub fn new(first: Snapshot, send: impl FnMut(String) + 'static) -> Self {
        Self {
            shown: first,
            unanswered: VecDeque::new(),
            calls: 0,
            send: Box::new(send),
        }
    }

    /// Takes in a posted snapshot. Its log entries join those the GUI has not read yet.
    pub fn receive(&mut self, text: &str) -> Result<(), Refused> {
        let Update { calls, snapshot } = decode(text)?;
        let unread = std::mem::take(&mut self.shown.log);
        self.shown = snapshot;
        self.shown.log.splice(0..0, unread);
        self.unanswered
            .retain(|(n, _)| n.wrapping_sub(calls) as i32 > 0);
        let waiting = std::mem::take(&mut self.unanswered);
        for (_, call) in &waiting {
            self.show(call);
        }
        self.unanswered = waiting;
        Ok(())
    }

    /// Writes `call` over the state shown. An undo is not: only the engine's history knows what it restores.
    fn show(&mut self, call: &Call) {
        if let Call::SetField(edit) | Call::SetFieldUnder { edit, .. } = call {
            let ends = store::Ends::of(&self.shown.sim, &self.shown.render);
            store::write(
                &mut self.shown.sim,
                &mut self.shown.render,
                edit.edit.clone(),
            );
            if let Some(at) = ends.playhead_after(&self.shown.sim, &self.shown.render) {
                self.shown.render.playhead = at;
            }
        }
    }

    fn call(&mut self, call: Call) {
        match encode(&call) {
            Ok(text) => {
                self.calls = self.calls.wrapping_add(1);
                self.show(&call);
                self.unanswered.push_back((self.calls, call));
                (self.send)(text);
            }
            Err(why) => {
                self.shown.log.push(LogEntry {
                    severity: Severity::Error,
                    at: store::now_ms(),
                    source: LogSource::App,
                    message: format!("an edit was not sent to the engine: {why}"),
                });
            }
        }
    }
}

impl EngineInterface for Remote {
    fn set_field(&mut self, edit: SetField) {
        self.call(Call::SetField(edit));
    }

    fn set_field_under(&mut self, edit: SetField, key: HistoryKey) {
        self.call(Call::SetFieldUnder { edit, key });
    }

    fn end_key(&mut self, key: HistoryKey) {
        self.call(Call::EndKey(key));
    }

    /// The last snapshot, at once; its log entries are handed over the first time.
    fn snapshot(&mut self) -> Snapshot {
        let log = std::mem::take(&mut self.shown.log);
        let mut snapshot = self.shown.clone();
        snapshot.log = log;
        snapshot
    }

    fn undo(&mut self) {
        self.call(Call::Undo);
    }

    fn redo(&mut self) {
        self.call(Call::Redo);
    }
}
