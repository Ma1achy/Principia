//! The bounded telemetry file (dd_telemetry_and_tiers §5): a [`Stream`] that keeps every moving frame and, while the
//! camera is still, one frame in every `stride`. A frame is moving when the camera moved (`camera_delta > 0`, the one
//! sign the schema makes normative), and a still stretch's first frame is always kept. A dropped frame leaves a gap
//! in the kept frames' `frame` indices, which is how a reader sees the roll-up; nothing else in the file changes, so
//! one reader reads bounded and unbounded files alike.
//!
//! Don't downsample moving frames to save bytes: the percentiles that matter are the moving ones, and a downsample
//! that drops a slow frame hides it.

use std::io::Write;
use std::time::Instant;

use ledger::constants::TELEMETRY_IDLE_STRIDE;

use crate::contract::profile::{Flush, FrameRecord, SessionHeader, Stream, Summary};

/// What a bounded session kept.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// Frames written.
    pub written: u64,
    /// Still frames rolled up, not written.
    pub rolled_up: u64,
}

/// A [`Stream`] that rolls up still frames.
pub struct Bounded<W: Write> {
    stream: Stream<W>,
    stride: u64,
    /// Still frames since the last moving one (or the start).
    still_run: u64,
    kept: Kept,
}

/// Whether a frame is one the camera moved in.
pub fn is_moving(frame: &FrameRecord) -> bool {
    frame.camera_delta > 0.0
}

impl<W: Write> Bounded<W> {
    /// As [`Stream::start`], keeping one still frame in every `stride`; a stride of 0 keeps all, as 1 does. The
    /// register's stride is [`default_stride`].
    pub fn start(
        writer: W,
        header: &SessionHeader,
        flush: Flush,
        stride: u32,
        now: Instant,
    ) -> Result<Self, serde_json::Error> {
        Ok(Bounded {
            stream: Stream::start(writer, header, flush, now)?,
            stride: u64::from(stride.max(1)),
            still_run: 0,
            kept: Kept::default(),
        })
    }

    /// Writes `frame` if it is moving or falls on the still stretch's stride; reports whether it did.
    pub fn frame(&mut self, frame: &FrameRecord, now: Instant) -> Result<bool, serde_json::Error> {
        let keep = if is_moving(frame) {
            self.still_run = 0;
            true
        } else {
            let on_stride = self.still_run.is_multiple_of(self.stride);
            self.still_run += 1;
            on_stride
        };
        if keep {
            self.stream.frame(frame, now)?;
            self.kept.written += 1;
        } else {
            self.kept.rolled_up += 1;
        }
        Ok(keep)
    }

    /// As [`Stream::finish`], with what was kept.
    pub fn finish(
        self,
        leak_flags: &Option<Vec<Summary>>,
        hot_paths: &Option<Vec<Summary>>,
    ) -> Result<(W, Kept), serde_json::Error> {
        Ok((self.stream.finish(leak_flags, hot_paths)?, self.kept))
    }
}

/// The register's idle stride.
pub fn default_stride() -> u32 {
    TELEMETRY_IDLE_STRIDE.number() as u32
}

/// Writes a frame's `d_min` counters into its record and zeroes them for the next frame. The caller owns the pair
/// (`kernel::payload::DminCounters`: the kernel holds no state of its own); the GPU's per-frame buffer is read into the
/// record the same way once it exists.
pub fn record_dmin(frame: &mut FrameRecord, counters: &mut kernel::payload::DminCounters) {
    let (nan_unset, negative_floored) = counters.read();
    frame.dmin_nan_unset = nan_unset;
    frame.dmin_negative_floored = negative_floored;
    counters.reset();
}
