//! The browser build's membrane, the part of it that is Rust: what crosses between the GUI's wasm context on the page's
//! thread and the engine's in its worker (systems_architecture §3). Nothing here names a browser type, so all of it is
//! compiled and tested natively; the `wasm_bindgen` exports that carry it are `gui::web`'s, since the page has one module.
//!
//! - [`membrane`]: an edit in and the snapshot out, [`Host`](membrane::Host) the engine's side and
//!   [`Remote`](membrane::Remote) the GUI's.
//! - [`input`]: the pointer and the accumulated gesture, through shared memory or by message.
//! - [`inspector_entry`]: the inspector worker, a context of its own that traces one pixel and posts the trace back.
//!
//! `cargo xtask lint membrane` holds the exports and the messages to the two lists of systems_architecture §3, and every
//! type a message carries to `contract` and this module.

pub mod input;
pub mod inspector_entry;
pub mod membrane;
pub mod picture;
pub mod wide;
