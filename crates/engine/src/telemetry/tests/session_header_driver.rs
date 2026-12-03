//! The session header records "off" only for a driver on the measured list (`compute::MEASURED`). Criteria, written
//! before the run:
//! - lavapipe and Apple's GPU, both listed, record the modes the table states and no `driver_unverified`;
//! - a Vulkan adapter not listed (an NVIDIA card) records every stage "unknown" and `driver_unverified: true`, never
//!   "off", for either setting;
//! - the key is the API and the adapter's name: an Apple name on Vulkan, or a listed name on another API, is not listed;
//! - every entry names its run, and no entry is for a driver that is not a real adapter prefix (non-empty).
//!
//! Each test registers the control that must make it fail.

use serde_json::{json, Map, Value};

use crate::compute::{driver_measured, MEASURED};
use crate::contract::fast_math::FastMath;
use crate::contract::profile::Api;
use crate::telemetry::session::{build, header_with_fast_math, Adapter, AdapterMemory, Host};

fn adapter(api: Api, name: &str) -> Adapter {
    Adapter {
        name: name.to_owned(),
        api,
        driver: "a driver".to_owned(),
        memory: AdapterMemory::Unified,
        f64: false,
    }
}

/// The header's `fast_math` as written JSON for `adapter` under `setting`.
fn record(adapter: &Adapter, setting: FastMath) -> Value {
    let host = Host {
        cpu: "a cpu".to_owned(),
        cpu_cores_available: 4,
        cpu_cores_total: Some(4),
        ram_bytes: Some(16 << 30),
    };
    let h = header_with_fast_math(
        Some(adapter),
        &host,
        build("abc123", "release", ""),
        Map::new(),
        setting,
    )
    .expect("the header is not written");
    serde_json::to_value(h).expect("the header does not serialise")["fast_math"].clone()
}

fn check_unverified(name: &str) {
    for setting in [FastMath::Off, FastMath::On] {
        let got = record(&adapter(Api::Vulkan, name), setting);
        let want = json!({
            "setting": if setting == FastMath::Off { "off" } else { "on" },
            "compiled": {"compute": "unknown", "vertex": "unknown", "fragment": "unknown"},
            "driver_unverified": true
        });
        assert_eq!(
            got, want,
            "an unlisted driver is not recorded as wgpu's path, driver unverified"
        );
    }
}

#[test]
fn session_header_driver_unlisted_is_unverified() {
    check_unverified("NVIDIA GeForce RTX 2080 SUPER");
}

validation::negative_control!(
    session_header_driver_unlisted_is_unverified,
    "lavapipe, a listed driver, required to read unverified",
    expected = "an unlisted driver is not recorded as wgpu's path, driver unverified",
    check_unverified("llvmpipe (LLVM 19.1.1, 256 bits)")
);

fn check_listed(api: Api, name: &str, compute: &str) {
    let got = record(&adapter(api, name), FastMath::Off);
    assert_eq!(
        got["compiled"]["compute"], compute,
        "a listed driver's compute mode is not the one its path compiles"
    );
    assert!(
        got.get("driver_unverified").is_none(),
        "a listed driver is recorded as unverified"
    );
}

#[test]
fn session_header_driver_listed_is_off() {
    check_listed(Api::Vulkan, "llvmpipe (LLVM 19.1.1, 256 bits)", "off");
    check_listed(Api::Metal, "Apple M3 Pro", "off");
}

validation::negative_control!(
    session_header_driver_listed_is_off,
    "an unlisted Vulkan adapter required to read off",
    expected = "a listed driver's compute mode is not the one its path compiles",
    check_listed(Api::Vulkan, "NVIDIA GeForce RTX 2080 SUPER", "off")
);

fn check_keyed() {
    assert!(driver_measured(Api::Vulkan, "llvmpipe (LLVM 19.1.1)"));
    assert!(
        !driver_measured(Api::Vulkan, "Apple M3 Pro"),
        "an entry matches on the name alone, not the API"
    );
    assert!(
        !driver_measured(Api::Dx12, "llvmpipe (LLVM 19.1.1)"),
        "an entry matches on the name alone, not the API"
    );
}

#[test]
fn session_header_driver_keyed_by_api_and_name() {
    check_keyed();
}

validation::negative_control!(
    session_header_driver_keyed_by_api_and_name,
    "an Apple name on Vulkan required to be measured",
    expected = "an entry matches on the name alone, not the API",
    assert!(
        driver_measured(Api::Vulkan, "Apple M3 Pro"),
        "an entry matches on the name alone, not the API"
    )
);

fn check_runs(list: &[crate::compute::MeasuredDriver]) {
    assert!(!list.is_empty(), "the measured list is empty");
    for m in list {
        assert!(
            !m.adapter_prefix.is_empty() && !m.run.trim().is_empty(),
            "an entry has no adapter or names no run"
        );
    }
}

#[test]
fn session_header_driver_entries_name_their_run() {
    check_runs(MEASURED);
}

validation::negative_control!(
    session_header_driver_entries_name_their_run,
    "an entry with no run",
    expected = "an entry has no adapter or names no run",
    check_runs(&[crate::compute::MeasuredDriver {
        api: Api::Vulkan,
        adapter_prefix: "x",
        run: " ",
    }])
);
