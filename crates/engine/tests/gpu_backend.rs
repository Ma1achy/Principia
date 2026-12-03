//! The one rule that maps `PRIN_GPU_BACKEND` to a `wgpu` backend (`engine::gpu`), which the GUI, the validation harness
//! and the xtask renderers all open their device with: `metal` and `vulkan` select theirs, unset the platform's, `dx12`
//! only in a build with the feature, anything else is refused naming the variable.

use engine::gpu::{backend_choice_in, default_backend, BACKEND_VAR};
use validation::negative_control;

/// What `value` selects with the `dx12` feature `dx12`, or `None` where it is refused.
fn selects(value: Option<&str>, dx12: bool) -> Option<wgpu::Backends> {
    backend_choice_in(value, dx12).ok().map(|(b, _)| b)
}

/// The rule's answers, each for the values that matter: unset, each backend, the refused ones.
fn check_rule(rule: impl Fn(Option<&str>, bool) -> Option<wgpu::Backends>) {
    let platform = if default_backend() == "metal" {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    for dx12 in [false, true] {
        assert_eq!(rule(Some("metal"), dx12), Some(wgpu::Backends::METAL));
        assert_eq!(rule(Some("vulkan"), dx12), Some(wgpu::Backends::VULKAN));
        assert_eq!(rule(None, dx12), Some(platform), "unset is the platform's");
        assert_eq!(rule(Some(""), dx12), None);
        assert_eq!(rule(Some("METAL"), dx12), None);
    }
    assert_eq!(rule(Some("dx12"), true), Some(wgpu::Backends::DX12));
    assert_eq!(rule(Some("dx12"), false), None, "dx12 needs the feature");
}

#[test]
fn gpu_backend_rule_selects_each_backend_and_refuses_the_rest() {
    check_rule(selects);
}

negative_control!(
    gpu_backend_rule_selects_each_backend_and_refuses_the_rest,
    "a rule that swaps metal and vulkan",
    expected = "left == right",
    check_rule(|value, dx12| {
        let swapped = match value {
            Some("metal") => Some("vulkan"),
            Some("vulkan") => Some("metal"),
            other => other,
        };
        selects(swapped, dx12)
    })
);

#[test]
fn gpu_backend_refusals_name_the_variable() {
    for (value, dx12) in [(Some("opengl"), true), (Some("dx12"), false)] {
        let err = backend_choice_in(value, dx12).expect_err("refused");
        assert!(err.contains(BACKEND_VAR), "{err}");
    }
    assert!(backend_choice_in(Some("dx12"), false)
        .unwrap_err()
        .contains("dx12"));
}

negative_control!(
    gpu_backend_refusals_name_the_variable,
    "the refusal of a value that is a backend, which has none to name",
    expected = "refused",
    {
        backend_choice_in(Some("vulkan"), false).expect_err("refused");
    }
);
