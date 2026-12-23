//! Frames no faster than the GPU finishes them. The browser takes a page's frames whether or not the GPU has drawn the
//! last ones, and holds every byte uploaded for each until it has: a page that draws at once whenever it is asked, on a
//! GPU slower than the display, grows by gigabytes a minute. So with [`MOST`] frames unfinished the page holds the next
//! back ([`Pace::hold`]), and it is drawn when one finishes.
//!
//! Every frame passes here, whoever asked for it. Don't pace the asking instead: eframe asks on every pointer event and
//! egui for its own animations, out of the app's reach.
//!
//! Only the page paces its frames (`crate::web`); a native window's present waits for the GPU itself.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{Context, Event, RawInput, ViewportId};

/// The frames that may be counted unfinished when the next is drawn. The GPU can hold one more: a frame is counted
/// finished once all before it are, as its own work is submitted after it is counted.
pub const MOST: usize = 2;

/// At once. Don't ask with zero: egui draws two frames for that.
const AT_ONCE: Duration = Duration::from_nanos(1);

#[derive(Default)]
struct Frames {
    unfinished: usize,
    /// A frame was held back: the next to finish asks for it.
    wanted: bool,
}

/// The frames begun and not yet finished by the GPU.
#[derive(Clone, Default)]
pub struct Pace(Arc<Mutex<Frames>>);

impl Pace {
    /// Counts a frame; calling what it returns finishes it.
    pub fn begin(&self, ctx: &Context) -> impl FnOnce() + Send + 'static {
        self.0.lock().expect("the frames").unfinished += 1;
        let (frames, ctx) = (Arc::clone(&self.0), ctx.clone());
        move || {
            let wanted = {
                let mut frames = frames.lock().expect("the frames");
                frames.unfinished -= 1;
                frames.unfinished < MOST && std::mem::take(&mut frames.wanted)
            };
            if wanted {
                ctx.request_repaint_after(AT_ONCE);
            }
        }
    }

    /// Whether the frame `raw` is for is held back, told to eframe as a covered window: it then runs no pass, draws
    /// nothing and keeps the input for the next frame. Call it before anything takes from `raw`.
    ///
    /// Never a press, a release, a copy or a cut: eframe runs those frames inside the browser's event, the only place
    /// the browser allows the clipboard, a download or a new tab.
    pub fn hold(&self, raw: &mut RawInput) -> bool {
        let in_event =
            |e: &Event| matches!(e, Event::PointerButton { .. } | Event::Copy | Event::Cut);
        if raw.events.iter().any(in_event) {
            return false;
        }
        let mut frames = self.0.lock().expect("the frames");
        if frames.unfinished < MOST {
            return false;
        }
        frames.wanted = true;
        raw.viewports.entry(ViewportId::ROOT).or_default().occluded = Some(true);
        true
    }
}
