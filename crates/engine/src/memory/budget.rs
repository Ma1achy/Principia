//! What the quads may hold, taken from the memory the device has, and the settings that fit it, decided before any of it
//! is allocated.
//!
//! **The cap.** The computed quads and the marches kept beside them hold at most [`MEMORY_CAP_FRACTION`] of the memory
//! free to this process ([`cap`]): what the device has free and what they already hold. Don't take the share of the free
//! memory alone: each quad stored would lower the cap it is stored under. The cap is split ([`Shares`]): the view's
//! quads first, then the marches up to what their source keeps at most ([`MARCHES`]), the rest to quads the view may come
//! back to.
//!
//! **The fit** ([`fit`]). A setting fits where the process's estimate ([`super::estimate`]) fits the free memory, the
//! view's quads fit the cap, one picture's samples fit the device's largest buffer and there is room for the view's
//! bytes ([`grants`]). One that does not takes the next tier's copies down, until none are left: every setting ends in
//! one that runs, with the reason the one asked for did not ([`Why`]). With no copies left the view holds the quads that
//! fit ([`leaves_within`]), and where those are too few for a view the caller takes a smaller `N` ([`holds_a_view`]), so
//! nothing is ever refused outright.
//!
//! The plan is unclear on what a lower tier gives up; chose its ensemble copies because they multiply every byte a view
//! holds, and no key holds `E`: the quads already computed stay drawn, so a tier lowered mid-session blanks nothing.
//! Depth takes no memory of its own here: the view's samples are bounded whatever the depth.

#[cfg(not(target_arch = "wasm32"))]
use ledger::constants::KEPT_MARCH_BYTES as MARCHES;
#[cfg(target_arch = "wasm32")]
use ledger::constants::PAGE_KEPT_MARCH_BYTES as MARCHES;
use ledger::constants::{MEMORY_CAP_FRACTION, MEMORY_FIT_MARGIN, MEMORY_PRESSURE_ONSET};

use super::device::page_addresses;
use super::estimate::Settings;
use crate::field::ensemble::{copies, Tier};
use crate::quadtree::cache::quad_bytes;

/// The tiers, dearest first.
pub const TIERS: [Tier; 6] = [
    Tier::Extreme,
    Tier::Ultra,
    Tier::High,
    Tier::Medium,
    Tier::Low,
    Tier::Potato,
];

/// The most bytes the quads and their kept marches may hold where `available` are free to them.
pub fn cap(available: u64) -> usize {
    let share = available as f64 * MEMORY_CAP_FRACTION.number();
    usize::try_from(share as u64).unwrap_or(usize::MAX)
}

/// Where the cache under a `cap` comes under pressure ([`super::pressure`]).
pub fn onset(cap: usize) -> usize {
    (cap as f64 * MEMORY_PRESSURE_ONSET.number()) as usize
}

/// The bytes `quads` quads of `n × n` texels hold, `planes` copies each, at both landings a view holds.
fn held(quads: usize, n: usize, planes: usize) -> usize {
    quads
        .saturating_mul(2)
        .saturating_mul(planes)
        .saturating_mul(quad_bytes(n))
}

/// The quads a view of `leaves` of them holds: the leaves and the coarser quads above them, a third as many and the root.
fn with_ancestors(leaves: usize) -> usize {
    leaves.saturating_add(leaves.div_ceil(3)).saturating_add(1)
}

/// The least leaves the cache must hold for a view: the cells a view across a corner of the grid needs, at any level.
pub fn least_leaves() -> usize {
    2 * 2
}

/// The least cap that holds a view of quads of `n × n` texels, one copy each, out of pressure.
pub fn least_cap(n: usize) -> usize {
    let view = held(with_ancestors(least_leaves()), n, 1);
    (view as f64 / MEMORY_PRESSURE_ONSET.number()) as usize
}

/// Whether a cap of `cap` bytes holds a view of quads of `n × n` texels, one copy each: one that does not needs a
/// smaller `n`, since no level covers every view with fewer than [`least_leaves`].
pub fn holds_a_view(cap: usize, n: usize) -> bool {
    held(with_ancestors(least_leaves()), n, 1) <= onset(cap)
}

/// The most leaves a view may have, `planes` copies each, for all it holds to stay out of pressure in a cache of
/// `cache` bytes: at least one.
pub fn leaves_within(cache: usize, n: usize, planes: usize) -> usize {
    let quads = onset(cache) / held(1, n, planes).max(1);
    let mut leaves = quads * 3 / 4;
    while leaves > 1 && with_ancestors(leaves) > quads {
        leaves -= 1;
    }
    leaves.max(1)
}

/// The cap shared out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shares {
    /// The quad cache's bytes.
    pub cache: usize,
    /// The kept marches' bytes.
    pub marches: usize,
}

impl Shares {
    /// `cap` shared where the view's quads hold `view` bytes and the marches are kept by this build's source: the
    /// worker threads', or in a browser the page's.
    pub fn of(cap: usize, view: usize) -> Self {
        Self::keeping(cap, view, MARCHES.number() as usize)
    }

    /// [`Shares::of`] where the marches' source keeps at most `most` bytes of them. Don't share out more than that: the
    /// source drops the marches past it whatever their share, so the rest would be held by nothing.
    pub fn keeping(cap: usize, view: usize, most: usize) -> Self {
        // The view's bytes stay under the pressure's onset, so the cache's share is that much larger.
        let cache = (view as f64 / MEMORY_PRESSURE_ONSET.number()) as usize;
        let marches = (cap.saturating_sub(cache) / 2).min(most);
        Self {
            cache: cap - marches,
            marches,
        }
    }
}

/// What the device allows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The bytes free to the process, with what the quads and their marches hold now.
    pub available: u64,
    /// The most samples one picture's buffers hold.
    pub samples: usize,
}

/// Why a setting does not fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The process needs more than is free.
    Memory {
        /// The estimate, with its margin.
        need: u64,
        /// What is free.
        of: u64,
    },
    /// The view's quads need more than the cap.
    Cap {
        /// Their bytes.
        need: u64,
        /// The cap.
        of: u64,
    },
    /// One picture has more samples than the device's largest buffer holds.
    Samples {
        /// The picture's.
        need: u64,
        /// The buffer's.
        of: u64,
    },
    /// There is no room for the view's bytes ([`grants`]).
    Refused {
        /// The bytes asked for.
        need: u64,
    },
}

/// The settings that fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    /// `E`, at most what was asked.
    pub copies: u32,
    /// The bytes the view's quads hold.
    pub view: usize,
    /// Why the setting asked for did not fit; `None` where it did.
    pub lowered: Option<Why>,
}

/// The view's quads at `s`: their bytes, no fewer quads than a view across a corner of the grid holds.
pub fn view_bytes(s: &Settings) -> usize {
    let quads = usize::try_from(s.quads())
        .unwrap_or(usize::MAX)
        .max(with_ancestors(least_leaves()));
    held(quads, s.n as usize, planes(s))
}

fn planes(s: &Settings) -> usize {
    usize::try_from(u64::from(s.copies) + 1).unwrap_or(usize::MAX)
}

/// What stops `s` under `limits`, `None` where it fits. `estimate` is its process's bytes with the margin.
fn stops(s: &Settings, estimate: u64, limits: &Limits) -> Option<Why> {
    let [w, h] = s.render_size().map(u64::from);
    let least = least_leaves() as u64 * u64::from(s.n).pow(2);
    let samples = (w * h).max(least).saturating_mul(planes(s) as u64);
    // The least cache the view is out of pressure in.
    let view = (view_bytes(s) as f64 / MEMORY_PRESSURE_ONSET.number()) as u64;
    let cap = cap(limits.available) as u64;
    if estimate > limits.available {
        Some(Why::Memory {
            need: estimate,
            of: limits.available,
        })
    } else if view > cap {
        Some(Why::Cap {
            need: view,
            of: cap,
        })
    } else if samples > limits.samples as u64 {
        Some(Why::Samples {
            need: samples,
            of: limits.samples as u64,
        })
    } else {
        None
    }
}

/// `asked`, or the dearest tier's copies under it that fit `limits` and whose view `reserve` grants
/// ([the module](self)). `reserve` is asked only for a view that fits otherwise. Nothing is stored here.
pub fn fit(asked: &Settings, limits: &Limits, reserve: &mut dyn FnMut(usize) -> bool) -> Fit {
    fit_by(asked, limits, reserve, &|s| s.estimate().with_margin())
}

/// [`fit`] with the process's bytes `estimate` gives: a test's control leaves a term out.
#[doc(hidden)]
pub fn fit_by(
    asked: &Settings,
    limits: &Limits,
    reserve: &mut dyn FnMut(usize) -> bool,
    estimate: &dyn Fn(&Settings) -> u64,
) -> Fit {
    let mut lowered = None;
    let below = TIERS.map(copies).into_iter().filter(|&e| e < asked.copies);
    let mut last = None;
    for e in std::iter::once(asked.copies).chain(below) {
        if last.replace(e) == Some(e) {
            continue;
        }
        let s = Settings {
            copies: e,
            ..*asked
        };
        let view = view_bytes(&s);
        let why = stops(&s, estimate(&s), limits)
            .or_else(|| (!reserve(view)).then_some(Why::Refused { need: view as u64 }));
        // With no copies left the view is made of the quads that fit.
        if why.is_none() || e == 0 {
            return Fit {
                copies: e,
                view: view.min(onset(cap(limits.available))),
                lowered: lowered.or(why),
            };
        }
        lowered = lowered.or(why);
    }
    unreachable!("the last tier has no copies")
}

/// Whether there is room for `bytes` more. `page` is what the browser's page has taken, `None` on the desktop. In a page
/// it is answered by arithmetic: don't ask the allocator there ([`reserve`]), since a page's memory never shrinks, and
/// the block asked for would stay taken whether or not a quad is ever stored.
pub fn grants(page: Option<u64>, bytes: usize) -> bool {
    match page {
        Some(taken) => taken.saturating_add(bytes as u64) <= page_addresses(),
        None => reserve(bytes),
    }
}

/// Whether the allocator has `bytes` to give now, as one block given straight back. For the desktop alone ([`grants`]).
pub fn reserve(bytes: usize) -> bool {
    let mut block = Vec::<u8>::new();
    let granted = block.try_reserve_exact(bytes).is_ok();
    // Without this the compiler may drop the unused block and answer that it was granted.
    std::hint::black_box(&block);
    granted
}

/// The bytes one kept march takes, by the marches last kept of the same `kind`: their `N` and their device.
#[derive(Clone, Copy, Debug)]
pub struct MarchSize<K> {
    kind: Option<K>,
    /// The kind was the last frame's too.
    settled: bool,
    bytes: Option<usize>,
}

impl<K> Default for MarchSize<K> {
    fn default() -> Self {
        Self {
            kind: None,
            settled: false,
            bytes: None,
        }
    }
}

impl<K: PartialEq> MarchSize<K> {
    /// Takes in a frame's count: `kept` marches of `bytes` in all. A change of kind forgets the size, and the counts of
    /// that frame and the next are still the old kind's. Don't carry a size over: a large one would keep no march of the
    /// small kind, and with none kept nothing would ever put it right.
    pub fn see(&mut self, kind: K, kept: usize, bytes: usize) {
        if self.kind.as_ref() != Some(&kind) {
            *self = Self {
                kind: Some(kind),
                ..Self::default()
            };
        } else if !self.settled {
            self.settled = true;
        } else if bytes > 0 {
            self.bytes = Some(bytes / kept.max(1));
        }
    }

    /// How many marches a share of `share` bytes holds: any number while their size is not known.
    pub fn within(&self, share: usize) -> usize {
        self.bytes
            .and_then(|b| share.checked_div(b))
            .unwrap_or(usize::MAX)
    }
}

/// The budget as the session goes: the fit and the shares under the last free memory acted on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Budget {
    asked: Option<Settings>,
    limits: Option<Limits>,
    fit: Option<Fit>,
    shares: Shares,
    /// The largest view granted.
    granted: usize,
}

impl Budget {
    /// The fit, once [`Budget::follow`] has made one.
    pub fn fit(&self) -> Option<&Fit> {
        self.fit.as_ref()
    }

    /// The shares.
    pub fn shares(&self) -> Shares {
        self.shares
    }

    /// The cap, once [`Budget::follow`] has read one.
    pub fn cap(&self) -> Option<usize> {
        self.fit.map(|_| self.shares.cache + self.shares.marches)
    }

    /// Follows the settings asked for and the device's limits: whether the fit or the shares moved. Free memory that
    /// moved by less than the fit's margin since it was last acted on is not acted on: every process moves it a little
    /// all the time, and a tier that turned with it would flicker.
    pub fn follow(
        &mut self,
        asked: &Settings,
        limits: &Limits,
        reserve: &mut dyn FnMut(usize) -> bool,
    ) -> bool {
        let steady = self.limits.is_some_and(|was| {
            let moved = limits.available.abs_diff(was.available) as f64;
            was.samples == limits.samples
                && moved <= was.available as f64 * MEMORY_FIT_MARGIN.number()
        });
        if steady && self.asked.as_ref() == Some(asked) {
            return false;
        }
        if !steady {
            self.limits = Some(*limits);
        }
        let limits = self.limits.unwrap_or(*limits);
        self.asked = Some(*asked);
        // A view no larger than one already granted is not asked for again: what is stored of it is in the memory taken,
        // and would be counted twice.
        let mut granted = self.granted;
        let fit = fit(asked, &limits, &mut |bytes| {
            let ok = bytes <= granted || reserve(bytes);
            if ok {
                granted = granted.max(bytes);
            }
            ok
        });
        self.granted = granted;
        let shares = Shares::of(cap(limits.available), fit.view);
        let moved = self.fit != Some(fit) || self.shares != shares;
        self.fit = Some(fit);
        self.shares = shares;
        moved
    }
}
