//! Reading GPU buffers back without holding up the threads that share the device.
//!
//! A [`Readback`] copies its sections, buffer ranges in the order they were asked for, into one staging buffer; its
//! [`Pending`] answers with one word vector a section, in that order. Nothing read back names what it is: a section is
//! known by its position alone.
//!
//! **Nothing waits in the driver.** [`Pending::ready`] asks and returns at once: a page, or any thread that draws, asks
//! again on a later frame. [`Pending::wait`] is for a worker thread: it asks, sleeps for the register's
//! `readback_poll_micros` and asks again. Don't wait with `PollType::Wait` instead: wgpu holds the device's snatch lock
//! for reading as long as the wait lasts, and `present` and every `destroy` on that device take it for writing. The
//! window draws on the device the survey marches on, so its frame would wait out the march's round.
//!
//! A failed map is an error of the readback that asked. Don't panic in the map's callback: it runs on whichever
//! thread polls the device next.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

use crate::compute::ComputeError;

/// One range of a buffer, whole words.
struct Section {
    buffer: wgpu::Buffer,
    offset: u64,
    size: u64,
}

/// Buffer ranges copied into one staging buffer and mapped together. It may be used again once its [`Pending`] is
/// answered or dropped.
pub struct Readback {
    device: wgpu::Device,
    staging: wgpu::Buffer,
    sections: Vec<Section>,
}

impl Readback {
    /// A readback of `ranges`, each a buffer, its first byte and its bytes, in the order they are answered.
    pub fn new(device: &wgpu::Device, ranges: &[(&wgpu::Buffer, u64, u64)]) -> Self {
        let sections: Vec<Section> = ranges
            .iter()
            .map(|&(buffer, offset, size)| Section {
                buffer: buffer.clone(),
                offset,
                size,
            })
            .collect();
        let staging = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: sections.iter().map(|s| s.size).sum(),
            usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        Self {
            device: device.clone(),
            staging,
            sections,
        }
    }

    /// A readback of `buffers`, each whole.
    pub fn whole(device: &wgpu::Device, buffers: &[&wgpu::Buffer]) -> Self {
        let ranges: Vec<_> = buffers.iter().map(|b| (*b, 0, b.size())).collect();
        Self::new(device, &ranges)
    }

    /// Submits `encoder` with the copies after what it holds, and asks for the words.
    // Don't name it `submit`: the readback lint finds a caller by name, and every `queue.submit` beside a readback would
    // read as one.
    pub fn read_after(
        &self,
        queue: &wgpu::Queue,
        mut encoder: wgpu::CommandEncoder,
    ) -> Pending<'_> {
        let mut at = 0;
        for s in &self.sections {
            encoder.copy_buffer_to_buffer(&s.buffer, s.offset, &self.staging, at, s.size);
            at += s.size;
        }
        queue.submit([encoder.finish()]);
        let (tell, told) = channel();
        self.staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |r| {
                // The reader may have gone.
                let _ = tell.send(r);
            });
        Pending { of: self, told }
    }
}

/// Words asked for and not yet read. Dropped, the readback is given up and its words are lost.
pub struct Pending<'a> {
    of: &'a Readback,
    told: Receiver<Result<(), wgpu::BufferAsyncError>>,
}

impl Pending<'_> {
    /// Each section's words, by position, or `None` while the GPU is not done with them. Never waits.
    pub fn ready(&self, device: &wgpu::Device) -> Option<Result<Vec<Vec<u32>>, ComputeError>> {
        if let Err(e) = device.poll(wgpu::PollType::Poll) {
            return Some(Err(ComputeError(format!("device poll failed: {e}"))));
        }
        match self.told.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(ComputeError("the readback was given up".into())))
            }
            Ok(Err(e)) => Some(Err(ComputeError(format!("readback map failed: {e}")))),
            Ok(Ok(())) => Some(self.sections()),
        }
    }

    /// [`Pending::ready`]'s answer, asked for until it comes: a worker thread's.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn wait(self, device: &wgpu::Device) -> Result<Vec<Vec<u32>>, ComputeError> {
        let pause = std::time::Duration::from_micros(
            ledger::constants::READBACK_POLL_MICROS.number() as u64,
        );
        loop {
            if let Some(answer) = self.ready(device) {
                return answer;
            }
            std::thread::sleep(pause);
        }
    }

    /// The page has no thread that may wait: refused unless the words are already here.
    #[cfg(target_arch = "wasm32")]
    pub fn wait(self, device: &wgpu::Device) -> Result<Vec<Vec<u32>>, ComputeError> {
        self.ready(device).unwrap_or_else(|| {
            Err(ComputeError(
                "a page cannot wait for the GPU: ask again on a later frame".into(),
            ))
        })
    }

    fn sections(&self) -> Result<Vec<Vec<u32>>, ComputeError> {
        let view = self
            .of
            .staging
            .slice(..)
            .get_mapped_range()
            .map_err(|e| ComputeError(format!("readback range: {e:?}")))?;
        let mut rest = &view[..];
        Ok(self
            .of
            .sections
            .iter()
            .map(|s| {
                let (own, after) = rest.split_at(s.size as usize);
                rest = after;
                own.as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_le_bytes(*c))
                    .collect()
            })
            .collect())
    }
}

impl Drop for Pending<'_> {
    fn drop(&mut self) {
        // On a lost device the buffer is gone and the unmap an error no caller could act on: the readback has said its
        // own. Don't leave it uncaught, or wgpu panics the worker.
        let scope = self
            .of
            .device
            .push_error_scope(wgpu::ErrorFilter::Validation);
        self.of.staging.unmap();
        drop(scope.pop());
    }
}

#[cfg(test)]
mod tests;
