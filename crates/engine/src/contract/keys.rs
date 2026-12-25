//! The keys a view is computed and drawn under, each a typed value.
//!
//! - [`SimKey`]: what a march is keyed on. A change to it marches again from `t = 0`.
//! - [`RenderKey`]: what the colour pass is keyed on. A change to it recolours the records held and dispatches no march.
//! - [`CacheIdentity`] and [`CompatSignature`]: a cached quad's key in its two parts, which picture the quad is a cell
//!   of and how its records were made. A lookup needs both equal ([`QuadKey::same_entry`]).
//!
//! The playhead, the hover, an in-plane pan or zoom, the lock, the slice frame, `tau` and the copy count `E` are in
//! none of them: the playhead's landing is an entry's own ([`QuadKey::landing`]), and a pan or a zoom keeps the anchor the
//! key is made from ([`in_plane`]).
//!
//! Nothing here is keyed on an initial condition: two charts that pass through one start each compute it. Don't look a
//! record up by its start: its descriptor and its place in the quad are its chart's.

use std::hash::{Hash, Hasher};
use std::mem::discriminant;
use std::sync::OnceLock;

use kernel::payload::PAYLOAD_SCHEMA_VERSION;
use ledger::constants::{DELTA_DEP, R_POLE};
use ledger::version::fnv1a64;

use super::canonical;
use super::fast_math::FastMath;
use super::render_state::{GraphError, Overlays, Palette, RenderState, TimeAxisSpec};
use super::sim_config::{
    Chart, ChartId, ChartTilt, Collision, Escape, Horizon, Integrator, KernelVariant, LinkChoice,
    Links, Plane, SimConfig, Window,
};
use super::sim_uniforms::SimUniforms;
use crate::deep::{morph, switchover};
use crate::quadtree::cache::{QuadKey, Source};
use crate::quadtree::{holds_window, QuadAddress, ViewMap};

/// The constants a build compiles in that change what a march stores, read from the constants register, and the
/// payload's schema: none is a field of the sim config, so the key carries their digest ([`Build`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BuildConstants {
    /// The payload schema's hash, which the ledger generates: any stored bit moved changes it.
    pub schema: u64,
    /// The loop parameters no config field sets, at the register's values (`N_max` among them), under the sim key's
    /// version.
    pub uniforms: SimUniforms,
    /// `η`, the regularised steppers' step factor.
    pub eta: f64,
    /// `r_pole`, the radius of the shape sphere's pole disc.
    pub r_pole: f64,
    /// `δ_dep`, the closure's departure threshold: it decides the departed bit, `closure_min` and `closure_step`.
    pub delta_dep: f64,
    /// Which starts come from a quad's patch and not their own decode: the level a patch is tried from, what its miss is
    /// multiplied by and the rounding it allows (`crate::deep::switchover`), and a morph's miss (`crate::deep::morph`).
    pub patch: [f64; 4],
}

impl BuildConstants {
    /// This build's.
    pub fn current() -> Self {
        Self {
            schema: PAYLOAD_SCHEMA_VERSION,
            uniforms: SimUniforms::default(),
            eta: kernel::regularisation::sync::eta::<f64>(),
            r_pole: R_POLE.number(),
            delta_dep: DELTA_DEP.number(),
            patch: [
                f64::from(switchover::SWITCH_LEVEL),
                switchover::BOUND,
                switchover::ROUNDING,
                morph::MISS,
            ],
        }
    }
}

/// The digest of a build's constants, with its schema kept whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Build {
    /// The payload schema's hash.
    pub schema: u64,
    /// The 64-bit FNV-1a of the other constants' bytes.
    pub constants: u64,
}

impl Build {
    /// The digest of `c`.
    pub fn of(c: &BuildConstants) -> Self {
        // Destructured, so a constant added is hashed or the build fails.
        let BuildConstants {
            schema,
            uniforms,
            eta,
            r_pole,
            delta_dep,
            patch,
        } = c;
        let mut bytes = uniforms.sim_key_bytes();
        for x in [eta, r_pole, delta_dep].into_iter().chain(patch) {
            bytes.extend(x.to_bits().to_be_bytes());
        }
        Self {
            schema: *schema,
            constants: fnv1a64(&bytes),
        }
    }

    /// This build's, hashed once: a frame makes hundreds of keys.
    pub fn current() -> Self {
        static CURRENT: OnceLock<Build> = OnceLock::new();
        *CURRENT.get_or_init(|| Build::of(&BuildConstants::current()))
    }
}

/// What a march is keyed on: the sim config with every field no march reads reset, and the build's constants.
#[derive(Clone, Debug, PartialEq)]
pub struct SimKey {
    /// [`SimConfig::keyed`], its window reset to the unit square where the chart's window is not part of what a quad is a
    /// cell of ([`holds_window`]), and its chart's tilt to none where it is of no angle.
    config: SimConfig,
    /// The build's constants.
    build: Build,
    /// [`hash_of`] the config: equal for equal keys, so a map of keys finds one without comparing it with the rest.
    hash: u64,
}

/// One multiply a word: a step is a bijection of the word, so two configs that differ in one number differ in hash. Don't
/// use the standard hasher: a frame makes thousands of keys, each of some sixty numbers, and it takes a millisecond.
struct Mix(u64);

impl Hasher for Mix {
    #[inline]
    fn write_u64(&mut self, x: u64) {
        self.0 = (self.0.rotate_left(29) ^ x).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }

    fn write(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.write_u64(u64::from_le_bytes(word));
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// A hash of every field of `config` a key keeps ([`SimConfig::keyed`]), the same for two configs that compare equal.
/// Every field is named, so one added to the config fails to compile here: left out, the maps that differ only in it
/// would share a hash and a lookup would compare them all.
fn hash_of(config: &SimConfig) -> u64 {
    // `-0.0 == 0.0`, and adding 0 makes them one pattern.
    fn put(h: &mut Mix, xs: &[f64]) {
        xs.iter().for_each(|x| (x + 0.0).to_bits().hash(h));
    }
    let SimConfig {
        chart:
            Chart {
                id,
                window: Window { centre, half },
                mapping,
                lz_star,
            },
        plane: Plane { z0, q1, q2 },
        slice: _,
        lock: _,
        links,
        integrator,
        kernel_variant,
        fast_math,
        horizon: Horizon { t, delta_sync },
        collision: Collision { r_coll },
        escape: Escape {
            rule,
            params,
            stop_on_escape,
        },
        quality: _,
    } = config;
    let h = &mut Mix(0);
    discriminant(id).hash(h);
    match id {
        ChartId::Latent => {}
        ChartId::InvariantLe {
            z_cfg,
            z_mass,
            k_max,
            gamma_k,
            tilt: _,
        } => [&z_cfg[..], z_mass, &[*k_max, *gamma_k]]
            .iter()
            .for_each(|xs| put(h, xs)),
        ChartId::MassSimplex {
            nu0,
            eps_m,
            tilt: _,
        } => put(h, &[*nu0, *eps_m]),
        ChartId::ThirdBody { masses } => put(h, masses),
        ChartId::SuvakovPlane { m3 } => put(h, &[*m3]),
        ChartId::BurrauThetaK {
            theta_range,
            k_max,
            gamma_k,
            tilt: _,
        } => [&theta_range[..], &[*k_max, *gamma_k]]
            .iter()
            .for_each(|xs| put(h, xs)),
        ChartId::BurrauThetaLz {
            theta_range,
            k,
            lz_fraction,
            held_k,
            tilt: _,
        } => [&theta_range[..], &[*k, *lz_fraction], held_k]
            .iter()
            .for_each(|xs| put(h, xs)),
        ChartId::BurrauThetaDeltaM {
            theta_range,
            m_target,
            tilt: _,
        } => [&theta_range[..], m_target]
            .iter()
            .for_each(|xs| put(h, xs)),
        ChartId::ShapeSphere {
            z_mass,
            z_mom,
            tilt: _,
        } => [&z_mass[..], z_mom].iter().for_each(|xs| put(h, xs)),
    }
    if let Some(ChartTilt {
        tau1,
        tau2,
        map,
        x,
        y,
        pivot,
    }) = id.tilt()
    {
        put(h, &[*tau1, *tau2, pivot[0], pivot[1]]);
        (discriminant(map), x, y).hash(h);
    }
    for xs in [&centre[..], half, z0, q1, q2, &[*t, *delta_sync, *r_coll]] {
        put(h, xs);
    }
    put(h, lz_star.as_slice());
    for (_, LinkChoice { id, params }) in links.blocks() {
        id.hash(h);
        params.iter().for_each(|(name, x)| {
            name.hash(h);
            put(h, &[*x]);
        });
    }
    params.iter().for_each(|(name, x)| {
        name.hash(h);
        put(h, &[*x]);
    });
    (
        mapping.map(|m| discriminant(&m)),
        integrator,
        stop_on_escape,
    )
        .hash(h);
    (
        discriminant(kernel_variant),
        discriminant(fast_math),
        discriminant(rule),
    )
        .hash(h);
    h.finish()
}

impl SimKey {
    /// The key of `sim` in this build.
    pub fn of(sim: &SimConfig) -> Self {
        Self::in_build(sim, Build::current())
    }

    /// The key of `sim` in the build `build`.
    pub fn in_build(sim: &SimConfig, build: Build) -> Self {
        let mut config = sim.keyed();
        if !holds_window(&sim.chart.id) {
            config.chart.window = Window::SQUARE;
        }
        // A tilt of no angle decodes as the chart untilted, whatever its targets and pivot: one picture, so one key.
        if config.chart.id.tilt().is_some_and(ChartTilt::untilted) {
            config.chart.id = config.chart.id.with_tilt(None).unwrap_or(config.chart.id);
        }
        Self {
            hash: hash_of(&config),
            config,
            build,
        }
    }

    /// A key of `config` as it stands, nothing reset: a control's.
    #[cfg(any(test, feature = "controls"))]
    pub fn raw(config: SimConfig) -> Self {
        Self {
            hash: hash_of(&config),
            config,
            build: Build::current(),
        }
    }

    /// The config a march under this key reads.
    pub fn config(&self) -> &SimConfig {
        &self.config
    }

    /// The key's hash in this process: equal for equal keys, and two that differ may share it.
    pub(crate) fn hash(&self) -> u64 {
        self.hash
    }

    /// The build's constants.
    pub fn build(&self) -> Build {
        self.build
    }

    /// The key as one number: the 64-bit FNV-1a of the config's canonical text and the build's digest. For a record or
    /// a log; a cache compares the keys themselves, so no two that differ ever share an entry.
    pub fn digest(&self) -> Result<u64, canonical::Error> {
        let mut bytes = canonical::to_string(&self.config)?.into_bytes();
        bytes.extend(self.build.schema.to_be_bytes());
        bytes.extend(self.build.constants.to_be_bytes());
        Ok(fnv1a64(&bytes))
    }
}

/// Where `view` is on the picture keyed on `on`: the pan and zoom of it, or `None` where the view is of another chart or
/// another plane, whatever else of the two keys differs. A picture is drawn only where it has a place: a tilt, a slice
/// or a chart switch leaves none, and drawing the old picture there would show starts the view does not have.
pub fn placed(on: &SimConfig, view: &SimConfig) -> Option<ViewMap> {
    let chart = |sim| SimKey::of(sim).config.chart;
    if chart(on) != chart(view) {
        return None;
    }
    // The same plane is in place even where it spans nothing, as a curved chart's unread plane may.
    match on.plane == view.plane {
        true => Some(ViewMap::identity()),
        false => ViewMap::between(&on.plane, &view.plane),
    }
}

/// `view` with its quads addressed on `plane`.
fn on_plane(plane: &Plane, view: &SimConfig) -> SimConfig {
    SimConfig {
        plane: plane.clone(),
        ..view.clone()
    }
}

/// Whether `view` is `anchor` panned and zoomed in its own plane, every other keyed field equal: the quads computed
/// under `anchor` are then the view's too, and the key stays the anchor's. A tilt, a rotation or a slice moved off the
/// plane is not.
///
/// A quad is keyed on its anchor's plane, frame included, because its address is relative to that frame: two anchors on
/// one plane do not share quads, so [`anchor`] keeps a view on the frame it has.
pub fn in_plane(anchor: &SimConfig, view: &SimConfig) -> bool {
    SimKey::of(&on_plane(&anchor.plane, view)) == SimKey::of(anchor)
        && placed(anchor, view).is_some()
}

/// The anchor of `view`'s quads: `view` with the plane its quads are addressed on. That is the plane of `current`, the
/// anchor held, where the view is a pan and a zoom of it, whatever else changed; else the last such plane among `held`,
/// the configs of the quads held, least recent first; else the view's own. So a tilt, a slice or a horizon left and come
/// back to finds the quads it left, wherever the view had been panned to.
///
/// Don't anchor on the view whenever a keyed field changes: its frame is then where the pan had come to, whose quads lie
/// across the ones held and share none.
///
/// Only the same kind of chart is on a held plane. Another kind reads the plane otherwise, so a chart opened from a
/// panned view would open panned.
pub fn anchor<'a>(
    current: Option<&SimConfig>,
    held: impl IntoIterator<Item = &'a SimConfig, IntoIter: DoubleEndedIterator>,
    view: &SimConfig,
) -> SimConfig {
    let kind = |sim: &SimConfig| std::mem::discriminant(&sim.chart.id);
    let holds = |on: &&SimConfig| {
        kind(on) == kind(view)
            && (on.plane == view.plane || ViewMap::between(&on.plane, &view.plane).is_some())
    };
    let on = current
        .filter(holds)
        .or_else(|| held.into_iter().rev().find(holds));
    on_plane(on.map_or(&view.plane, |on| &on.plane), view)
}

/// What the colour pass is keyed on. The playhead and the hover are not in it: each is a value the pass reads every
/// frame.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderKey {
    /// The stain graph's live nodes, wires, params and ramps ([`crate::stain::Canonical::render_key`]).
    pub graph: u64,
    /// The overlay set.
    pub overlays: Overlays,
    /// The palette and compaction params.
    pub palette: Palette,
    /// Whether pixels that are not a system are drawn in the debug styles.
    pub debug_view: bool,
    /// The time axis, where the chart has one.
    pub time_axis: Option<TimeAxisSpec>,
}

impl RenderKey {
    /// The key of `render`; an error where its stain graph has no canonical form.
    pub fn of(render: &RenderState) -> Result<Self, GraphError> {
        // Destructured, so a field added is keyed here or left out by name.
        let RenderState {
            stain_graph,
            overlays,
            palette,
            playhead: _,
            hover: _,
            debug_view,
            time_axis,
        } = render;
        Ok(Self {
            graph: stain_graph.canonical()?.render_key(),
            overlays: overlays.clone(),
            palette: palette.clone(),
            debug_view: *debug_view,
            time_axis: time_axis.clone(),
        })
    }
}

/// Which picture a cached quad is a cell of: the chart with its params, the slice plane and the quad's address. The same
/// address under two charts or two planes is two quads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CacheIdentity<'a> {
    /// The chart's id and params, its window and mappings among them.
    pub chart: &'a Chart,
    /// The slice plane: the anchor's.
    pub plane: &'a Plane,
    /// The quad.
    pub address: QuadAddress,
}

/// How a cached quad's records were made: a quad whose signature differs is another computation of the same place, and is
/// never served for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompatSignature<'a> {
    /// The texels across and up.
    pub n: usize,
    /// Which supersampling copy. How many there are, `E`, is not here: more copies leave the ones held as they are.
    pub copy: u32,
    /// What computed it: the device, its driver and its module.
    pub source: &'a Source,
    /// Each block's link id and parameter values.
    pub links: &'a Links,
    /// The regularisation and the stepper.
    pub integrator: Integrator,
    /// The kernel variant.
    pub kernel_variant: KernelVariant,
    /// The compute math mode.
    pub fast_math: FastMath,
    /// `T` and `Δ_sync`.
    pub horizon: &'a Horizon,
    /// The collision group.
    pub collision: &'a Collision,
    /// The escape rule and the stop option.
    pub escape: &'a Escape,
    /// The payload schema and the build's constants, the decode's version among them.
    pub build: Build,
}

impl QuadKey {
    /// The key's two parts.
    pub fn parts(&self) -> (CacheIdentity<'_>, CompatSignature<'_>) {
        // Destructured, so a field added to either goes to one of the parts or is left out by name. The three left out of
        // the config are at their reset values in every key.
        let QuadKey {
            sim:
                SimKey {
                    config,
                    build,
                    hash: _,
                },
            address,
            n,
            source,
            copy,
            landing: _,
            checkered: _,
        } = self;
        let SimConfig {
            chart,
            plane,
            slice: _,
            lock: _,
            links,
            integrator,
            kernel_variant,
            fast_math,
            horizon,
            collision,
            escape,
            quality: _,
        } = config;
        (
            CacheIdentity {
                chart,
                plane,
                address: *address,
            },
            CompatSignature {
                n: *n,
                copy: *copy,
                source,
                links,
                integrator: *integrator,
                kernel_variant: *kernel_variant,
                fast_math: *fast_math,
                horizon,
                collision,
                escape,
                build: *build,
            },
        )
    }

    /// Which picture the quad is a cell of.
    pub fn identity(&self) -> CacheIdentity<'_> {
        self.parts().0
    }

    /// How the quad's records were made.
    pub fn signature(&self) -> CompatSignature<'_> {
        self.parts().1
    }
}
