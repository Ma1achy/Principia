//! The FTLE of one chart pixel, computed in physical phase space.
//!
//! A pixel is decoded to its state `x₀ = (m, r, p)` and the Benettin shadow of `x₀` is marched
//! (`kernel::driver::benettin`): its offset `δ₀` is a function of `x₀`'s masses, never of the chart, so two charts that
//! decode one state give one `λ_T`, bit for bit. The exponent is read from the one sample's march, the first copy of
//! an ensemble; spread copies never enter it.
//!
//! Don't take `δ₀`'s direction from the chart's tangent at the pixel (the offset of the neighbouring pixel): a warp
//! rescales the tangent and keeps its direction, but a different pair of axes through the same state turns it, and
//! then the exponent depends on the chart.

use kernel::chart::ChartDecode;
use kernel::driver::benettin::{ftle_read, march_ftle, BenettinParams};
use kernel::driver::march::{LoopUniforms, Pair};
use kernel::generated::links::Selection;

use crate::compute::ComputeError;
use crate::contract::sim_config::SimConfig;
use crate::decode_dispatch::decode_only_with;
use crate::first_slice::{narrow, MarchKey};

/// `λ_T` at the chart point `uv`: the decode of `chart` under the selection `S`, narrowed once to f32, marched by the
/// pair `P` on the one loop under `march` with the shadow of `params` as its co-march (its offset fixed by the state,
/// dd_integrator §3.8), read at the end of the march by `ftle_read`. NaN where the FTLE is invalid: a failed march, no
/// completed renormalisation, or a regularised pair, whose joint shadow march is not built. `ftle_read` reads on the
/// default landing grid only, so a key on another `Δ_sync` is refused by assertion rather than read on the wrong grid.
pub fn lambda_at<C, S, P>(
    chart: &C,
    uv: [f64; 2],
    sim_key: &SimConfig,
    march: &MarchKey,
    params: BenettinParams<f32>,
) -> Result<f32, ComputeError>
where
    C: ChartDecode,
    S: Selection,
    P: Pair,
    f64: From<C::Param>,
{
    assert_eq!(
        march.delta_sync.to_bits(),
        kernel::regularisation::sync::delta_sync::<f32>().to_bits(),
        "lambda_at marches on the default landing grid only"
    );
    let ic = decode_only_with::<C, S>(chart, uv, sim_key, None)?.ic;
    let u = LoopUniforms::defaults(&march.loop_values);
    let s = march_ftle::<P, f32>(&narrow(&ic), &u, march.radius, params, march.stop_on_escape);
    Ok(ftle_read(&s, &params, march.loop_values.dt_macro))
}
