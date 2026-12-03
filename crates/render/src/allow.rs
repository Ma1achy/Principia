//! Other people's shaders: a source that comes from outside the machine is not compiled until the owner allows it.
//!
//! **Standing** is machine state, kept here by the code key of the source ([`key_of`]: the text without its
//! declaration lines, so a label edit asks nothing again): a source an import marked ([`mark_outside`]) is
//! [`Standing::Waiting`] until [`allow`] names it. A source nobody marked is the owner's own and runs. The mark is never
//! read from a stain or a shader file: a sender must not be able to allow their own shader.
//!
//! **Off**: a node a lost GPU came back with is [`Standing::Off`], by the same code key, until [`turn_on`].
//!
//! **Held** ([`held`]): a stain with each waiting node put back to its slot's default, the node's input wires kept
//! as far as the default has ports. [`crate::pipeline_cache::PipelineCache`] holds a stain before it keys it, so no
//! pipeline is made from the waiting text; and the assembler refuses a waiting source outright
//! ([`refuse_waiting`]), so a path that does not hold the stain still compiles nothing.
//!
//! Don't read the allowance from the source's own lines (`// @allow`), and don't key it by the node or the stain:
//! asking is once per source, on this machine, whoever sends it again.

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use crate::assemble::{
    declaration, in_ports, key_text, AssembleError, Kind, Node, Occupant, Stain,
};
use crate::registry::{PASS_THROUGH, ZERO};

/// What the owner has said about a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Not marked as from outside: the owner's own, run as written.
    Own,
    /// From outside and not yet allowed: not compiled, its slot's default drawn.
    Waiting,
    /// Turned off because the GPU was lost while it ran: not compiled until the owner turns it back on.
    Off,
    /// From outside, and the owner allowed it.
    Allowed,
}

#[derive(Default)]
struct State {
    outside: BTreeSet<u64>,
    allowed: BTreeSet<u64>,
    off: BTreeSet<u64>,
}

static STATE: Mutex<State> = Mutex::new(State {
    outside: BTreeSet::new(),
    allowed: BTreeSet::new(),
    off: BTreeSet::new(),
});

fn state() -> std::sync::MutexGuard<'static, State> {
    // The sets hold no invariant a panic could break midway.
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The code key of `text`: what two copies of one shader share, whatever their `// @` lines say.
pub fn key_of(text: &str) -> u64 {
    ledger::version::fnv1a64(key_text(text).as_bytes())
}

/// `text` came from outside the machine (an import, a stain someone sent): it waits until [`allow`]ed.
pub fn mark_outside(text: &str) {
    state().outside.insert(key_of(text));
}

/// The owner allows `text`, and every copy of it.
pub fn allow(text: &str) {
    state().allowed.insert(key_of(text));
}

/// `text` is turned off, whoever wrote it: a lost GPU came back with it running ([`crate::pipeline_cache::PipelineCache::recover`]).
pub fn turn_off(text: &str) {
    #[cfg(feature = "controls")]
    if probe::keeps_on() {
        return;
    }
    state().off.insert(key_of(text));
}

/// The owner turns `text` back on.
pub fn turn_on(text: &str) {
    state().off.remove(&key_of(text));
}

/// The code keys the owner has allowed, for the app to keep between runs.
pub fn allowed_keys() -> Vec<u64> {
    state().allowed.iter().copied().collect()
}

/// The code keys the app kept ([`allowed_keys`]), allowed again.
pub fn restore_allowed(keys: &[u64]) {
    state().allowed.extend(keys.iter().copied());
}

/// What `text` stands at.
pub fn standing(text: &str) -> Standing {
    let key = key_of(text);
    let s = state();
    if s.off.contains(&key) {
        return Standing::Off;
    }
    match (s.outside.contains(&key), s.allowed.contains(&key)) {
        (false, _) => Standing::Own,
        (true, false) => Standing::Waiting,
        (true, true) => Standing::Allowed,
    }
}

/// A node of a stain that was put back to its default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Held {
    /// Its position in the stain as given.
    pub node: usize,
    pub kind: Kind,
    /// Why: [`Standing::Waiting`] or [`Standing::Off`].
    pub standing: Standing,
}

impl Held {
    /// What the node says of itself.
    pub fn note(&self) -> &'static str {
        note(self.standing)
    }
}

fn note(standing: Standing) -> &'static str {
    match standing {
        Standing::Off => "turned off: the GPU was lost",
        _ => "not allowed yet",
    }
}

/// The occupant a node of `kind` has while its own source waits: the shipped zero field for a source, the pass-through
/// for the combiner, the identity for the rest.
// The plan is unclear here; "its slot's default" is not defined, so chose the one each slot has when a node is new:
// nothing, the zero field, the pass-through combiner.
fn default_of(kind: Kind) -> Occupant {
    match kind {
        Kind::Source => Occupant::Named(ZERO.to_owned()),
        Kind::Combiner => Occupant::Named(PASS_THROUGH.to_owned()),
        _ => Occupant::None,
    }
}

/// `stain` with each node whose source waits at its slot's default, and which nodes those are.
pub fn held(stain: &Stain) -> Result<(Stain, Vec<Held>), AssembleError> {
    let mut nodes: Vec<Node> = stain.nodes().to_vec();
    let mut out = Vec::new();
    for (i, n) in nodes.iter_mut().enumerate() {
        let Occupant::Custom(text) = &n.occupant else {
            continue;
        };
        let why = standing(text);
        if !matches!(why, Standing::Waiting | Standing::Off) {
            continue;
        }
        n.occupant = default_of(n.kind);
        let ports = in_ports(n.kind, &declaration(n.kind, &n.occupant)?).len();
        n.inputs.resize(ports, None);
        out.push(Held {
            node: i,
            kind: n.kind,
            standing: why,
        });
    }
    if out.is_empty() {
        return Ok((stain.clone(), out));
    }
    Ok((Stain::new(nodes)?, out))
}

/// Refuses `text` if it waits or is off: the assembler's last word, whatever path asked.
pub fn refuse_held(text: &str) -> Result<(), AssembleError> {
    match standing(text) {
        s @ (Standing::Waiting | Standing::Off) => Err(AssembleError::Occupant(note(s).to_owned())),
        _ => Ok(()),
    }
}

/// A test's control's reach into [`turn_off`], on this thread only.
#[cfg(feature = "controls")]
pub mod probe {
    use std::cell::Cell;

    thread_local! {
        static KEEPS_ON: Cell<bool> = const { Cell::new(false) };
    }

    /// `f` run with [`super::turn_off`] doing nothing, as a recovery that leaves the node running would.
    pub fn keep_on_in<T>(f: impl FnOnce() -> T) -> T {
        let before = KEEPS_ON.with(|l| l.replace(true));
        let out = f();
        KEEPS_ON.with(|l| l.set(before));
        out
    }

    pub(super) fn keeps_on() -> bool {
        KEEPS_ON.with(Cell::get)
    }
}
