//! WGSL text with naga's numbered phi names canonicalised, for digests that pin what code does and not how naga numbered
//! it.
//!
//! The kernel's WGSL (`crates/render/wgsl/`, `crates/ledger/wgsl/shape.wgsl`) is naga's translation of rust-gpu's
//! SPIR-V. naga's SPIR-V front end names each phi local `phi_{result_id}` (the writer adds a trailing `_`, as it does to
//! any name ending in a digit), and a SPIR-V result id is numbered across the whole module: any kernel change renumbers
//! every phi in every snippet, though no snippet's code changed. [`canonical`] renames each `phi_<digits>_` identifier
//! to `phi_<k>_`, `k` counting distinct names in order of first occurrence over the whole text, so two texts that
//! differ only in that numbering give one text.
//!
//! The rename is one map over the whole text, never reset per function, so it is injective: two names stay two, and a
//! read moved from one phi to another still changes the text. Don't widen it to naga's other numbered names (`_eN`,
//! `local_N`, `param_N`, `member_N`, a snippet's `<prefix>_tN_` and `<prefix>_fN`): they are numbered per function or
//! by the lift, so a change to one is a change to the code.

use std::collections::HashMap;

/// Whether `c` continues a WGSL identifier. Any alphanumeric counts, so `phi_1_` inside a longer non-ASCII identifier
/// is not read as a name of its own.
fn word(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Whether `token`, a whole identifier, is one of naga's phi names: `phi_`, one or more ASCII digits, `_`.
fn is_phi(token: &str) -> bool {
    token
        .strip_prefix("phi_")
        .and_then(|t| t.strip_suffix('_'))
        .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// `source` with every phi name renumbered in order of first occurrence; every other byte as it was.
#[must_use]
pub fn canonical(source: &str) -> String {
    let mut names: HashMap<&str, usize> = HashMap::new();
    let mut out = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(start) = rest.find(word) {
        out.push_str(&rest[..start]);
        let after = &rest[start..];
        let len = after.find(|c| !word(c)).unwrap_or(after.len());
        let token = &after[..len];
        if is_phi(token) {
            let next = names.len();
            let k = *names.entry(token).or_insert(next);
            out.push_str("phi_");
            out.push_str(&k.to_string());
            out.push('_');
        } else {
            out.push_str(token);
        }
        rest = &after[len..];
    }
    out.push_str(rest);
    out
}
