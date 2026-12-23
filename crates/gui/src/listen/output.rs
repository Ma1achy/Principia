//! Where Listen's samples go: the platform's audio, `cpal` natively (CoreAudio, WASAPI, ALSA under the `audio` feature)
//! and, in the browser, cpal's WebAudio backend; or nowhere, for a test or a capture, whose machine must not sound
//! ([`Output::silent`]).

use std::sync::Arc;

use super::graph::scene::{Shared, Voicer};

/// An open output, kept alive.
enum Kept {
    #[cfg(any(
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32",
        feature = "audio"
    ))]
    #[allow(dead_code)]
    Device(cpal::Stream),
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(dead_code)]
    Silent(Closing),
}

/// Ends the silent output's thread as it is dropped.
#[cfg(not(target_arch = "wasm32"))]
struct Closing(Arc<std::sync::atomic::AtomicBool>);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for Closing {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// An open output and its name.
pub struct Output {
    _kept: Kept,
    pub name: String,
}

impl Output {
    /// Ends the silent output's calls, once the one under way is over.
    #[cfg(test)]
    pub fn stop(&self) {
        if let Kept::Silent(closing) = &self._kept {
            closing.0.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    /// Plays what `shared` is told to nothing, 480 frames every 10 ms, on a thread as a device's callback is.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn silent(shared: Arc<Shared>) -> Result<Output, String> {
        let closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let kept = Kept::Silent(Closing(closed.clone()));
        let mut voicer = Voicer::new(48_000.0, shared);
        std::thread::Builder::new()
            .name("listen, silent".into())
            .spawn(move || {
                let mut out = [0.0; 960];
                while !closed.load(std::sync::atomic::Ordering::Relaxed) {
                    voicer.fill(&mut out, 2);
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
            })
            .map_err(|e| format!("silent output: {e}"))?;
        Ok(Output {
            _kept: kept,
            name: "silent".into(),
        })
    }

    #[cfg(target_arch = "wasm32")]
    pub fn silent(_: Arc<Shared>) -> Result<Output, String> {
        Err("no silent output in a browser".into())
    }

    #[cfg(not(any(
        target_os = "macos",
        target_os = "windows",
        target_arch = "wasm32",
        feature = "audio"
    )))]
    pub fn open(_: Arc<Shared>) -> Result<Output, String> {
        Err("not built with audio".into())
    }
}

/// Set, it lets a test build open a device: for the tests run by hand.
#[cfg(any(
    target_os = "macos",
    target_os = "windows",
    target_arch = "wasm32",
    feature = "audio"
))]
const BY_HAND: &str = "PRIN_TEST_AUDIO_DEVICE";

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
        Self::allowed()?;
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| "no audio output device".to_string())?;
        Self::on(&device, shared)
    }

    /// A test must not sound on the machine it runs on.
    fn allowed() -> Result<(), String> {
        if cfg!(test) && std::env::var_os(BY_HAND).is_none() {
            return Err("a test build opens no audio device".into());
        }
        Ok(())
    }

    /// Plays what `shared` is told through `device`, on the thread the platform calls it on.
    pub fn on(device: &cpal::Device, shared: Arc<Shared>) -> Result<Output, String> {
        use cpal::traits::{DeviceTrait, StreamTrait};
        Self::allowed()?;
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
            _kept: Kept::Device(stream),
            name,
        })
    }
}
