//! The platform's audio: `cpal` natively (CoreAudio, WASAPI, ALSA under the `audio` feature) and, in the browser, cpal's
//! WebAudio backend.

use std::sync::Arc;

use super::graph::scene::{Shared, Voicer};

/// An open output: the stream, kept alive, and the device's name.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_arch = "wasm32",
    feature = "audio"
))]
pub struct Output {
    _stream: cpal::Stream,
    pub name: String,
}

#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_arch = "wasm32",
    feature = "audio"
))]
impl Output {
    /// Opens the default output and plays what `shared` is told through it; an error as a line for the window.
    pub fn open(shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::HostTrait;
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        Self::on(&device, shared)
    }

    /// Plays what `shared` is told through `device`, on the thread the platform calls it on.
    pub fn on(device: &cpal::Device, shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
        let config = device
            .default_output_config()
            .map_err(|e| format!("audio config: {e}"))?;
        let channels = usize::from(config.channels());
        let rate = config.sample_rate() as f32;
        let mut voicer = Voicer::new(rate, shared);
        let err = |e: cpal::Error| eprintln!("audio stream: {e}");
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => device.build_output_stream(
                config.config(),
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| voicer.fill(data, channels),
                err,
                None,
            ),
            other => return Err(format!("audio sample format {other} is not supported")),
        }
        .map_err(|e| format!("audio stream: {e}"))?;
        stream.play().map_err(|e| format!("audio start: {e}"))?;
        let name = device
            .id()
            .map(|d| d.to_string())
            .unwrap_or_else(|_| "default output".into());
        Ok(Output {
            _stream: stream,
            name,
        })
    }
}
