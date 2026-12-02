//! The `d_min` packer's telemetry counters (telemetry §2): `dmin_nan_unset`, the packs that stored a NaN
//! as the unset value, and `dmin_negative_floored`, the packs that clamped a negative value to the floor. Both are
//! atomic u32 counts, incremented in release builds as well as debug ones. They belong to the frame, never to global
//! state: the packer's caller passes in a frame's pair and reads it back, and the kernel holds no mutable static.
//! The fields are private and reached only through the methods below; workers share `&DminCounters`.
//! The GPU's per-frame buffer, and reading it back with the telemetry, are not this module's.
//!
//! **On the GPU** the pair counts nothing: core's atomics don't compile to SPIR-V (rust-gpu refuses the `SeqCst` arm
//! every core atomic carries), and an atomic on a function-local pair, which is all the kernel's writers pass today
//! (the wrapper's scratch pair, dropped unread), would count into nothing a frame reads. Its counts belong in the
//! per-frame storage buffer above, when the GPU's telemetry reads them. Don't make the GPU's increments real here: a
//! local counter is never read back.

#[cfg(not(target_arch = "spirv"))]
use core::sync::atomic::{AtomicU32, Ordering};

/// A frame's `d_min` counter pair. The packer increments one with a relaxed `fetch_add` per NaN
/// or negative input it stores; the caller that owns the frame passes `&DminCounters` to every pack, reads it back
/// after with [`DminCounters::read`], and resets it with [`DminCounters::reset`] before reusing it for a new frame.
#[cfg(not(target_arch = "spirv"))]
#[derive(Debug, Default)]
pub struct DminCounters {
    /// The `d_min` packs that stored a NaN as the unset value, `0x7c00` (telemetry §2's `dmin_nan_unset`).
    dmin_nan_unset: AtomicU32,
    /// The `d_min` packs that clamped a negative value to the floor, `0x0001` (telemetry §2's
    /// `dmin_negative_floored`).
    dmin_negative_floored: AtomicU32,
}

#[cfg(not(target_arch = "spirv"))]
impl DminCounters {
    /// A pair at zero, for a new frame.
    pub const fn new() -> Self {
        DminCounters {
            dmin_nan_unset: AtomicU32::new(0),
            dmin_negative_floored: AtomicU32::new(0),
        }
    }

    /// Counts one `d_min` pack that stored a NaN as the unset value (`dmin_nan_unset`). Takes `&self`, so workers
    /// sharing the frame's `&DminCounters` count into it concurrently.
    #[inline]
    pub fn increment_nan_unset(&self) {
        self.dmin_nan_unset.fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one `d_min` pack that clamped a negative value to the floor (`dmin_negative_floored`), as
    /// [`DminCounters::increment_nan_unset`] does for its own counter.
    #[inline]
    pub fn increment_negative_floored(&self) {
        self.dmin_negative_floored.fetch_add(1, Ordering::Relaxed);
    }

    /// The frame's counts, `(dmin_nan_unset, dmin_negative_floored)`, as its caller reads them back.
    pub fn read(&self) -> (u32, u32) {
        (
            self.dmin_nan_unset.load(Ordering::Relaxed),
            self.dmin_negative_floored.load(Ordering::Relaxed),
        )
    }

    /// Both counts back to zero, for the frame's owner to reuse the pair for its next frame. Takes `&mut
    /// self`: a reset needs the owner's exclusive borrow, so it cannot run while a worker still holds the shared
    /// `&DminCounters` and a frame's counts cannot be lost to a reset part-way through it.
    pub fn reset(&mut self) {
        *self.dmin_nan_unset.get_mut() = 0;
        *self.dmin_negative_floored.get_mut() = 0;
    }
}

/// The pair on the GPU (the module's note): it holds and counts nothing.
#[cfg(target_arch = "spirv")]
#[derive(Debug, Default)]
pub struct DminCounters;

#[cfg(target_arch = "spirv")]
impl DminCounters {
    /// A pair at zero.
    pub const fn new() -> Self {
        DminCounters
    }

    /// Counts nothing on the GPU (the module's note).
    #[inline]
    pub fn increment_nan_unset(&self) {}

    /// Counts nothing on the GPU (the module's note).
    #[inline]
    pub fn increment_negative_floored(&self) {}
}
