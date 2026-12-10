//! The footer: the check `q₁ · q₂ = 0`, the hidden directions and the residual, with Revert and Apply.

use engine::chart_preview::Built;
use engine::contract::sim_config::Latent;

use super::axes::{unit, AxisDraft, Kind};
use crate::explore::manifold_view::{dot, AXES};

/// The orthogonality check's tolerance, on the unit axes' dot product.
pub const ORTHOGONAL: f64 = 1e-6;

/// `q₁ · q₂` of the unit axes, `None` unless both are latent directions: a physical or Burrau axis has no one
/// direction to dot.
pub fn cross_dot(axes: &[AxisDraft; 2]) -> Option<f64> {
    let both = axes.iter().all(|a| a.kind == Kind::Latent);
    both.then(|| dot(&unit(&axes[0].q), &unit(&axes[1].q)))
}

/// The check against `q₁ · q₂ = d`: "✔" while the axes are orthogonal, `|d|` within [`ORTHOGONAL`], else "✖" (the
/// heavy marks, which the monospace font draws; its fonts have no light ✓ or ✗).
pub fn mark(d: f64) -> &'static str {
    if d.abs() <= ORTHOGONAL {
        "✔"
    } else {
        "✖"
    }
}

/// The hidden directions of two latent axes: those neither touches, by name.
pub fn hidden_latent(q: &[Latent; 2]) -> Vec<&'static str> {
    (0..AXES.len())
        .filter(|&i| q[0][i] == 0.0 && q[1][i] == 0.0)
        .map(|i| AXES[i])
        .collect()
}

/// The footer's line: the check, the hidden directions, and the residual the chart pins the rest by.
pub fn line(axes: &[AxisDraft; 2], built: Option<&Built>) -> String {
    let check = match cross_dot(axes) {
        Some(d) => format!("q₁ · q₂ = {d:.3} {}", mark(d)),
        None => "q₁ · q₂ = —".to_owned(),
    };
    let hidden: Vec<&str> = match built {
        Some(chart) => chart.hidden.iter().map(|&i| AXES[i]).collect(),
        None => Vec::new(),
    };
    let mut text = format!("{check} hidden directions: {}", hidden.join(" "));
    if let Some(chart) = built {
        if !chart.residual.is_empty() {
            text.push_str(&format!(" (residual: {})", chart.residual.join("; ")));
        }
    }
    text
}
