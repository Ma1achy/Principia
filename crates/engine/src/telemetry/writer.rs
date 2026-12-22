//! The bounded telemetry file: profiler schema v1 with the idle frames thinned as they are written, so a long session
//! keeps every frame that did something and one in [`IdleKeep`] of the rest. A kept record is written unchanged, its
//! `frame` index saying where the dropped ones were, so every v1 reader reads the file.
//!
//! Don't roll an idle stretch up into a summary line: v1 has no such line. Don't send a benchmark's or `prin profile`'s
//! trace through this: thinning would change the frame count they are compared by.

use std::io::Write;
use std::time::Instant;

use crate::contract::profile::{Flush, FrameRecord, SessionHeader, Stream, Summary};

/// One idle frame in this many is kept, the first of each idle stretch among them; 0 is read as 1, every frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IdleKeep(pub u32);

impl Default for IdleKeep {
    /// The register's `telemetry_idle_keep`.
    fn default() -> Self {
        Self(ledger::constants::TELEMETRY_IDLE_KEEP.number() as u32)
    }
}

/// Whether nothing happened in `frame`: the camera and the playhead still, no quad computed and none being marched.
/// `marching` is whether the source held a job in it (`QuadSource::busy`). Don't read that from the record: a quad's
/// counts are recorded where it lands, so a frame that marched one part way has none.
/// The plan is unclear here; chose to keep a still frame that computed or played too, because its cost is what a
/// calibration reads and such frames end when the picture is complete.
pub fn is_idle(frame: &FrameRecord, marching: bool) -> bool {
    !marching && frame.camera_delta == 0.0 && frame.playhead_dt == 0.0 && frame.quads_computed == 0
}

/// A bounded session file being written ([the module](self)).
pub struct Bounded<W: Write> {
    stream: Stream<W>,
    keep: IdleKeep,
    /// Idle frames seen since the last frame that was not.
    idle: u32,
    /// The last frame, where it was left out, and when it completed: written at the session's end, so the file says
    /// how long the session was.
    left_out: Option<(FrameRecord, Instant)>,
}

impl<W: Write> Bounded<W> {
    /// Writes the header line, as [`Stream::start`] does.
    pub fn start(
        writer: W,
        header: &SessionHeader,
        flush: Flush,
        keep: IdleKeep,
        now: Instant,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            stream: Stream::start(writer, header, flush, now)?,
            keep,
            idle: 0,
            left_out: None,
        })
    }

    /// Writes `frame`, or leaves it out where it is an idle one not kept; whether it was written. `marching` is
    /// [`is_idle`]'s.
    pub fn frame(
        &mut self,
        frame: &FrameRecord,
        marching: bool,
        now: Instant,
    ) -> Result<bool, serde_json::Error> {
        if is_idle(frame, marching) {
            let nth = self.idle;
            self.idle = (nth + 1) % self.keep.0.max(1);
            if nth != 0 {
                self.stream.flush_due(now)?;
                self.left_out = Some((frame.clone(), now));
                return Ok(false);
            }
        } else {
            self.idle = 0;
        }
        self.stream.frame(frame, now)?;
        self.left_out = None;
        Ok(true)
    }

    /// Writes the session's last frame if it was left out, then the summary line, and gives the writer back, as
    /// [`Stream::finish`] does.
    pub fn finish(
        mut self,
        leak_flags: &Option<Vec<Summary>>,
        hot_paths: &Option<Vec<Summary>>,
    ) -> Result<W, serde_json::Error> {
        if let Some((frame, at)) = self.left_out.take() {
            self.stream.frame(&frame, at)?;
        }
        self.stream.finish(leak_flags, hot_paths)
    }
}
