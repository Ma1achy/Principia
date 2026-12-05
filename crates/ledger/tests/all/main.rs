//! ledger's integration tests, as one test binary: one module per test file, so the crate links one test executable
//! rather than one per file. `Cargo.toml` sets `autotests = false` and names this file as the one `[[test]]`, so a
//! file under `tests/` that no `mod` here reaches is compiled into nothing; `layout`'s test fails naming any such
//! file. Each file's module is `pub`, so the public items a file declares stay reachable.
//!
//! The paths the tests read are found at run time ([`manifest_dir`], [`repo_root`]), never baked in at build time,
//! so a binary built in one checkout runs against another (nextest's `--workspace-remap`, which sets
//! `CARGO_MANIFEST_DIR` for the run).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// ledger's manifest folder, `crates/ledger`, from `CARGO_MANIFEST_DIR` at run time: cargo and nextest set it for
/// every test they run, and nextest's `--workspace-remap` sets it to the checkout the run reads.
pub fn manifest_dir() -> &'static str {
    static DIR: OnceLock<String> = OnceLock::new();
    DIR.get_or_init(|| {
        std::env::var("CARGO_MANIFEST_DIR")
            .expect("CARGO_MANIFEST_DIR is unset: run ledger's tests through cargo or nextest")
    })
}

/// The workspace root, two folders above [`manifest_dir`], as the tests have always spelled it (`crates/ledger/../..`).
pub fn repo_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| Path::new(manifest_dir()).join("../.."))
}

/// The fixture ledger and the checks some test files share, beside this folder as before the merge.
#[path = "../support/mod.rs"]
mod support;

mod layout;

pub mod arctan;
pub mod arctan_sum_bits;
pub mod catalogue;
pub mod circle;
pub mod coll_floor_register;
pub mod constants;
pub mod declared_range_fields;
pub mod declared_ranges;
pub mod departed_bit;
pub mod derived;
pub mod detail_segments;
pub mod display_names;
pub mod diverging_range;
pub mod drift_floor_defaults;
pub mod field_descriptions;
pub mod fixtures;
pub mod fragment_words;
pub mod gen_run;
pub mod ic_descriptor_layout;
pub mod ic_read;
pub mod index_base;
pub mod jcs;
pub mod layout_static;
pub mod link_admissible;
pub mod link_params;
pub mod link_range_evidence;
pub mod link_registry;
pub mod metadata_gate;
pub mod nsub;
pub mod numeric_view_template;
pub mod payload_ledger;
pub mod payload_pack;
pub mod payload_wgsl;
pub mod per_member_loads;
pub mod prelude;
pub mod quad_reduction;
pub mod reductions;
pub mod renderquad;
pub mod schema_version;
pub mod schema_version_links;
pub mod state_detail_roundtrip;
pub mod steppers;
pub mod t_dmin_roundtrip;
pub mod theta_ref;
pub mod times_roundtrip;
pub mod word_accessors;
