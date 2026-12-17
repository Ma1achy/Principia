//! Chart position's native half, for render's `chart_position` tests, which cannot reach the kernel: the target's
//! projection at f32 through the fragment entry the generated WGSL translates (`kernel::stage::fragment::project_at`),
//! the encode's clamp bits and `z` beside it, and the same placement drawn on a device from the occupant's own WGSL
//! ([`render::chart_position::block`]).

use kernel::chart::{InvariantLE, InvariantLK, Latent, MassSimplex};
use kernel::encode::project::Leaving;
use kernel::generated::fragment_words::{PROJECT_LEAVES, PROJECT_POINT, PROJECT_WORDS};
use kernel::generated::links::Defaults;
use kernel::stage::decode::UniformChart;
use kernel::stage::fragment::{project_at, FragmentChart};
use render::bind::ViewOutput;
use render::chart_position::{block, sides, Placed, Resolved, Target};
use render::presets::DecodeChart;

pub use kernel::decode::Ic;
pub use kernel::generated::constants::ChartConstants;
pub use kernel::generated::links::LinkParams;
pub use kernel::stage::decode::DecodeUniforms;

use crate::decode_preset::{self as dp, Scene};

/// The decode chart whose uniform a target reads.
pub fn chart_of(target: Target) -> DecodeChart {
    match target {
        Target::Latent => DecodeChart::Latent,
        Target::InvariantLE => DecodeChart::InvariantLE,
        Target::InvariantLK => DecodeChart::InvariantLK,
        Target::MassSimplex => DecodeChart::MassSimplex,
    }
}

/// The harness's uniform for `target`'s chart.
pub fn uniforms(target: Target) -> DecodeUniforms {
    dp::uniforms(chart_of(target))
}

/// The latent chart's rows `z₀`, `q₁`, `q₂` in `u` (zero for another target).
pub fn rows(target: Target, u: &DecodeUniforms) -> [[f32; 8]; 3] {
    if target != Target::Latent {
        return [[0.0; 8]; 3];
    }
    let c = Latent::<f32>::from_uniform(&u.chart);
    [c.z0, c.q1, c.q2]
}

fn project_of<C: FragmentChart + Leaving>(u: &DecodeUniforms, ic: &Ic<f32>) -> ([f32; 2], bool) {
    let mut words = [0u32; PROJECT_WORDS];
    let flat: [f32; 15] = [
        ic.m[0], ic.m[1], ic.m[2], ic.r[0][0], ic.r[0][1], ic.r[1][0], ic.r[1][1], ic.r[2][0],
        ic.r[2][1], ic.p[0][0], ic.p[0][1], ic.p[1][0], ic.p[1][1], ic.p[2][0], ic.p[2][1],
    ];
    for (w, x) in words.iter_mut().zip(flat) {
        *w = x.to_bits();
    }
    project_at::<C, Defaults>(u, &mut words);
    (
        [
            f32::from_bits(words[PROJECT_POINT]),
            f32::from_bits(words[PROJECT_POINT + 1]),
        ],
        words[PROJECT_LEAVES] != 0,
    )
}

/// The encode's clamp bits and `z` of `ic` at f32, as the fragment's `frag_encode` gives them.
pub fn clamped(ic: &Ic<f32>) -> (u32, [f32; 8]) {
    let e = kernel::encode::encode::<Defaults, f32>(ic);
    (e.blocks.clamped, e.blocks.z)
}

/// `target`'s placement of `ic` on the chart of `u`, native: what the occupant's `chart_position_place` returns.
pub fn native(target: Target, u: &DecodeUniforms, ic: &Ic<f32>) -> Placed {
    let (point, leaves) = match target {
        Target::Latent => project_of::<Latent<f32>>(u, ic),
        Target::InvariantLE => project_of::<InvariantLE<f32>>(u, ic),
        Target::InvariantLK => project_of::<InvariantLK<f32>>(u, ic),
        Target::MassSimplex => project_of::<MassSimplex<f32>>(u, ic),
    };
    let side = if target == Target::Latent {
        let [_, q1, q2] = rows(target, u);
        let (bits, z) = clamped(ic);
        sides(bits, &z, &q1, &q2)
    } else {
        [0.0, 0.0]
    };
    Placed {
        point,
        leaves,
        sides: side,
    }
}

fn lit(x: f32) -> String {
    format!("bitcast<f32>({:#010x}u)", x.to_bits())
}

/// `target`'s placement of each of `states` drawn on the device by the occupant's WGSL, `rewrite` applied to that WGSL
/// first (the identity for the occupant as it ships): one pixel per state, over the harness's uniform for the chart.
pub fn drawn(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: Target,
    states: &[Ic<f32>],
    rewrite: &dyn Fn(String) -> String,
) -> Result<Vec<Placed>, String> {
    let n = states.len() as u32;
    let scene = Scene::lattice(chart_of(target), [n, 1], 10)?;
    // The scene binds the chart's uniform where the generated sections declare it; the occupant's copy is moved there.
    let text = rewrite(block(Resolved::Chart(target))?).replace(
        &format!(
            "@group({}) @binding({})",
            render::chart_position::UNIFORM_GROUP,
            render::chart_position::UNIFORM_BINDING
        ),
        "@group(2) @binding(3)",
    );
    let mut arms = String::new();
    for (i, s) in states.iter().enumerate() {
        let v2 = |v: [f32; 2]| format!("vec2<f32>({}, {})", lit(v[0]), lit(v[1]));
        arms.push_str(&format!(
            "        case {i}u: {{ m = vec3<f32>({}, {}, {}); r = array<vec2<f32>, 3>({}, {}, {}); \
             p = array<vec2<f32>, 3>({}, {}, {}); }}\n",
            lit(s.m[0]),
            lit(s.m[1]),
            lit(s.m[2]),
            v2(s.r[0]),
            v2(s.r[1]),
            v2(s.r[2]),
            v2(s.p[0]),
            v2(s.p[1]),
            v2(s.p[2]),
        ));
    }
    let view = format!(
        "{text}
fn view(rc: RenderContext, l: Lanes) -> vec4<u32> {{
    var m: vec3<f32>;
    var r: array<vec2<f32>, 3>;
    var p: array<vec2<f32>, 3>;
    switch (u32(l.screen.pixel.x)) {{
{arms}        default: {{}}
    }}
    let o = chart_position_place(m, r, p);
    let s = vec2<u32>(o.sides + vec2<f32>(1.0));
    return vec4<u32>(bitcast<u32>(o.point.x), bitcast<u32>(o.point.y), select(0u, 1u, o.leaves) | (s.x << 1u) | (s.y << 3u),
        select(0u, 1u, o.projected));
}}
"
    );
    let image = scene.draw_view(device, queue, &view, ViewOutput::Words)?;
    (0..n)
        .map(|x| {
            let w = image.words(x, 0);
            if w[3] != 1 {
                return Err(format!("state {x}: the occupant projected nothing"));
            }
            Ok(Placed {
                point: [f32::from_bits(w[0]), f32::from_bits(w[1])],
                leaves: w[2] & 1 != 0,
                sides: [
                    ((w[2] >> 1) & 3) as f32 - 1.0,
                    ((w[2] >> 3) & 3) as f32 - 1.0,
                ],
            })
        })
        .collect()
}

/// The latent chart of rows `z₀`, `q₁`, `q₂` as the harness's uniform.
pub fn latent(z0: [f32; 8], q1: [f32; 8], q2: [f32; 8]) -> DecodeUniforms {
    let mut u = dp::uniforms(DecodeChart::Latent);
    u.chart = Latent { z0, q1, q2 }.uniform();
    u
}

fn decoded_of<C: FragmentChart>(u: &DecodeUniforms, uv: [f64; 2]) -> Ic<f64> {
    C::from_uniform(&u.chart)
        .decode_at_params::<Defaults, f64>(uv[0], uv[1], &LinkParams::DEFAULT)
        .ic
}

/// The state `target`'s chart of `u` shows at the chart point `uv`, decoded at f64.
pub fn decoded(target: Target, u: &DecodeUniforms, uv: [f64; 2]) -> Ic<f64> {
    match target {
        Target::Latent => decoded_of::<Latent<f32>>(u, uv),
        Target::InvariantLE => decoded_of::<InvariantLE<f32>>(u, uv),
        Target::InvariantLK => decoded_of::<InvariantLK<f32>>(u, uv),
        Target::MassSimplex => decoded_of::<MassSimplex<f32>>(u, uv),
    }
}

/// `ic` rounded to f32.
pub fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

/// A canonical state from its masses and Jacobi data: `ρ̃ = (a, 0)`, `λ̃ = (b, c)` with `a² + b² + c² = 1`, the Jacobi
/// momenta `p_ρ`, `p_λ`.
pub fn canonical(m: [f64; 3], [a, b, c]: [f64; 3], p_rho: [f64; 2], p_lambda: [f64; 2]) -> Ic<f64> {
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [a / mu_rho.sqrt(), 0.0];
    let lambda = [b / mu_lambda.sqrt(), c / mu_lambda.sqrt()];
    let w1 = m[1] / m01;
    let r0 = [
        -w1 * rho[0] - m[2] * lambda[0],
        -w1 * rho[1] - m[2] * lambda[1],
    ];
    let r1 = [r0[0] + rho[0], r0[1] + rho[1]];
    let r2 = [m01 * lambda[0], m01 * lambda[1]];
    let p2 = p_lambda;
    let p1 = [p_rho[0] - w1 * p2[0], p_rho[1] - w1 * p2[1]];
    let p0 = [-p1[0] - p2[0], -p1[1] - p2[1]];
    Ic {
        m,
        r: [r0, r1, r2],
        p: [p0, p1, p2],
    }
}

/// `ic` with word `k` of its fifteen (`m`, `r`, `p` in order) moved by `ulps` f32 ulps.
pub fn nudged(ic: &Ic<f32>, k: usize, ulps: i64) -> Ic<f32> {
    let mut flat = [
        ic.m[0], ic.m[1], ic.m[2], ic.r[0][0], ic.r[0][1], ic.r[1][0], ic.r[1][1], ic.r[2][0],
        ic.r[2][1], ic.p[0][0], ic.p[0][1], ic.p[1][0], ic.p[1][1], ic.p[2][0], ic.p[2][1],
    ];
    flat[k] = f32::from_bits((i64::from(flat[k].to_bits()) + ulps) as u32);
    Ic {
        m: [flat[0], flat[1], flat[2]],
        r: [[flat[3], flat[4]], [flat[5], flat[6]], [flat[7], flat[8]]],
        p: [
            [flat[9], flat[10]],
            [flat[11], flat[12]],
            [flat[13], flat[14]],
        ],
    }
}

/// Whether `target`'s native status of `ic` (leaves and sides) changes when any of its words moves `ulps` f32 ulps:
/// the state lies in the margin band, where a backend's rounding can change the status.
pub fn in_band(target: Target, u: &DecodeUniforms, ic: &Ic<f32>, ulps: i64) -> bool {
    let at = native(target, u, ic);
    (0..15).any(|k| {
        [-ulps, ulps].into_iter().any(|s| {
            let b = native(target, u, &nudged(ic, k, s));
            b.leaves != at.leaves || b.sides != at.sides
        })
    })
}

/// The decode-f32-eps gate's threshold `F`, in f32 eps: the register's tolerance for an f32 route through the links.
pub fn factor() -> f64 {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    crate::gate::config(&root, "decode-f32-eps")
        .expect("decode-f32-eps's gate.json")
        .threshold
        .value
}

fn project64_of<C: UniformChart + Leaving>(u: &DecodeUniforms, ic: &Ic<f64>) -> Placed64
where
    f64: From<<C as kernel::chart::Chart>::Param>,
{
    let chart = C::from_uniform(&u.chart);
    let e = kernel::encode::encode::<Defaults, f64>(ic);
    let p = kernel::encode::project::project::<Defaults, f64, C>(&chart, &e, 0.0);
    Placed64 {
        point: p.point,
        leaves: p.leaves,
        clamped: e.blocks.clamped,
        z: e.blocks.z,
    }
}

/// [`native`]'s projection at f64, with the encode's clamp bits and `z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed64 {
    pub point: [f64; 2],
    pub leaves: bool,
    pub clamped: u32,
    pub z: [f64; 8],
}

/// `target`'s projection of `ic` at f64: the leaving rule away from f32's margin band.
pub fn native64(target: Target, u: &DecodeUniforms, ic: &Ic<f64>) -> Placed64 {
    match target {
        Target::Latent => project64_of::<Latent<f32>>(u, ic),
        Target::InvariantLE => project64_of::<InvariantLE<f32>>(u, ic),
        Target::InvariantLK => project64_of::<InvariantLK<f32>>(u, ic),
        Target::MassSimplex => project64_of::<MassSimplex<f32>>(u, ic),
    }
}

/// [`native64`] as the source reads it: the f64 point and sides narrowed to f32.
pub fn placed(target: Target, u: &DecodeUniforms, p: &Placed64) -> Placed {
    let [_, q1, q2] = rows(target, u);
    let z = p.z.map(|x| x as f32);
    Placed {
        point: p.point.map(|x| x as f32),
        leaves: p.leaves,
        sides: if target == Target::Latent {
            sides(p.clamped, &z, &q1, &q2)
        } else {
            [0.0, 0.0]
        },
    }
}

/// Chart position on the shape sphere, drawn on a device through the production State map with its node at the
/// sphere (and the mirror option `mirror`): one sample per `n`, its state the shape `n` under masses `m` at rest,
/// built by the chart's own inverse (`kernel::chart::shape_sphere::inverse`, `I = 1`, `φ_f = 0`) and rounded to f32.
/// Each sample's drawn colour, as OKLab.
pub fn sphere_drawn(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ns: &[[f64; 3]],
    m: [f64; 3],
    mirror: bool,
) -> Result<Vec<[f64; 3]>, String> {
    let ics: Vec<Ic<f32>> = ns
        .iter()
        .map(|&n| {
            let inv = kernel::chart::shape_sphere::inverse(n, 1.0f64, 0.0);
            narrow(&canonical(
                m,
                [inv.rho_t[0], inv.lambda_t[0], inv.lambda_t[1]],
                [0.0; 2],
                [0.0; 2],
            ))
        })
        .collect();
    sphere_drawn_states(device, queue, &ics, mirror)
}

/// [`sphere_drawn`] over the states `ics` as given.
pub fn sphere_drawn_states(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    ics: &[Ic<f32>],
    mirror: bool,
) -> Result<Vec<[f64; 3]>, String> {
    use crate::golden_scene::{render_stain, row_scene, Colouring};
    let count = u32::try_from(ics.len()).map_err(|e| e.to_string())?;
    let mut scene = row_scene("chart position sphere", count, Colouring::View("state"))?;
    for (i, ic) in (0..count).zip(ics) {
        scene
            .set
            .sample(i)
            .r(ic.r)
            .p(ic.p)
            .state(ledger::display::State::Bounded.code());
        let d = scene.set.ic(i);
        (d.m0, d.m1, d.m2) = (ic.m[0], ic.m[1], ic.m[2]);
    }
    let mut g = engine::contract::stain::preset::library()
        .map_err(|e| format!("{e:?}"))?
        .into_iter()
        .find(|p| p.id == "state_map")
        .ok_or("no State map preset")?
        .graph;
    let id = g
        .nodes()
        .find(|n| {
            matches!(&n.occupant, engine::stain::Occupant::Named(name)
                if engine::contract::stain::chart_position::is_source(name))
        })
        .map(|n| n.id)
        .ok_or("no Chart position node")?;
    let set = |g: &mut engine::stain::StainGraph, name: &str, v: u32| {
        g.set_param(id, name, vec![f64::from(v)])
            .map_err(|e| format!("{e:?}"))
    };
    set(&mut g, "target", render::chart_position::TARGET_SPHERE)?;
    set(&mut g, "mirror", u32::from(mirror))?;
    let c = g.canonical().map_err(|e| format!("{e:?}"))?;
    let image = render_stain(
        device,
        queue,
        c.stain(),
        &scene.set,
        &scene.context,
        &|node, name| c.nodes[node].params.get(name).cloned(),
    )?;
    let width = scene.size().0;
    (0..count)
        .map(|i| {
            let &(x, y) = scene.pixels(i).first().ok_or("a sample with no pixel")?;
            let p = image[(y * width + x) as usize];
            Ok(render::colour::space::linear_to_oklab(
                [p[0], p[1], p[2]].map(f64::from),
            ))
        })
        .collect()
}
