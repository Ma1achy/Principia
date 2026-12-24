//! The quads' memory on the real side: the settings held to the budget the device allows before a quad is asked for
//! (`engine::memory::budget`), and the pressure on the cache read once a frame (`engine::memory::pressure`).
//!
//! **In a frame's order.** The budget is followed first, so the frame plans at the copies that fit and in the cache's
//! share. The pressure is read last, after the picture has taken its pins. Don't reclaim before it: the pins are then
//! the last frame's view's, and the quads a pan is about to be drawn from are let go.

use engine::contract::log::{Severity, Source};
use engine::memory::budget::{self, Budget, Limits, MarchSize, Shares, Why};
use engine::memory::device::{self, Available};
use engine::memory::estimate;
use engine::memory::pressure::{self, State};
use engine::quadtree::cache::QuadKey;
use engine::quadtree::Quad;

use super::RealSide;
use crate::real::quadtree::REFINE_SAMPLES;

/// The memory a test's side takes the device to have, so its budget is no reading of the machine it runs on.
#[cfg(test)]
const TEST_DEVICE: u64 = 16 << 30;

/// A fault a test's control puts in, to show the test that guards the property fails without it.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MemoryFault {
    /// The pressure is never read: the tree grows into a full cache.
    Unwatched,
    /// The state stands still once past comfortable.
    NeverBack,
    /// The allocator refuses this view and every larger.
    Refuses(usize),
    /// A page asks the allocator for the view's bytes.
    PageAsksAllocator,
    /// The view's pins are let go before each reclaim.
    IgnoresPins,
    /// The view's pins are let go before the quads that came in are stored.
    StoresUnpinned,
    /// The inserts' evictions are not read.
    EvictionsUnread,
    /// `N` is not lowered on a device that holds no view of it.
    KeepsN,
    /// The coarsest quad over the view is not pinned.
    ForgetsCoarsest,
}

/// The budget and the pressure as the side holds them between frames.
#[derive(Default)]
pub(super) struct Memory {
    budget: Budget,
    /// `E` as the settings ask for it.
    asked: u32,
    state: State,
    unsettled: bool,
    /// The cache's evictions as the last frame left them.
    evicted: u64,
    march: MarchSize<(usize, bool)>,
    /// `N` as last noted in the console.
    noted_n: Option<usize>,
    /// The memory taken for the device's: a test's.
    #[cfg(test)]
    device: Option<Available>,
    /// The bytes taken by the page the side is run as: a test's.
    #[cfg(test)]
    page: Option<u64>,
    #[cfg(test)]
    cache: Option<usize>,
    #[cfg(test)]
    pub(super) fault: Option<MemoryFault>,
    /// The quads pinned as the last frame read the pressure.
    #[cfg(test)]
    pinned: Vec<QuadKey>,
    /// The quads pinned and then evicted, over the session.
    #[cfg(test)]
    lost: usize,
}

impl Memory {
    /// Whether the tree may grow.
    pub(super) fn grows(&self) -> bool {
        #[cfg(test)]
        if self.fault == Some(MemoryFault::Unwatched) {
            return true;
        }
        self.state.grows()
    }

    /// Whether the pressure's next frame would move something.
    pub(super) fn unsettled(&self) -> bool {
        self.unsettled
    }

    #[cfg(test)]
    pub(super) fn forgets_the_coarsest(&self) -> bool {
        self.fault == Some(MemoryFault::ForgetsCoarsest)
    }

    pub(super) fn ask(&mut self, copies: u32) {
        self.asked = copies;
    }

    /// Holds the cache at `bytes`, whatever the device has.
    #[cfg(test)]
    pub(super) fn hold_cache_at(&mut self, bytes: usize) {
        self.cache = Some(bytes);
    }

    #[cfg(test)]
    pub(super) fn take_device_as(&mut self, bytes: u64) {
        self.device = Some(Available::of(Some(bytes)));
    }

    #[cfg(test)]
    pub(super) fn take_page_as(&mut self, bytes: u64) {
        self.page = Some(bytes);
    }

    /// The bytes the browser's page has taken, `None` on the desktop.
    fn page(&self) -> Option<u64> {
        #[cfg(test)]
        if self.page.is_some() {
            return self.page;
        }
        device::page()
    }

    #[cfg(not(test))]
    fn available(&self, held: usize) -> Available {
        device::available(held)
    }

    #[cfg(test)]
    fn available(&self, _held: usize) -> Available {
        self.device
            .unwrap_or_else(|| Available::of(Some(TEST_DEVICE)))
    }

    fn reserve(&self, bytes: usize) -> bool {
        #[cfg(test)]
        if let Some(MemoryFault::Refuses(from)) = self.fault {
            return bytes < from;
        }
        let page = self.page();
        #[cfg(test)]
        let page = page.filter(|_| self.fault != Some(MemoryFault::PageAsksAllocator));
        budget::grants(page, bytes)
    }

    fn shares(&self) -> Shares {
        #[cfg(test)]
        if let Some(cache) = self.cache {
            return Shares {
                cache,
                marches: usize::MAX,
            };
        }
        self.budget.shares()
    }
}

/// What the quads hold against their budget, as the Run window and the console show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The cache's state.
    pub state: State,
    /// The cache's bytes.
    pub cache: usize,
    /// The kept marches' bytes.
    pub marches: usize,
    /// What each may hold.
    pub shares: Shares,
    /// The quads whose split waits for memory.
    pub waiting: usize,
    /// `E` as asked and as run.
    pub copies: [u32; 2],
    /// `N` as asked and as run.
    pub n: [usize; 2],
    /// The bytes a view at the `N` asked for needs and the cap, where they lowered it.
    pub n_limit: Option<[usize; 2]>,
    /// Why `E` is run lower than asked.
    pub lowered: Option<Why>,
    /// The bytes the browser's page has taken, which it never gives back.
    pub page: Option<u64>,
}

fn mib(bytes: u64) -> String {
    format!("{:.0}", bytes as f64 / f64::from(1u32 << 20))
}

fn limit_text([need, of]: [usize; 2]) -> String {
    format!("{} of {} MiB", mib(need as u64), mib(of as u64))
}

/// `E` as the tier it is named by, where one is: the cheapest where two share it.
fn copies_name(e: u32) -> String {
    use engine::field::ensemble::copies;
    budget::TIERS
        .into_iter()
        .rev()
        .find(|&t| copies(t) == e)
        .map_or_else(
            || format!("E {e}"),
            |t| crate::windows::quality::tier_name(t).to_owned(),
        )
}

/// What stopped the setting asked for, as a label and its values.
fn why_text(why: &Why) -> String {
    match *why {
        Why::Memory { need, of } => format!("memory: {} of {} MiB", mib(need), mib(of)),
        Why::Cap { need, of } => format!("quads: {} of {} MiB", mib(need), mib(of)),
        Why::Samples { need, of } => format!("samples: {need} of {of}"),
        Why::Refused { need } => format!("allocation refused: {} MiB", mib(need)),
    }
}

impl Reading {
    /// The rows, each a label and its value.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let of = |held: usize, share: usize| {
            format!("{} of {} MiB", mib(held as u64), mib(share as u64))
        };
        let mut rows = vec![
            ("memory", self.state.name().to_owned()),
            ("quads held", of(self.cache, self.shares.cache)),
            ("marches held", of(self.marches, self.shares.marches)),
        ];
        if self.waiting > 0 {
            rows.push(("splits waiting", self.waiting.to_string()));
        }
        if let Some(why) = &self.lowered {
            let [asked, run] = self.copies.map(copies_name);
            if self.copies[0] != self.copies[1] {
                rows.push(("tier", format!("{asked} → {run}")));
            }
            rows.push(("tier limit", why_text(why)));
        }
        if self.n[0] != self.n[1] {
            rows.push(("N", format!("{} → {}", self.n[0], self.n[1])));
        }
        if let Some(limit) = self.n_limit {
            rows.push(("N limit", format!("quads: {}", limit_text(limit))));
        }
        if let Some(page) = self.page {
            rows.push(("page memory", format!("{} MiB", mib(page))));
        }
        rows
    }
}

impl RealSide {
    /// Holds `E` and the cache to what the device allows a view of quads of `n × n` texels. Copies lowered are noted in
    /// the console, once.
    pub(super) fn follow_budget(&mut self, n: usize) {
        let [w, h] = self.figure_px.map(|px| px.clamp(1.0, 65536.0) as u32);
        // The view at rest is refined to a sample a pixel, `REFINE_SAMPLES` of them at most.
        let share = REFINE_SAMPLES as f64 / (f64::from(w) * f64::from(h));
        let asked = estimate::Settings {
            display: [w, h],
            render_scale: share.sqrt().min(1.0),
            copies: self.memory.asked,
            // The records hold the shadow, the words and the carried state whatever the tier.
            ftle: true,
            word: true,
            carried: true,
            n: n as u32,
            checkerboard: false,
        };
        let limits = Limits {
            available: self
                .memory
                .available(self.cache.bytes() + self.marched.kept_bytes)
                .bytes,
            samples: self.canvas.as_ref().map_or(usize::MAX, |c| c.max_samples()),
        };
        let (kept, bytes) = (self.marched.kept, self.marched.kept_bytes);
        self.memory.march.see((n, self.use_gpu), kept, bytes);
        let was = self.memory.budget.fit().copied();
        let mut held = std::mem::take(&mut self.memory.budget);
        held.follow(&asked, &limits, &mut |bytes| self.memory.reserve(bytes));
        self.memory.budget = held;
        self.cache.set_budget(self.memory.shares().cache);
        let fit = self.memory.budget.fit().copied();
        let copies = fit.map_or(self.memory.asked, |f| f.copies);
        #[cfg(test)]
        let copies = if self.memory.cache.is_some() {
            self.memory.asked
        } else {
            copies
        };
        if self.settings.copies != copies {
            self.settings.copies = copies;
            self.dirty = true;
        }
        let run = |f: Option<budget::Fit>| f.filter(|f| f.lowered.is_some()).map(|f| f.copies);
        if let (Some(e), Some(fit)) = (run(fit).filter(|_| run(was) != run(fit)), fit) {
            let line = format!(
                "tier: {} → {} · {}",
                copies_name(self.memory.asked),
                copies_name(e),
                fit.lowered.as_ref().map(why_text).unwrap_or_default()
            );
            self.note(Severity::Warn, Source::Integrator, line);
        }
        let limit = self.n_limit();
        if self.memory.noted_n.replace(n) != Some(n) {
            if let Some(limit) = limit {
                let line = format!("N: {} → {n} · quads: {}", self.quad_n, limit_text(limit));
                self.note(Severity::Warn, Source::Integrator, line);
            }
        }
    }

    /// What a view at the `N` asked for needs and the cap, where that lowered it.
    fn n_limit(&self) -> Option<[usize; 2]> {
        let (cap, asked) = (self.memory.budget.cap()?, self.quad_n);
        (self.n_within(asked) < asked).then(|| [budget::least_cap(asked), cap])
    }

    /// The most leaves of `n × n` texels the view's tree may have in the cache's share.
    pub(super) fn leaves_within(&self, n: usize) -> usize {
        budget::leaves_within(self.cache.budget(), n, self.planes())
    }

    /// `n`, or the largest resolution under it of which the memory cap holds a view.
    pub(super) fn n_within(&self, n: usize) -> usize {
        #[cfg(test)]
        if self.memory.cache.is_some() || self.memory.fault == Some(MemoryFault::KeepsN) {
            return n;
        }
        // Before the first frame the reading itself, or the first fit would be at an `N` that never runs.
        let cap = self
            .memory
            .budget
            .cap()
            .unwrap_or_else(|| budget::cap(self.memory.available(self.cache.bytes()).bytes));
        let least = crate::real::QUAD_RESOLUTIONS[0];
        crate::real::QUAD_RESOLUTIONS
            .into_iter()
            .rev()
            .find(|&r| r <= n && budget::holds_a_view(cap, r))
            .unwrap_or(least)
    }

    /// The marches of `keep`, most useful first, that their share holds, by what the last marches kept took each. Don't
    /// go by the marches kept now: with none kept the share would hold any number, and every other frame would keep them
    /// all.
    pub(super) fn marches_within<'a>(&self, keep: &'a [QuadKey]) -> &'a [QuadKey] {
        let most = self.memory.march.within(self.memory.shares().marches);
        &keep[..keep.len().min(most)]
    }

    /// The cache as the frame leaves it.
    fn pressure(&self) -> pressure::Reading {
        pressure::Reading {
            held: self.cache.bytes(),
            cap: self.cache.budget(),
            evictable: self.cache.evictable(),
            waiting: self.waiting() > 0,
            evicted: self.cache.evicted() > self.memory.evicted,
        }
    }

    fn waiting(&self) -> usize {
        self.wanted.as_ref().map_or(0, |w| w.tree.held_back.len())
    }

    /// Reads the pressure and, reclaiming, lets go of the quads the view does not hold, with their resolves.
    pub(super) fn relieve(&mut self) {
        let now = self.pressure();
        #[cfg(test)]
        let now = if self.memory.fault == Some(MemoryFault::EvictionsUnread) {
            pressure::Reading {
                evicted: false,
                ..now
            }
        } else {
            now
        };
        let next = pressure::next(self.memory.state, &now);
        #[cfg(test)]
        let next = match self.memory.fault {
            Some(MemoryFault::Unwatched) => State::Comfortable,
            Some(MemoryFault::NeverBack) if self.memory.state != State::Comfortable => {
                self.memory.state
            }
            _ => next,
        };
        self.memory.state = next;
        #[cfg(test)]
        {
            let pinned = self.cache.keys().filter(|k| self.cache.is_pinned(k));
            self.memory.pinned = pinned.cloned().collect();
        }
        if next == State::Reclaiming {
            #[cfg(test)]
            if self.memory.fault == Some(MemoryFault::IgnoresPins) {
                self.cache.unpin_all();
            }
            self.cache.reclaim(pressure::mark(self.cache.budget()));
        }
        if self.cache.evicted() > self.memory.evicted {
            self.drop_resolves();
        }
        self.memory.evicted = self.cache.evicted();
        self.memory.unsettled = pressure::unsettled(next, &self.pressure());
        #[cfg(test)]
        if matches!(
            self.memory.fault,
            Some(MemoryFault::Unwatched | MemoryFault::NeverBack)
        ) {
            self.memory.unsettled = false;
        }
    }

    /// Lets go of the resolves of quads no longer held. Don't keep them: the tree reads a resolved quad as held and
    /// descends past it, asking for quads the cache has just let go.
    fn drop_resolves(&mut self) {
        let Some((anchor, n, _, landing)) = &self.resolves.under else {
            return;
        };
        let (cache, source) = (&self.cache, &self.settings.source);
        self.resolves.quads.retain(|&address, _| {
            let quad = Quad { address, n: *n };
            cache.contains(&QuadKey::from(anchor, &quad, source.clone()).at_landing(*landing))
        });
    }

    /// Counts the quads pinned as the last count was taken that are no longer held, before this frame's pins are taken.
    #[cfg(test)]
    pub(super) fn count_pins_lost(&mut self) {
        let gone = |k: &QuadKey| !self.cache.contains(k);
        self.memory.lost += self.memory.pinned.drain(..).filter(gone).count();
    }

    /// How many quads were evicted while the view pinned them, by an insert or a reclaim.
    #[cfg(test)]
    pub(crate) fn pins_lost(&mut self) -> usize {
        let pinned = self.memory.pinned.clone();
        self.count_pins_lost();
        self.memory.pinned = pinned;
        self.memory.lost
    }

    /// Lets go of the pins where the fault says so: before the quads that came in are stored.
    #[cfg(test)]
    pub(super) fn unpin_before_storing(&mut self) {
        if self.memory.fault == Some(MemoryFault::StoresUnpinned) {
            self.cache.unpin_all();
        }
    }

    /// The cells of the view with no quad of their own or an ancestor's to be drawn from; `None` where the picture is
    /// not of the view's grid.
    #[cfg(test)]
    pub(crate) fn blank_cells(&self) -> Option<usize> {
        let (w, anchor) = (self.wanted.as_ref()?, self.anchor.as_ref()?);
        let drawn = self.drawn.as_ref().filter(|d| d.anchored.is_some())?;
        let cells = w.grid.cells();
        let key = |address| w.key_at(anchor, address, 0, drawn.landing);
        let draws = engine::quadtree::draw::draw_list(&cells, &self.cache, &key);
        (drawn.grid == w.grid).then(|| cells.len() - draws.len())
    }

    /// What the quads hold against their budget.
    pub(super) fn reading(&self) -> Reading {
        Reading {
            state: self.memory.state,
            cache: self.cache.bytes(),
            marches: self.marched.kept_bytes,
            shares: self.memory.shares(),
            waiting: self.waiting(),
            copies: [self.memory.asked, self.settings.copies],
            n: [self.quad_n, self.quad_n()],
            n_limit: self.n_limit(),
            lowered: self.memory.budget.fit().and_then(|f| f.lowered),
            page: self.memory.page(),
        }
    }
}
