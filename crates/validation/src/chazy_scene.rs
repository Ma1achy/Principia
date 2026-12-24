//! The Chazy energy stains' scenes (the `chazy-energy` suite; drill-down §10.5): one physical state per populated cell
//! of the structure × energy table, each a stored record the kernel's classifier reads, drawn through a preset of the
//! library, and their CPU twin. Every state is a start (`R_0 = 1`, the descriptor's `ρ` part alone), one sample a square.

use engine::contract::stain::graph::StainGraph;
use engine::contract::stain::preset;
use engine::field::{chazy as fields, Record};
use engine::synthetic::{row, Synthetic};
use kernel::chazy::{Final, Structure};
use kernel::payload::{
    set_I_max, set_state, STATE_BOUNDED, STATE_COLLISION, STATE_DECODE_FAILED, STATE_SIM_FAILED,
};
use ledger::display;
use render::bind::Context;
use render::chazy_lane::Chazy;
use render::colour::chazy::{self, FINAL, STRUCTURE_SHOWN};
use render::colour::combine::{replace_l, LRange};
use render::colour::palette;
use render::present::{self, Rgb};
use render::presets::file::Section;
use render::raster::Grid;

use crate::chazy::{
    binary_plus_escaper, equilateral, equilateral_state, ma_hierarchy, transient_overlap, State,
    THIRDS,
};
use crate::golden_scene::{render_stain, BACKGROUND};

/// The scenes, by name: the preset each draws.
pub const NAMES: [&str; 2] = ["chazy_final_energy", "chazy_structure_energy"];

/// The graph of the production preset `name`.
pub fn graph(name: &str) -> Result<StainGraph, String> {
    preset::graph(Section::Production, name).map_err(|e| e.to_string())
}

/// A sample's side in pixels.
const SAMPLE_PX: u32 = 8;

/// Where a cell's lightness lies against the parabolic middle, `b = ½`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// Bound: `q` below the parabolic band.
    Dark,
    /// Parabolic: `q` within `ε` of 1.
    Mid,
    /// Hyperbolic: `q` above the parabolic band.
    Light,
    /// No energy to show: the class colour as it is.
    Own,
}

/// A sample of the scene: a state and the cell it populates.
#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub name: &'static str,
    pub state: State,
    /// The stored `state` code.
    pub ended: u32,
    /// The stored level of `I_max`.
    pub i_max: u32,
    /// The class `chazy_final` gives it.
    pub class: Final,
    /// The row `chazy_structure` gives it.
    pub row: Structure,
    pub band: Band,
}

/// Every velocity turned round: the same energies, every radial velocity's sign flipped.
fn reversed(s: State) -> State {
    State {
        v: s.v.map(|v| v.map(|c| -c)),
        ..s
    }
}

/// Three far bodies of equal mass flying apart, bodies 0 and 1 parabolic to each other, `K/U = 1`, body 2 leaving both
/// fast. Not P: three parabolic pairs have `E < 0` at equal masses, and a dispersal needs `E ≥ 0`.
fn half_parabolic() -> State {
    let u = equilateral();
    let r = [u[1], u[2], u[0]].map(|q| q.map(|x| 10.0 * x));
    // ½·(1/6)·(2w)² = (1/9)/(10√3).
    let w = (1.0 / (30.0 * 3f64.sqrt())).sqrt();
    State::com(THIRDS, r, [[0.0, w], [0.0, -w], [1.0, 0.0]])
}

/// The cells: every populated cell of the table, the two overlap states whose row and gate part, then the samples with
/// no energy.
pub fn cells() -> Vec<Cell> {
    let cell = |name, state, class, row, band| Cell {
        name,
        state,
        ended: STATE_BOUNDED,
        i_max: 0,
        class,
        row,
        band,
    };
    let rest = equilateral_state(1.0, 0.0);
    let ended = |name, code, class| Cell {
        ended: code,
        ..cell(name, rest, class, Structure::Interacting, Band::Own)
    };
    vec![
        cell(
            "H",
            equilateral_state(10.0, 0.5),
            Final::H,
            Structure::Dispersal,
            Band::Light,
        ),
        cell(
            "HP",
            half_parabolic(),
            Final::Hp,
            Structure::Dispersal,
            Band::Mid,
        ),
        cell(
            "HE",
            binary_plus_escaper(1.0, 0.0, 50.0, 2.0),
            Final::He,
            Structure::Hierarchy,
            Band::Light,
        ),
        cell(
            "PE",
            binary_plus_escaper(1.0, 0.0, 50.0, 1.0),
            Final::Pe,
            Structure::Hierarchy,
            Band::Mid,
        ),
        cell(
            "excursion",
            binary_plus_escaper(1.0, 0.0, 10.0, 0.45),
            Final::B,
            Structure::Hierarchy,
            Band::Dark,
        ),
        cell(
            "B-stable",
            ma_hierarchy(0.1),
            Final::B,
            Structure::Hierarchy,
            Band::Dark,
        ),
        cell(
            "transient",
            equilateral_state(1.0, 1.0),
            Final::B,
            Structure::Interacting,
            Band::Light,
        ),
        // Its outer body is far out, receding and bound to its pair: the row and the energy are the whole system's.
        cell(
            "transient, one body far out",
            transient_overlap(),
            Final::B,
            Structure::Interacting,
            Band::Light,
        ),
        cell(
            "B-so-far at rest",
            rest,
            Final::B,
            Structure::Interacting,
            Band::Dark,
        ),
        // Its outer body arrives faster than escape speed while the whole is bound by its tight pair.
        cell(
            "B-so-far, one body arriving",
            reversed(binary_plus_escaper(1.0, 0.0, 10.0, 1.5)),
            Final::B,
            Structure::Interacting,
            Band::Dark,
        ),
        Cell {
            i_max: 20,
            ..cell(
                "OS-candidate",
                equilateral_state(1.0, 0.3),
                Final::Os,
                Structure::Oscillatory,
                Band::Dark,
            )
        },
        ended("collision", STATE_COLLISION, Final::Collision),
        ended("sim_failed", STATE_SIM_FAILED, Final::B),
        ended("decode_failed", STATE_DECODE_FAILED, Final::B),
    ]
}

/// The payload of `cells`, a sample each.
pub fn payload(cells: &[Cell]) -> Result<Synthetic, String> {
    let n = u32::try_from(cells.len()).map_err(|e| e.to_string())?;
    let g = row(n)?;
    let mut set = Synthetic::flat(Grid::new(g.quads, g.n, g.e, SAMPLE_PX)?, 0);
    for (i, c) in (0..n).zip(cells) {
        let narrow = |v: [[f64; 2]; 3]| v.map(|b| b.map(|x| x as f32));
        set.sample(i)
            .r(narrow(c.state.r))
            .p(narrow(c.state.p()))
            .E_0(c.state.energy() as f32)
            .packed_a(set_I_max(set_state(0, c.ended), c.i_max));
        let ic = set.ic(i);
        [ic.m0, ic.m1, ic.m2] = c.state.m.map(|m| m as f32);
        ic.rho_mag = 1.0;
        ic.lambda_mag = 0.0;
    }
    Ok(set)
}

/// A scene: a preset of the library over [`cells`].
pub struct Scene {
    pub graph: StainGraph,
    pub cells: Vec<Cell>,
    pub set: Synthetic,
    context: Context,
}

/// The scene drawing `graph` over `cells`.
pub fn of(graph: StainGraph, cells: Vec<Cell>) -> Result<Scene, String> {
    let set = payload(&cells)?;
    let grid = set.grid();
    Ok(Scene {
        graph,
        cells,
        set,
        context: Context {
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
        },
    })
}

/// `name`'s scene, or why not.
pub fn scene(name: &str) -> Result<Scene, String> {
    let id = NAMES
        .iter()
        .find(|n| **n == name)
        .ok_or_else(|| format!("no Chazy scene `{name}`"))?;
    of(
        preset::graph(Section::Production, id).map_err(|e| e.to_string())?,
        cells(),
    )
}

impl Scene {
    /// The target's size.
    pub fn size(&self) -> (u32, u32) {
        self.set.grid().target()
    }

    /// Sample `i`'s Chazy fields, the kernel's.
    pub fn fields(&mut self, i: usize) -> Chazy {
        let k = i as u32;
        fields::read(&Record {
            sim: *self.set.simstate(k),
            word: self.set.word(k),
            ic: *self.set.ic(k),
        })
    }

    /// The render's RGBA, linear, rows from the top.
    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<[f32; 4]>, String> {
        let canonical = self.graph.canonical().map_err(|e| e.to_string())?;
        render_stain(
            device,
            queue,
            canonical.stain(),
            &self.set,
            &self.context,
            &|node, name| canonical.nodes.get(node)?.params.get(name).cloned(),
        )
    }

    /// Each sample's colour as rendered, its square's first pixel.
    pub fn samples(&self, pixels: &[[f32; 4]]) -> Vec<Rgb> {
        (0..self.cells.len())
            .map(|i| {
                let [r, g, b, _] = pixels[i * SAMPLE_PX as usize];
                [r, g, b].map(f64::from)
            })
            .collect()
    }
}

/// The class colour of a sample with `fields` in the scene `name`, before any energy.
pub fn class_colour(name: &str, cell: &Cell, fields: Chazy) -> Rgb {
    let (field, input) = if name == NAMES[0] {
        (&FINAL, fields.final_motion)
    } else {
        (&STRUCTURE_SHOWN, fields.structure)
    };
    let state = display::State::from_code(cell.ended).unwrap_or(display::State::Reserved7);
    chazy::shipped(field).draw(
        0,
        chazy::Sample {
            state,
            input: f64::from(input),
            forbidden: false,
            measured: true,
            frag_xy: [0.5, 0.5],
        },
        palette::ALL,
        present::srgb8(BACKGROUND),
    )
}

/// The CPU twin of `name`'s render, a colour a sample, linear: the class colour with its lightness `0.3 + 0.6·q/(1 + q)`
/// where the sample has an energy.
pub fn expected(name: &str) -> Result<Vec<Rgb>, String> {
    let mut s = scene(name)?;
    let range = LRange {
        l_min: 0.3,
        l_max: 0.9,
    };
    Ok(cells()
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let f = s.fields(i);
            let colour = class_colour(name, c, f);
            let state = display::State::from_code(c.ended).unwrap_or(display::State::Reserved7);
            if chazy::has_energy(state, f.q, false) {
                replace_l(range, colour, f64::from(chazy::energy(f.q)))
            } else {
                colour
            }
        })
        .collect())
}
