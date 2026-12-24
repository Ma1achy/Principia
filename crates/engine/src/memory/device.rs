//! The memory free on this device, watched all session.
//!
//! On the desktop it is the operating system's own reading, taken once a second on a thread of its own: don't read it on
//! the frame's, since on macOS and Windows it is a system call into another process's lock. In the browser there is no
//! such reading: the page may be told the machine's memory (`navigator.deviceMemory`, Chromium's alone, at most 8 GiB),
//! which is read once, and otherwise [`MEMORY_ASSUMED_BYTES`] is taken. That is all the machine has and not what is free,
//! so [`MEMORY_PAGE_SHARE`] of it is taken: don't take it whole, or a phone's browser ends the page before the cap is
//! reached. A page addresses 4 GiB whatever the machine has.
//!
//! [`AVAILABLE_VAR`] names a figure to take instead, in MiB: a way to run the app as on a smaller device.

use ledger::constants::{MEMORY_ASSUMED_BYTES, MEMORY_PAGE_SHARE};

/// The bytes a browser's page can address: its memory is 32-bit.
pub fn page_addresses() -> u64 {
    1 << u32::BITS
}

/// The variable that stands in for the device's reading, in MiB.
pub const AVAILABLE_VAR: &str = "PRIN_MEMORY_MIB";

/// The memory a device has for this process, what it already holds in quads included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Available {
    /// The bytes.
    pub bytes: u64,
}

/// What there is for quads that already hold `held` bytes where the system has `used` of its `total`: what is free, and
/// what they hold. Don't take the system's own figure of what is available for it: macOS counts the pages in use in it,
/// this process's too, so quads stored would be counted twice and the cap would rise as the cache fills.
pub fn free_and_held(total: u64, used: u64, held: u64) -> u64 {
    total.saturating_sub(used).saturating_add(held)
}

impl Available {
    /// The figure for a device that reports nothing.
    pub fn assumed() -> Self {
        Self {
            bytes: MEMORY_ASSUMED_BYTES.number() as u64,
        }
    }

    /// `bytes`; [`Available::assumed`] where there are none.
    pub fn of(bytes: Option<u64>) -> Self {
        bytes
            .filter(|&b| b > 0)
            .map_or_else(Self::assumed, |bytes| Self { bytes })
    }

    /// A page's memory from `navigator.deviceMemory`, in GiB: its share of the machine's, at most what a page addresses.
    pub fn of_page(gib: Option<f64>) -> Self {
        let bytes = gib
            .filter(|g| g.is_finite() && *g > 0.0)
            .map(|g| (g * MEMORY_PAGE_SHARE.number() * f64::from(1u32 << 30)) as u64);
        Self::of(bytes.map(|b| b.min(page_addresses())))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod platform {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::OnceLock;
    use std::time::Duration;

    use super::{free_and_held, Available, AVAILABLE_VAR};

    /// The operating system's reading with what was held as it was taken, 0 where it gives none. Don't add what is held
    /// later: a reclaim would lower the figure until the next reading, and the tier with it.
    fn read(system: &mut Option<sysinfo::System>, held: &AtomicU64) -> u64 {
        system.as_mut().map_or(0, |s| {
            let held = held.load(Ordering::Relaxed);
            s.refresh_memory();
            free_and_held(s.total_memory(), s.used_memory(), held)
        })
    }

    fn named() -> Option<u64> {
        let mib: u64 = std::env::var(AVAILABLE_VAR).ok()?.trim().parse().ok()?;
        mib.checked_mul(1 << 20)
    }

    /// The memory free now to quads that hold `held` bytes, to the second. The first call starts the watch.
    pub fn available(held: usize) -> Available {
        static NAMED: OnceLock<Option<u64>> = OnceLock::new();
        if let Some(bytes) = *NAMED.get_or_init(named) {
            return Available::of(Some(bytes));
        }
        /// What the quads and their marches held as the last frame said, and the last reading.
        #[derive(Default)]
        struct Watch {
            held: AtomicU64,
            last: AtomicU64,
        }
        static WATCH: OnceLock<&'static Watch> = OnceLock::new();
        let watch = WATCH.get_or_init(|| {
            let mut system = sysinfo::System::new().ok();
            let watch: &'static Watch = Box::leak(Box::default());
            let read_now = move |system: &mut Option<sysinfo::System>| {
                watch
                    .last
                    .store(read(system, &watch.held), Ordering::Relaxed);
            };
            watch.held.store(held as u64, Ordering::Relaxed);
            read_now(&mut system);
            // With no thread to spare the first reading stands.
            let _ = std::thread::Builder::new()
                .name("memory watch".to_owned())
                .spawn(move || loop {
                    std::thread::sleep(Duration::from_secs(1));
                    read_now(&mut system);
                });
            watch
        });
        watch.held.store(held as u64, Ordering::Relaxed);
        Available::of(Some(watch.last.load(Ordering::Relaxed)))
    }

    /// The bytes the page has taken from the browser: none here, where a process gives memory back.
    pub fn page() -> Option<u64> {
        None
    }
}

#[cfg(target_arch = "wasm32")]
mod platform {
    use std::sync::OnceLock;

    use js_sys::Reflect;

    use super::Available;

    /// `navigator.deviceMemory`, in GiB, where the browser has it.
    fn device_memory() -> Option<f64> {
        let navigator = Reflect::get(&js_sys::global(), &"navigator".into()).ok()?;
        Reflect::get(&navigator, &"deviceMemory".into())
            .ok()?
            .as_f64()
    }

    /// The memory taken as free to the page: its share of the machine's, read once: a whole, whatever is held.
    pub fn available(_held: usize) -> Available {
        static READ: OnceLock<Available> = OnceLock::new();
        *READ.get_or_init(|| Available::of_page(device_memory()))
    }

    /// The bytes the page has taken from the browser: the most it has held at once, since they are never given back.
    pub fn page() -> Option<u64> {
        // Counted in wasm's own pages, of 64 KiB.
        Some(core::arch::wasm32::memory_size::<0>() as u64 * (1 << 16))
    }
}

pub use platform::{available, page};
