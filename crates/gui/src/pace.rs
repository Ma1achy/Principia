//! Frames no faster than the GPU finishes them. The browser takes a page's frames whether or not the GPU has drawn the
//! last ones, and holds every byte uploaded for each until it has: a page that asks for its next frame at once, on a
//! GPU slower than the display, grows by hundreds of megabytes a second. So what keeps the app drawing asks here for
//! the next frame ([`next_frame`], [`next_frame_in`]), and with [`MOST`] frames unfinished it comes when one is done.
//! Don't call `ctx.request_repaint()` or its kin anywhere else in the crate, nor show egui's `Spinner`, which does.
//!
//! Only the page counts its frames ([`Pace::install`]); a native window's present waits for the GPU itself.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{Context, Id};

/// The frames that may be unfinished when the next is asked for: one being drawn and one queued behind it.
pub const MOST: usize = 2;

/// At once, for a counted frame. Don't ask with zero: egui draws two frames for that, so each frame that finishes would
/// queue two.
const AT_ONCE: Duration = Duration::from_nanos(1);

#[derive(Default)]
struct Frames {
    unfinished: usize,
    /// A frame was asked for with [`MOST`] unfinished: the next to finish asks for it.
    wanted: bool,
}

/// The frames of one context, begun and not yet finished by the GPU.
#[derive(Clone, Default)]
pub struct Pace(Arc<Mutex<Frames>>);

impl Pace {
    /// The pace `ctx` keeps from now on.
    pub fn install(ctx: &Context) -> Self {
        let pace = Self::default();
        ctx.data_mut(|d| d.insert_temp(Id::new("pace"), pace.clone()));
        pace
    }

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

    /// Whether the next frame must wait for one to finish, which then asks for it.
    fn holds(&self) -> bool {
        let mut frames = self.0.lock().expect("the frames");
        let full = frames.unfinished >= MOST;
        frames.wanted |= full;
        full
    }
}

/// Asks for the next frame.
pub fn next_frame(ctx: &Context) {
    next_frame_in(ctx, Duration::ZERO);
}

/// Asks for a frame `delay` from now, or when one finishes if [`MOST`] have not.
pub fn next_frame_in(ctx: &Context, delay: Duration) {
    let pace = ctx.data(|d| d.get_temp::<Pace>(Id::new("pace")));
    match pace {
        None => ctx.request_repaint_after(delay),
        Some(pace) if !pace.holds() => ctx.request_repaint_after(delay.max(AT_ONCE)),
        Some(_) => {}
    }
}
