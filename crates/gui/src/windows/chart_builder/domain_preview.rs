//! The Domain preview: the chart's admissible region in its own coordinates, `[−½, 1½]²`, the forbidden region
//! hatched, the view as a dashed rectangle, the boundary's constraints and "forbidden in view: N%". Every number comes
//! from the chart's own `validate(u, v)` (`engine::chart_preview`), on a grid cached until the draft changes.

use eframe::egui::{self, pos2, vec2, Color32, Rect, Shape, Stroke, Ui};
use engine::chart_preview::{self, Built, Constraint, Count, Draft, Square};
use engine::contract::sim_config::Window;

/// The cells across the hatch grid.
pub const HATCH_CELLS: usize = 48;
/// The side of the grid the forbidden share is counted on.
pub const SHARE_GRID: usize = 64;
/// The forbidden region's hatch colour.
pub const FORBIDDEN: Color32 = Color32::from_rgb(150, 60, 70);

/// The chart's region the preview draws: `[−½, 1½]²`, the square and a half-width of context on each side.
pub const EXTENT: Window = Window {
    centre: [0.5, 0.5],
    half: [1.0, 1.0],
};

/// The grid the preview draws, cached.
pub struct Preview {
    key: Option<(Draft, bool)>,
    /// What the validator says of the pair: its labels, or the refusal.
    pub why: Result<Vec<String>, chart_preview::Refused>,
    /// The chart, or why the draft is not one.
    pub built: Result<Built, String>,
    /// Each cell of the hatch grid, row by row from the bottom: the constraint it fails.
    pub hatch: Vec<Option<Constraint>>,
    /// The cells of the view the chart forbids.
    pub view: Count,
    /// The constraints the failing cells name, the boundary's formula.
    pub constraints: Vec<Constraint>,
    /// The cells of `[0,1]²` the chart does not take.
    pub square: Square,
    /// Whether a failure inside `[0,1]²` is a decoder bug to warn of: every physical-quantity axis warped.
    pub warns: bool,
}

impl Default for Preview {
    fn default() -> Self {
        Self {
            key: None,
            why: Ok(Vec::new()),
            built: Err(String::new()),
            hatch: Vec::new(),
            view: Count {
                forbidden: 0,
                total: 0,
            },
            constraints: Vec::new(),
            square: Square {
                failing: 0,
                first: None,
            },
            warns: false,
        }
    }
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preview")
            .field("view", &self.view)
            .field("constraints", &self.constraints)
            .finish_non_exhaustive()
    }
}

impl Preview {
    /// The preview of `draft`, as cached where the draft is the same as last time.
    pub fn of(draft: &Draft, around: bool) -> Self {
        let mut preview = Self::default();
        preview.update(draft, around);
        preview
    }

    /// Recomputes where the draft or the neighbourhood changed.
    pub fn update(&mut self, draft: &Draft, around: bool) {
        if self
            .key
            .as_ref()
            .is_some_and(|(d, a)| d.same(draft) && *a == around)
        {
            return;
        }
        self.refresh(draft, around, &|_, _| false);
    }

    /// Recomputes with `forced` failing the chart's points where it says so: the test hook that puts a failure inside
    /// `[0,1]²` where a warped chart has none.
    pub fn update_forcing(
        &mut self,
        draft: &Draft,
        around: bool,
        forced: &dyn Fn(f64, f64) -> bool,
    ) {
        self.refresh(draft, around, forced);
    }

    fn refresh(&mut self, draft: &Draft, around: bool, forced: &dyn Fn(f64, f64) -> bool) {
        self.key = Some((draft.clone(), around));
        self.built = chart_preview::build(draft, around);
        self.why = chart_preview::explain(draft);
        let Ok(chart) = &self.built else {
            *self = Self {
                key: self.key.take(),
                built: std::mem::replace(&mut self.built, Err(String::new())),
                why: std::mem::replace(&mut self.why, Ok(Vec::new())),
                ..Self::default()
            };
            return;
        };
        self.hatch =
            chart_preview::forbidden_grid(&EXTENT, [HATCH_CELLS; 2], |u, v| chart.validate(u, v));
        let view = chart_preview::forbidden_grid(&chart.window(), [SHARE_GRID; 2], |u, v| {
            chart.validate(u, v)
        });
        self.view = chart_preview::count(&view);
        self.constraints = chart_preview::failed_constraints(&self.hatch);
        self.square = chart_preview::square_failures(chart, SHARE_GRID, forced);
        self.warns = chart_preview::warns_in_square(draft);
    }

    /// The console's decoder-bug warning for the chart named `name`, where the chart fails inside `[0,1]²` and the
    /// failure is a bug: the text the canvas's own warning has. A chart with a linear
    /// physical-quantity axis has infeasible pixels there by design and gives none.
    pub fn warning(&self, name: &str) -> Option<String> {
        let ([x, y], [s, t]) = self.square.first.filter(|_| self.warns)?;
        let (s, t) = (s as f32, t as f32);
        Some(format!(
            "decoder bug: chart {name} fails validity inside [0,1]² at pixel ({x}, {y}), (s, t) = ({s:.4}, {t:.4}); {} \
             pixels in this view",
            self.square.failing
        ))
    }

    /// The boundary as the formulas the failing cells name, `None` where nothing fails.
    pub fn boundary(&self) -> Option<String> {
        let words: Vec<&str> = self
            .constraints
            .iter()
            .map(|c| chart_preview::describe(*c))
            .collect();
        (!words.is_empty()).then(|| words.join(" · "))
    }

    /// "Forbidden in view", in percent.
    pub fn percent(&self) -> f64 {
        100.0 * self.view.fraction()
    }
}

/// Where chart point `(s, t)` falls on the preview `rect`: `[−½, 1½]²` across it, `t` up.
pub fn on_preview(rect: Rect, s: f64, t: f64) -> egui::Pos2 {
    pos2(
        rect.min.x + rect.width() * ((s + 0.5) / 2.0) as f32,
        rect.max.y - rect.height() * ((t + 0.5) / 2.0) as f32,
    )
}

/// The hatch: the centres `(s, t)` of the failing cells of `grid`, every third diagonal.
pub fn hatched(grid: &[Option<Constraint>]) -> Vec<[f64; 2]> {
    let n = HATCH_CELLS;
    if grid.len() != n * n {
        return Vec::new();
    }
    (0..n * n)
        .filter(|k| grid[*k].is_some() && (k % n + k / n).is_multiple_of(3))
        .map(|k| {
            let centre = |c: usize| -0.5 + 2.0 * (c as f64 + 0.5) / n as f64;
            [centre(k % n), centre(k / n)]
        })
        .collect()
}

/// The boundary: each edge a passing cell shares with a failing one, as chart-point pairs.
pub fn boundary_edges(grid: &[Option<Constraint>]) -> Vec<[[f64; 2]; 2]> {
    let n = HATCH_CELLS;
    if grid.len() != n * n {
        return Vec::new();
    }
    let edge = |c: f64| -0.5 + 2.0 * c / n as f64;
    let mut edges = Vec::new();
    for k in 0..n * n {
        let (i, j) = (k % n, k / n);
        if grid[k].is_some() {
            continue;
        }
        let fails = |di: i64, dj: i64| {
            let (x, y) = (i as i64 + di, j as i64 + dj);
            (0..n as i64).contains(&x)
                && (0..n as i64).contains(&y)
                && grid[y as usize * n + x as usize].is_some()
        };
        let (x0, x1, y0, y1) = (
            edge(i as f64),
            edge(i as f64 + 1.0),
            edge(j as f64),
            edge(j as f64 + 1.0),
        );
        if fails(-1, 0) {
            edges.push([[x0, y0], [x0, y1]]);
        }
        if fails(1, 0) {
            edges.push([[x1, y0], [x1, y1]]);
        }
        if fails(0, -1) {
            edges.push([[x0, y0], [x1, y0]]);
        }
        if fails(0, 1) {
            edges.push([[x0, y1], [x1, y1]]);
        }
    }
    edges
}

/// The domain preview in the square `rect`: the forbidden region hatched, its boundary stroked, the view dashed.
pub fn show(ui: &Ui, rect: Rect, preview: &Preview) {
    let painter = ui.painter_at(rect);
    let visuals = ui.visuals();
    painter.rect_filled(rect, 0.0, visuals.extreme_bg_color);
    let half = rect.width() / HATCH_CELLS as f32 / 2.0;
    for [s, t] in hatched(&preview.hatch) {
        let at = on_preview(rect, s, t);
        painter.line_segment(
            [at + vec2(-half, half), at + vec2(half, -half)],
            Stroke::new(1.0, FORBIDDEN),
        );
    }
    let edge = Stroke::new(1.5, visuals.hyperlink_color);
    for [a, b] in boundary_edges(&preview.hatch) {
        painter.add(Shape::line_segment(
            [on_preview(rect, a[0], a[1]), on_preview(rect, b[0], b[1])],
            edge,
        ));
    }
    let Ok(chart) = &preview.built else { return };
    let w = chart.window();
    let corner = |sx: f64, sy: f64| {
        let [u, v] = w.at(sx, sy);
        on_preview(rect, u, v)
    };
    let view = Rect::from_two_pos(corner(0.0, 0.0), corner(1.0, 1.0));
    let dash = Stroke::new(1.0, visuals.text_color());
    for (a, b) in [
        (view.left_top(), view.right_top()),
        (view.right_top(), view.right_bottom()),
        (view.right_bottom(), view.left_bottom()),
        (view.left_bottom(), view.left_top()),
    ] {
        painter.extend(Shape::dashed_line(&[a, b], dash, 4.0, 3.0));
    }
}
