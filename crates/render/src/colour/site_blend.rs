//! Family A, site-blend (colour_composition §1.1): a direction `n̂` coloured by the weighted mean of site colours,
//! `blend(colours, weights(kernel, {n̂·p_i}), space)`. This is the CPU twin of the shipped node `colour/site_blend` and
//! the owner of its two files, `shaders/wgsl/site_blend/vmf.blocks` (the kernels) and `blend.blocks` (the blend spaces),
//! whose sections the node writes into its own code (`uniforms.kernel.weights`, `uniforms.space.mean`).
//!
//! The kernels: `vmf(κ)`, `w_i = exp(κ(d_i − d_max))`, with `d_max` subtracted so nothing overflows; `topk(k, ks)`, a
//! softmax over the `k` largest `d_i`; and `nearest`, a discrete argmax that never goes through `exp`. The blend space is
//! an explicit parameter: `oklab` takes the mean in OKLab, where the chroma of unlike hues shrinks toward the boundary
//! between sites, and `rgb` takes it on the encoded sRGB of each swatch.
//!
//! The checkerboard ceiling gate on this colour mapping (`cargo xtask gate checkerboard-ceiling --mapping vmf-oklab`)
//! waits for the checkerboard frame loop, which is not built yet; the colour maths here does not depend on it.

use crate::colour::sites::{self, Site};
use crate::colour::space::{linear_to_srgb, oklab_to_linear, srgb_to_linear};
use crate::colour::swatch::{self, Swatch};

/// The shipped node's name in the `colour` slot.
pub const NODE: &str = crate::registry::SITE_BLEND;

/// How the per-site weights are formed from `d_i = n̂·p_i`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kernel {
    /// Every site, `w_i = exp(κ(d_i − d_max))`, `κ ∈ [0.5, 12]`.
    Vmf { kappa: f64 },
    /// The `k` largest `d_i`, a softmax of sharpness `ks ∈ [1, 20]`.
    TopK { k: usize, ks: f64 },
    /// The nearest site alone.
    Nearest,
}

/// Where the weighted mean is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    Oklab,
    Rgb,
}

impl Kernel {
    /// The word of the node's `kernel` choice.
    pub fn name(self) -> &'static str {
        match self {
            Kernel::Vmf { .. } => "vmf",
            Kernel::TopK { .. } => "topk",
            Kernel::Nearest => "nearest",
        }
    }

    /// The position of the kernel in the node's `kernel` choice, or why the node has none for it: it offers the
    /// top-k kernels of [`KEPT`] only.
    fn index(self) -> Result<usize, String> {
        match self {
            Kernel::Vmf { .. } => Ok(0),
            Kernel::TopK { k, .. } => KEPT
                .iter()
                .position(|&n| n == k)
                .map(|at| at + 1)
                .ok_or_else(|| format!("the node's top-k kernels keep {KEPT:?} sites, not {k}")),
            Kernel::Nearest => Ok(KEPT.len() + 1),
        }
    }
}

impl Space {
    pub fn name(self) -> &'static str {
        SPACES[self as usize]
    }
}

/// The numbers of sites the node's top-k kernels keep, in the order its `kernel` choice lists them after vMF.
pub const KEPT: [usize; 4] = [2, 3, 4, 6];
/// The blend-space choices, in the order the node's `space` choice lists them.
pub const SPACES: [&str; 2] = ["oklab", "rgb"];

/// The weights of `d`, as the node's kernel section computes them. The first site of the largest `d` wins a tie.
pub fn weights(kernel: Kernel, d: &[f64]) -> Vec<f64> {
    let mut w = vec![0.0; d.len()];
    if d.is_empty() {
        return w;
    }
    let first = |taken: &[bool]| {
        let mut pick: Option<usize> = None;
        for i in 0..d.len() {
            if !taken[i] && pick.is_none_or(|p| d[i] > d[p]) {
                pick = Some(i);
            }
        }
        pick
    };
    let none = vec![false; d.len()];
    let top = d[first(&none).unwrap_or(0)];
    match kernel {
        Kernel::Vmf { kappa } => {
            for (wi, di) in w.iter_mut().zip(d) {
                *wi = libm::exp(kappa * (di - top));
            }
        }
        Kernel::TopK { k, ks } => {
            let mut taken = none;
            for _ in 0..k.min(d.len()) {
                if let Some(p) = first(&taken) {
                    taken[p] = true;
                    w[p] = libm::exp(ks * (d[p] - top));
                }
            }
        }
        Kernel::Nearest => w[first(&none).unwrap_or(0)] = 1.0,
    }
    w
}

/// The weighted mean of `colours` (OKLab swatches) by `w` in `space`, as linear sRGB clamped to the gamut: the node's
/// section of `blend.blocks`.
pub fn mean(space: Space, w: &[f64], colours: &[Swatch]) -> [f64; 3] {
    let total: f64 = w.iter().sum();
    let gamut = |c: [f64; 3]| c.map(|x| x.clamp(0.0, 1.0));
    let mut acc = [0.0; 3];
    for (wi, c) in w.iter().zip(colours) {
        let v = match space {
            Space::Oklab => *c,
            Space::Rgb => gamut(oklab_to_linear(*c)).map(linear_to_srgb),
        };
        for k in 0..3 {
            acc[k] += wi * v[k];
        }
    }
    let m = acc.map(|x| x / total);
    gamut(match space {
        Space::Oklab => oklab_to_linear(m),
        Space::Rgb => m.map(srgb_to_linear),
    })
}

/// The weighted mean as an OKLab colour, before the conversion to linear sRGB: what the vMF engine's `(a, b)` are.
pub fn mean_lab(w: &[f64], colours: &[Swatch]) -> Swatch {
    let total: f64 = w.iter().sum();
    let mut acc = [0.0; 3];
    for (wi, c) in w.iter().zip(colours) {
        for k in 0..3 {
            acc[k] += wi * c[k];
        }
    }
    acc.map(|x| x / total)
}

/// The colour of `n` over `sites` and their `colours`: `d_i = n·p_i`, the kernel's weights, their mean in `space`.
pub fn blend(
    kernel: Kernel,
    space: Space,
    sites: &[Site],
    colours: &[Swatch],
    n: [f64; 3],
) -> [f64; 3] {
    let count = sites.len().min(colours.len());
    let d: Vec<f64> = sites[..count]
        .iter()
        .map(|p| p[0] * n[0] + p[1] * n[1] + p[2] * n[2])
        .collect();
    mean(space, &weights(kernel, &d), &colours[..count])
}

/// The vMF engine of dd_colouring §3.2 in its own words: `a = C·Σ w_i cos θ_i / Σ w_i`, `b = C·Σ w_i sin θ_i / Σ w_i`,
/// `w_i = exp(κ n̂·p̂_i)`, at the lightness `l`. It calls neither `atan2` nor a hue: the weights act on `(cos θ, sin θ)`.
pub fn vmf_engine(
    sites: &[Site],
    hues_deg: &[f64],
    l: f64,
    c: f64,
    kappa: f64,
    n: [f64; 3],
) -> Swatch {
    let w: Vec<f64> = sites
        .iter()
        .map(|p| libm::exp(kappa * (p[0] * n[0] + p[1] * n[1] + p[2] * n[2])))
        .collect();
    let total: f64 = w.iter().sum();
    let (mut a, mut b) = (0.0, 0.0);
    for (wi, h) in w.iter().zip(hues_deg) {
        let t = h.to_radians();
        a += wi * libm::cos(t);
        b += wi * libm::sin(t);
    }
    [l, c * a / total, c * b / total]
}

// ── The node as a preset ──────────────────────────────────────────────────────────────────────────────────────────

/// One setting of the shipped node: what a preset of the colour map list (colour_composition §7.1) is.
#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub kernel: Kernel,
    pub space: Space,
    pub sites: Vec<Site>,
    pub colours: Vec<Swatch>,
}

impl Preset {
    /// "VMF OKLab": the six axis poles on the Full-OKLab swatch-set at the preset `(L, C)`.
    pub fn vmf_oklab(kappa: f64) -> Preset {
        let (l, c) = swatch::preset_lc();
        Preset {
            kernel: Kernel::Vmf { kappa },
            space: Space::Oklab,
            sites: sites::axes6(),
            colours: swatch::full_oklab(l, c),
        }
    }

    /// The colour of `n` under this setting.
    pub fn colour(&self, n: [f64; 3]) -> [f64; 3] {
        blend(self.kernel, self.space, &self.sites, &self.colours, n)
    }

    /// The values of the node's parameters under this setting, by name.
    pub fn params(&self) -> Result<Vec<(&'static str, Vec<f64>)>, String> {
        let mut out = vec![
            ("kernel", vec![self.kernel.index()? as f64]),
            ("space", vec![self.space as usize as f64]),
            ("sites", sites::flat(&self.sites)),
            ("colours", swatch::flat(&self.colours)),
        ];
        match self.kernel {
            Kernel::Vmf { kappa } => out.push(("sharpness", vec![kappa])),
            Kernel::TopK { ks, .. } => out.push(("sharpness", vec![ks])),
            Kernel::Nearest => {}
        }
        Ok(out)
    }

    /// The text of the shipped node made as this setting: its kernel and space written into the code, and each
    /// parameter's value its default.
    pub fn node_text(&self) -> Result<String, String> {
        let shipped =
            crate::registry::named(crate::assemble::Kind::Map, NODE).map_err(|e| e.to_string())?;
        let params = self.params()?;
        let d = crate::assemble::Declaration::parse(&shipped.source).map_err(|e| e.to_string())?;
        let baked: Vec<&crate::assemble::Uniform> =
            d.uniforms.iter().filter(|u| u.is_baked()).collect();
        let value = |u: &crate::assemble::Uniform| {
            params
                .iter()
                .find(|(n, _)| *n == u.name)
                .map_or_else(|| u.default.clone(), |(_, v)| v.clone())
        };
        let mut text = crate::assemble::params::specialise(&shipped.source, &baked, &value)
            .map_err(|e| e.to_string())?;
        for (name, v) in &params {
            let line = format!("// @uniform {name}:");
            let Some(old) = text.lines().find(|l| l.starts_with(&line)) else {
                continue;
            };
            let Some((head, _)) = old.split_once(" = ") else {
                continue;
            };
            let new = match *name {
                "sites" | "colours" => format!("{head} = {}", list_text(v)),
                "sharpness" => format!(
                    "{head} = {}{}",
                    ledger::gen::numeric::float(v[0]),
                    old.find(" [")
                        .map_or(String::new(), |at| old[at..].to_owned())
                ),
                _ => continue,
            };
            text = text.replace(old, &new);
        }
        Ok(text)
    }
}

/// `v` as a list default of three-number items, `[(x, y, z), …]`.
pub fn list_text(v: &[f64]) -> String {
    let items: Vec<String> = v
        .chunks_exact(3)
        .map(|c| {
            let f = ledger::gen::numeric::float;
            format!("({}, {}, {})", f(c[0]), f(c[1]), f(c[2]))
        })
        .collect();
    format!("[{}]", items.join(", "))
}

// ── The words the node reads its kernel and space through ─────────────────────────────────────────────────────────

// The plan is unclear here; chose a folder of its own over `lib/`, and statement blocks over functions, because `lib/` is
// placed whole in every stain and a node holding only its own kernel is what keeps `exp` out of the nearest path.
const VMF_WGSL: &str = include_str!("../../shaders/wgsl/site_blend/vmf.blocks");
const BLEND_WGSL: &str = include_str!("../../shaders/wgsl/site_blend/blend.blocks");

/// The code of the section `name` of a library file: the lines after its `//// name` marker up to the next marker,
/// comments dropped.
fn section(file: &str, name: &str) -> Option<String> {
    let mut out = String::new();
    let mut inside = false;
    for line in file.lines() {
        if let Some(marker) = line.strip_prefix("//// ") {
            inside = marker.trim() == name;
        } else if inside && !line.trim_start().starts_with("//") {
            out.push_str(line);
            out.push('\n');
        }
    }
    (!out.is_empty()).then_some(out)
}

/// Whether `uniforms.<param>.<word>` is a word of the site-blend node.
pub fn knows(param: &str, word: &str) -> bool {
    matches!(
        (param, word),
        ("kernel", "weights") | ("space", "mean") | ("space", "mean_local")
    )
}

/// The parameters the word reads, as [`crate::colour::field_ramp::uses`]: `None` where it is not this node's.
pub fn uses(param: &str, word: &str) -> Option<&'static [&'static str]> {
    match (param, word) {
        ("kernel", "weights") => Some(&["kernel", "sharpness"]),
        ("space", "mean") | ("space", "mean_local") => Some(&["space"]),
        _ => None,
    }
}

/// The code of the word `uniforms.<param>.<word>`, where `value` gives each parameter's value; `None` where it is not
/// this node's. `uniforms.kernel.weights` is the block of the chosen kernel, a top-k's with its number of sites written
/// in; `uniforms.space.mean` the blend space's; `uniforms.space.mean_local` the same block over a local array of swatches,
/// `site_colours`, in place of the node's `colours` list.
pub fn word(
    value: &dyn Fn(&str) -> Option<Vec<f64>>,
    param: &str,
    word: &str,
) -> Option<Result<Option<String>, String>> {
    let chosen = |what: &str| -> Result<usize, String> {
        value(param)
            .and_then(|v| v.first().copied())
            .map(|at| at as usize)
            .ok_or_else(|| format!("the node declares no `{what}`"))
    };
    let block = |file: &str, name: &str| {
        section(file, name)
            .map(Some)
            .ok_or_else(|| format!("the node's files have no `{name}` section"))
    };
    match (param, word) {
        ("kernel", "weights") => Some(chosen("kernel").and_then(|at| {
            match at {
                0 => block(VMF_WGSL, "vmf"),
                at if at <= KEPT.len() => block(VMF_WGSL, "topk")
                    .map(|b| b.map(|t| t.replace("KEPT", &format!("{}u", KEPT[at - 1])))),
                at if at == KEPT.len() + 1 => block(VMF_WGSL, "nearest"),
                _ => Err(format!("`kernel` is one of {} choices", KEPT.len() + 2)),
            }
        })),
        ("space", "mean") | ("space", "mean_local") => Some(chosen("space").and_then(|at| {
            let name = SPACES
                .get(at)
                .ok_or_else(|| format!("`space` is one of {}", SPACES.join(", ")))?;
            let b = block(BLEND_WGSL, name)?;
            Ok(if word == "mean_local" {
                b.map(|t| t.replace("uniforms.colours.items[i].xyz", "site_colours[i]"))
            } else {
                b
            })
        })),
        _ => None,
    }
}
