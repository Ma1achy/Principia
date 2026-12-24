//! The Inspector's measurement panel (ic_inspector_scratchpad § "Measurement readouts", § "Degeneracy routing"): the
//! IC's measurements as edited, in two groups by the frame each is read in.
//!
//! - **class · canonical frame**: the pair separations, the two side ratios, each body's distance from the centre of mass, the interior
//!   angles, `α, β`, each `|pᵢ|`, the Jacobi momenta, `E`, `L_z` and `I`, read off the canonical representative, so
//!   none moves under the four handles (`engine::inspector::readouts::Class`).
//! - **gauge · as built**: the size `R = √I`, the total momentum `P` and the boost `v_com`, which are the gauge, and
//!   `κ_C`, how well canonicalisation removes it (`engine::inspector::readouts::Gauge`). Each moves with its own handle.
//!
//! `κ_C` past its flag names the site: `ρ → 0` where the canonical `|ρ̃|` (on `I = 1`) is below the size `R`, else
//! `R → 0`. `κ_C` grows as `1/|ρ̃|` and as `1/R`, so the smaller names the cause.

use engine::contract::display;
use engine::inspector::canonical::canonical;
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::{class, gauge, pairs};

use super::readouts::DASH;

/// A degree.
fn degrees(radians: f64) -> String {
    format!("{:.1}°", radians.to_degrees())
}

fn vector(v: [f64; 2]) -> String {
    format!("{:+.3} · {:+.3}", v[0], v[1])
}

/// The panel's rows, each `(name, value)`, in two groups, each led by its heading as a row with an empty value.
pub fn rows(ic: &PlainIc) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let body = |k: usize| display::body_name(k as u32).unwrap_or(DASH);
    if let Some(c) = class(ic) {
        out.push(("class · canonical frame".into(), String::new()));
        for k in 0..pairs().len() {
            let name = display::pair_name(k as u32).unwrap_or(DASH);
            out.push((format!("r {name}"), format!("{:.4}", c.separations[k])));
        }
        out.push((
            super::readouts::SIDE_RATIOS.into(),
            super::readouts::side_ratios(c.side_ratios),
        ));
        for k in 0..3 {
            out.push((
                format!("{} from CoM", body(k)),
                format!("{:.4}", c.com_distance[k]),
            ));
        }
        for k in 0..3 {
            out.push((format!("angle at {}", body(k)), degrees(c.angles[k])));
        }
        out.push(("α, β".into(), format!("{:.4} · {:+.4}", c.alpha, c.beta)));
        for k in 0..3 {
            out.push((format!("|p| {}", body(k)), format!("{:.4}", c.momenta[k])));
        }
        out.push(("p_ρ".into(), vector(c.jacobi[0])));
        out.push(("p_λ".into(), vector(c.jacobi[1])));
        out.push(("E".into(), format!("{:.5}", c.energy)));
        out.push(("L_z".into(), format!("{:+.5}", c.l_z)));
        out.push(("I".into(), format!("{:.5}", c.inertia)));
    }
    if let Some(g) = gauge(ic) {
        out.push(("gauge · as built".into(), String::new()));
        out.push(("R = √I".into(), format!("{:.4e}", g.size)));
        out.push(("P".into(), vector(g.p_total)));
        out.push(("v_com".into(), vector(g.v_com)));
        out.push(("κ_C".into(), kappa(ic, g.kappa, g.flagged())));
    }
    out
}

/// `κ_C`'s value, and past its flag the site it flags.
fn kappa(ic: &PlainIc, k: f64, flagged: bool) -> String {
    let value = if k.is_finite() {
        format!("{k:.2e}")
    } else {
        "∞".to_owned()
    };
    if !flagged {
        return value;
    }
    let size = libm::sqrt(ic.inertia());
    let share = canonical(ic).map_or(0.0, |c| libm::hypot(c.rho_t[0], c.rho_t[1]));
    let site = if share < size { "ρ → 0" } else { "R → 0" };
    format!("{value} ⚠ {site}")
}
