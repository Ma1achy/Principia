//! The golden harness's structural scenes (`m1-structural`, and the structural views' cases in `debug-views`; RQ-229,
//! RQ-237; TASK-M1-13): a structural synthetic set (`engine::synthetic::Synthetic::structural`), its context uniforms,
//! and a stain graph from the structural presets (`engine::structural`): a `ctx.quad` debug view, or the flat mid-grey,
//! with the post occupants after it. `golden_harness` renders one as it renders a `golden_scene` scene, through the
//! render harness (`render::bind::preset_module` and `upload`), and [`StructuralScene::expected`] is its CPU twin, from
//! the set's CPU `RenderQuad` words through `render::structural`, the occupants' CPU mirror.
//!
//! **The scenes.**
//! - The views, `s_depth`, `s_state`, `s_coherence`, `s_impurity`, `s_spread`, `s_suspect`, `s_priority`, `s_cache_age`
//!   and `s_ancestor_gap`: each over the structural set at depths 3 and 20, quad by quad, 5 × 2 quads of 2 × 2 tiles of
//!   8 px; a scalar view's `u_range` the measured range of its value over the quads. `s_spread` at E = 0 draws the hatch
//!   everywhere (`has_ensemble()` false); `s_spread_ensemble`, at E = 1, the ramp.
//! - `fallback_tint`, `pending_hatch`: the quad-state view with the fallback tint (`ancestor_gap > 0`) or the pending
//!   hatch (`quad_state == 1`) after it.
//!
//! The boundary lines of quads and tiles are not scenes: they are lines of the line engine's overlay pass.

use engine::stain::{GraphError, Occupant, StainGraph};
use engine::structural;
use engine::synthetic::Synthetic;
use render::assemble::Stain;
use render::bind::Context;
use render::present::Rgb;
use render::raster::Grid;
use render::structural::{self as mirror, QuadMeta};

use crate::golden_scene::render_stain;

/// The scenes, by name.
pub const NAMES: [&str; 12] = [
    "s_depth",
    "s_state",
    "s_coherence",
    "s_impurity",
    "s_spread",
    "s_spread_ensemble",
    "s_suspect",
    "s_priority",
    "s_cache_age",
    "s_ancestor_gap",
    "fallback_tint",
    "pending_hatch",
];

/// A post a scene appends, in order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Post {
    /// The fallback tint, `fallback_tint`.
    Tint,
    /// The pending hatch, `pending_hatch`.
    Pending,
}

/// One structural scene.
#[derive(Debug)]
pub struct StructuralScene {
    pub name: &'static str,
    pub set: Synthetic,
    pub context: Context,
    /// The structural view in the colour slot.
    pub view: &'static str,
    pub posts: Vec<Post>,
}

/// The context every scene reads with: `golden_scene`'s, its valid sample count every tile's.
fn context(grid: Grid) -> Context {
    Context {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        z: [0.0; 8],
        grid,
        chart_id: 0,
        time: 0.0,
        ensemble_spread: 0.0,
        out_of_chart: false,
        valid_sample_count: grid.n * grid.n,
        delta_sync: 0.125,
    }
}

/// `name`'s scene, or why not.
pub fn scene(name: &str) -> Result<StructuralScene, String> {
    let name: &'static str = NAMES.iter().find(|n| **n == name).ok_or_else(|| {
        format!(
            "no structural scene `{name}`; the scenes are {}",
            NAMES.join(", ")
        )
    })?;
    let views = |e: u32| Grid::new([5, 2], 2, e, 8);
    let (grid, view, posts) = match name {
        "s_spread_ensemble" => (views(1)?, "s_spread", vec![]),
        "fallback_tint" => (views(0)?, "s_state", vec![Post::Tint]),
        "pending_hatch" => (views(0)?, "s_state", vec![Post::Pending]),
        view => (views(0)?, view, vec![]),
    };
    Ok(StructuralScene {
        name,
        set: Synthetic::structural(grid, &[3, 20])?,
        context: context(grid),
        view,
        posts,
    })
}

impl StructuralScene {
    /// The target's size.
    pub fn size(&self) -> (u32, u32) {
        self.context.grid.target()
    }

    /// Quad `q`'s `RenderQuad`, from the set's CPU words.
    pub fn quad(&self, q: u32) -> QuadMeta {
        QuadMeta::from_words(&self.set.quad_words(q))
    }

    /// The view's `u_range`: the least and greatest of its value over the scene's quads, `None` for the categorical
    /// `s_state`.
    pub fn u_range(&self) -> Option<[f64; 2]> {
        let id = self.view;
        let values: Vec<f64> = (0..self.context.grid.quad_count())
            .filter_map(|q| mirror::scalar(id, &self.quad(q)).map(|(v, ..)| v))
            .collect();
        let lo = values.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (!values.is_empty()).then_some([lo, hi])
    }

    /// The scene's stain graph: the view's preset ([`structural::view`]) with its `u_range` set, then each post.
    pub fn graph(&self) -> Result<StainGraph, GraphError> {
        let mut g = structural::view(self.view)?;
        if let (Some(range), Some(node)) = (self.u_range(), structural::colour_node(&g)) {
            g.set_param(node, "u_range", range.to_vec())?;
        }
        for post in &self.posts {
            let occupant = |id: &str| Occupant::Named(id.to_owned());
            match post {
                Post::Tint => {
                    structural::overlay(&mut g, occupant("fallback_tint"))?;
                }
                Post::Pending => {
                    structural::overlay(&mut g, occupant("pending_hatch"))?;
                }
            }
        }
        Ok(g)
    }

    /// The stain the graph lowers to.
    pub fn stain(&self) -> Result<Stain, String> {
        self.graph()
            .and_then(|g| g.lower())
            .map_err(|e| e.to_string())
    }

    /// Renders the scene through the render harness ([`render_stain`]), each node's uniforms its params in the graph's
    /// canonical form, into an `Rgba32Float` target, and returns the pixels' RGBA, rows from the top.
    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<[f32; 4]>, String> {
        let canonical = self
            .graph()
            .and_then(|g| g.canonical())
            .map_err(|e| e.to_string())?;
        render_stain(
            device,
            queue,
            canonical.stain(),
            &self.set,
            &self.context,
            &|node, name| canonical.nodes.get(node)?.params.get(name).cloned(),
        )
    }

    /// The render's CPU twin: the pixels' linear RGB, rows from the top, from the set's CPU `RenderQuad` words and the
    /// raster's cell coordinates, through the occupants' mirror (`render::structural`).
    pub fn expected(&self) -> Result<Vec<Rgb>, String> {
        let (w, h) = self.size();
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| self.pixel(x, y))
            .collect()
    }

    /// The twin of the target's pixel `(x, y)`, `y` from the top.
    pub fn pixel(&self, x: u32, y: u32) -> Result<Rgb, String> {
        let grid = self.context.grid;
        let cell = grid.cell(x, y);
        let q = self.quad(cell.quad);
        let frag = [f64::from(x) + 0.5, f64::from(y) + 0.5];
        let id = self.view;
        let mut rgb = mirror::view(
            id,
            &q,
            frag,
            grid.e >= 1,
            mirror::range_auto(id),
            self.u_range().unwrap_or([0.0, 1.0]),
        )
        .ok_or_else(|| format!("`{id}` is no structural view"))?;
        for post in &self.posts {
            rgb = match post {
                Post::Tint => mirror::fallback_tint(rgb, q.ancestor_gap),
                Post::Pending => mirror::pending_hatch(rgb, q.state, frag),
            };
        }
        Ok(rgb)
    }
}
