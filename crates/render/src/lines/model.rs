//! The line system's data (principia_lines.md §3). Every length is in base px; there is no units field. A line names a
//! style in the [`Library`] and overrides single fields in its [`LineRef`] without forking the style, so editing the
//! style reaches every line that names it.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// An 8-bit sRGB colour.
pub type Srgb8 = [u8; 3];

/// How a stroke ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cap {
    Butt,
    Round,
    Square,
}

/// How two segments of a stroke meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Join {
    Miter,
    Round,
    Bevel,
}

/// The stroke's own look.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    pub colour: Srgb8,
    pub width: f64,
    pub opacity: f64,
    pub cap: Cap,
    pub join: Join,
}

/// The dash pattern. Lengths are base px along the line and do not scale with the width, so a wider outline stays
/// aligned with its stroke.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Dash {
    Solid,
    Dashed,
    /// Round caps on a zero-length dash.
    Dotted,
    DashDot,
    /// `[on, off, on, off, …]`; an odd list is repeated to make it even.
    Pattern(Vec<f64>),
}

impl Dash {
    /// The on/off lengths in base px, empty for a solid line.
    pub fn pattern(&self) -> Vec<f64> {
        match self {
            Dash::Solid => Vec::new(),
            Dash::Dashed => vec![8.0, 5.0],
            Dash::Dotted => vec![0.0, 5.0],
            Dash::DashDot => vec![8.0, 4.0, 0.0, 4.0],
            Dash::Pattern(p) => {
                let mut p = p.clone();
                if p.len() % 2 == 1 {
                    p.extend(p.clone());
                }
                p
            }
        }
    }
}

/// A line's outline: drawn under the stroke, following the same dashes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outline {
    pub colour: Srgb8,
    pub width: f64,
    /// The outline's opacity as a fraction of the stroke's: the trace's outline is a tenth fainter than its line.
    pub opacity: f64,
}

/// How the ink is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum SmartMode {
    /// Two fixed inks.
    LightDark,
    /// The line's own hue, its OKLab lightness moved to reach a target contrast.
    KeepHue,
}

/// The ink of a line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ink {
    Fixed,
    Smart {
        /// The disc the figure is averaged over, base px.
        radius: f64,
        /// How far the log contrast must favour the other ink before the ink switches.
        hysteresis: f64,
        mode: SmartMode,
    },
}

/// Where a label sits against its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Position {
    OnLine,
    Above,
    Below,
}

/// A halo behind the label's glyphs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Halo {
    pub colour: Srgb8,
    pub width: f64,
}

/// How a line's labels look and where they go.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabelStyle {
    /// Whether the line is labelled at all.
    pub show: bool,
    /// Text before the value ("E " in "E −0.205").
    pub prefix: String,
    pub size: f64,
    /// Digits after the point.
    pub precision: usize,
    /// Drop trailing zeros, as tick labels do; contour labels keep their digits ("E −0.200").
    pub trim_zeros: bool,
    pub halo: Option<Halo>,
    pub position: Position,
    pub offset_px: f64,
    /// Break the line under its label (meaningful for labels on the line).
    pub gap_under_label: bool,
    pub upright: bool,
    /// Arc length between labels, base px.
    pub spacing: f64,
}

/// A named entry in the style library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineStyle {
    pub stroke: Stroke,
    pub dash: Dash,
    pub outline: Option<Outline>,
    pub ink: Ink,
    pub label: LabelStyle,
    /// Drawn before the Print graph, through the medium; default drawn over it.
    pub through_medium: bool,
}

/// A line's outline as an override: off, or this one. (`Option<Option<_>>` would lose the difference in JSON.)
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OutlineChoice {
    Off,
    On(Outline),
}

/// A partial style: the fields a [`LineRef`] overrides.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Overrides {
    pub stroke: Option<Stroke>,
    pub dash: Option<Dash>,
    pub outline: Option<OutlineChoice>,
    pub ink: Option<Ink>,
    pub label: Option<LabelStyle>,
    pub through_medium: Option<bool>,
}

/// A line's reference to a style, with the fields it overrides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineRef {
    pub style: String,
    pub overrides: Overrides,
}

impl LineRef {
    /// A reference to the style `name` with no overrides.
    pub fn named(name: &str) -> Self {
        Self {
            style: name.to_owned(),
            overrides: Overrides::default(),
        }
    }
}

/// The names of the styles the library ships with.
pub const SCREEN_CONTOUR: &str = "Screen contour";
pub const DASHED_SECONDARY: &str = "Dashed secondary";
pub const TRACE: &str = "Trace";
pub const GRID: &str = "Grid";
pub const PRINT: &str = "Print";

/// The light and dark inks of the default smart ink.
pub const LIGHT_INK: Srgb8 = [0xF5, 0xF4, 0xF0];
pub const DARK_INK: Srgb8 = [0x11, 0x11, 0x14];

/// The style library.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Library {
    pub styles: BTreeMap<String, LineStyle>,
}

fn smart() -> Ink {
    Ink::Smart {
        radius: 6.0,
        hysteresis: 0.25,
        mode: SmartMode::LightDark,
    }
}

fn label_style() -> LabelStyle {
    LabelStyle {
        show: true,
        prefix: String::new(),
        size: 11.0,
        precision: 3,
        trim_zeros: false,
        halo: Some(Halo {
            colour: [0x0B, 0x0B, 0x0E],
            width: 1.5,
        }),
        position: Position::Above,
        offset_px: 11.0,
        gap_under_label: true,
        upright: true,
        spacing: 260.0,
    }
}

fn style(colour: Srgb8, width: f64, dash: Dash, outline: Option<(Srgb8, f64)>) -> LineStyle {
    LineStyle {
        stroke: Stroke {
            colour,
            width,
            opacity: 1.0,
            cap: Cap::Butt,
            join: Join::Round,
        },
        dash,
        outline: outline.map(|(colour, width)| Outline {
            colour,
            width,
            opacity: 1.0,
        }),
        ink: Ink::Fixed,
        label: label_style(),
        through_medium: false,
    }
}

impl Default for Library {
    /// The five styles the design ships, as the mock-ups' style board shows them.
    fn default() -> Self {
        let mut styles = BTreeMap::new();
        let ink = [0x0B, 0x0B, 0x0E];
        styles.insert(
            SCREEN_CONTOUR.to_owned(),
            style([255; 3], 1.6, Dash::Solid, Some((ink, 1.0))),
        );
        let mut dashed = style(
            [255; 3],
            1.1,
            Dash::Pattern(vec![4.0, 3.0]),
            Some((ink, 0.8)),
        );
        dashed.stroke.opacity = 0.85;
        dashed.label.show = false;
        styles.insert(DASHED_SECONDARY.to_owned(), dashed);
        let mut trace = style([0xFF, 0xF2, 0x7A], 2.2, Dash::Solid, Some((ink, 1.1)));
        trace.stroke.cap = Cap::Round;
        if let Some(o) = trace.outline.as_mut() {
            o.opacity = 0.9;
        }
        // The time ticks' labels: 10 px, 6 px off the line.
        trace.label.size = 10.0;
        trace.label.offset_px = 6.0;
        styles.insert(TRACE.to_owned(), trace);
        let mut grid = style(LIGHT_INK, 0.8, Dash::Solid, Some((DARK_INK, 0.5)));
        grid.ink = smart();
        grid.stroke.opacity = 0.8;
        grid.label.show = false;
        styles.insert(GRID.to_owned(), grid);
        let mut print = style([0x1C, 0x1C, 0x1F], 1.0, Dash::Solid, None);
        print.label.size = 10.0;
        print.label.halo = Some(Halo {
            colour: [0xF4, 0xF2, 0xEC],
            width: 1.5,
        });
        print.through_medium = true;
        styles.insert(PRINT.to_owned(), print);
        Self { styles }
    }
}

impl Library {
    /// The style a reference names with its overrides applied; `None` where the library has no such style.
    pub fn resolve(&self, line: &LineRef) -> Option<LineStyle> {
        let mut s = self.styles.get(&line.style)?.clone();
        let o = &line.overrides;
        if let Some(v) = &o.stroke {
            s.stroke = v.clone();
        }
        if let Some(v) = &o.dash {
            s.dash = v.clone();
        }
        if let Some(v) = &o.outline {
            s.outline = match v {
                OutlineChoice::Off => None,
                OutlineChoice::On(o) => Some(o.clone()),
            };
        }
        if let Some(v) = o.ink {
            s.ink = v;
        }
        if let Some(v) = &o.label {
            s.label = v.clone();
        }
        if let Some(v) = o.through_medium {
            s.through_medium = v;
        }
        Some(s)
    }
}

/// How a contour set's levels are chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Levels {
    Count(u32),
    /// Evenly over the middle of the values in view: a count's levels on a quantity with a pole are all at the pole.
    Middle(u32),
    Step {
        start: f64,
        step: f64,
    },
    List(Vec<f64>),
}

/// Where a contour set's quantity is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadAt {
    StartingState,
    Playhead,
}

/// A set of contours of one expression.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContourSet {
    pub name: String,
    pub visible: bool,
    /// The expression's source text; its evaluation is the contour extraction's.
    pub expr: String,
    pub read_at: ReadAt,
    pub levels: Levels,
    pub log_spacing: bool,
    pub follow_view: bool,
    pub line: LineRef,
}

/// A trace's kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TraceKind {
    Hover,
    Pinned,
    Kept(u64),
    Marked(u64),
}

/// How much of a trajectory a trace shows. The head is the playhead while the trace plays and the run's end otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Length {
    /// Everything from `t = 0` to the head.
    ToPlayhead,
    /// The times `[from, to]`, wherever the head is.
    Window(f64, f64),
    /// The last `Δt` before the head.
    LastDt(f64),
}

/// The shape of a direction arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ArrowShape {
    /// No arrows.
    Off,
    /// A filled triangle.
    Filled,
    /// An open chevron.
    Chevron,
    /// A half barb.
    Barb,
    /// A triangle with a notch in its tail.
    Notched,
    /// A dot.
    Dot,
}

/// How the direction arrows are spaced.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ArrowSpacing {
    /// Every this many base px of line.
    Path(f64),
    /// Every this many time units.
    Time(f64),
    /// This many along the trace.
    Count(usize),
}

/// The direction arrows along a trace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Arrows {
    pub shape: ArrowShape,
    /// Base px.
    pub size: f64,
    pub spacing: ArrowSpacing,
    /// Whether a long visible stretch with no arrow gets one by path length, over a spacing by time: a fast stretch
    /// crosses the figure between two time steps.
    pub fill: bool,
}

/// The time ticks along a trace.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeTicks {
    /// A tick every this many time units.
    pub every: f64,
    pub labels: bool,
}

/// The colour ramps along time, each as its stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Ramp {
    Sunset,
    Viridis,
    Magma,
    Ice,
    Ember,
    Aurora,
    Mono,
}

impl Ramp {
    /// Every ramp, in the order listed.
    pub const ALL: [Ramp; 7] = [
        Ramp::Sunset,
        Ramp::Viridis,
        Ramp::Magma,
        Ramp::Ice,
        Ramp::Ember,
        Ramp::Aurora,
        Ramp::Mono,
    ];

    /// The ramp's name as listed.
    pub fn name(self) -> &'static str {
        match self {
            Ramp::Sunset => "Sunset",
            Ramp::Viridis => "Viridis",
            Ramp::Magma => "Magma",
            Ramp::Ice => "Ice",
            Ramp::Ember => "Ember",
            Ramp::Aurora => "Aurora",
            Ramp::Mono => "Mono",
        }
    }

    fn stops(self) -> &'static [[u8; 3]] {
        match self {
            Ramp::Sunset => &[
                [0xff, 0xf2, 0x7a],
                [0xff, 0x8a, 0x5b],
                [0xe0, 0x45, 0x7b],
                [0x7a, 0x4c, 0xff],
                [0x3b, 0xc7, 0xff],
            ],
            Ramp::Viridis => &[
                [0x44, 0x01, 0x54],
                [0x3b, 0x52, 0x8b],
                [0x21, 0x91, 0x8c],
                [0x5e, 0xc9, 0x62],
                [0xfd, 0xe7, 0x25],
            ],
            Ramp::Magma => &[
                [0x3b, 0x0f, 0x70],
                [0x8c, 0x29, 0x81],
                [0xde, 0x49, 0x68],
                [0xfe, 0x9f, 0x6d],
                [0xfc, 0xfd, 0xbf],
            ],
            Ramp::Ice => &[
                [0xf2, 0xfb, 0xff],
                [0x9e, 0xdc, 0xff],
                [0x4a, 0x9b, 0xff],
                [0x5b, 0x3b, 0xff],
            ],
            Ramp::Ember => &[
                [0xff, 0xf4, 0xd6],
                [0xff, 0xc1, 0x5a],
                [0xff, 0x6a, 0x2b],
                [0xb3, 0x12, 0x2e],
            ],
            Ramp::Aurora => &[
                [0xb7, 0xf2, 0x8a],
                [0x3b, 0xd6, 0xb0],
                [0x3b, 0x8b, 0xff],
                [0xc9, 0x4b, 0xff],
            ],
            Ramp::Mono => &[[0xff, 0xff, 0xff], [0x6a, 0x6d, 0x74]],
        }
    }

    /// The colour at `f` of the way along the ramp, `f` held to `[0, 1]`, rounded per channel.
    pub fn at(self, reverse: bool, f: f64) -> Srgb8 {
        let stops = self.stops();
        let n = stops.len();
        let f = if reverse { 1.0 - f } else { f };
        let x = f.clamp(0.0, 1.0) * (n - 1) as f64;
        let i = (x.floor() as usize).min(n - 2);
        let u = x - i as f64;
        std::array::from_fn(|k| {
            let (a, b) = (f64::from(stops[i][k]), f64::from(stops[i + 1][k]));
            (a + (b - a) * u).round() as u8
        })
    }
}

/// What colours a trace's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Colouring {
    /// The line style's own colour.
    Fixed,
    /// A ramp along the time of the run.
    Time { ramp: Ramp, reverse: bool },
}

/// What moves a trace's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animation {
    /// The whole trace, always.
    Static,
    /// The trace up to the playhead while it plays.
    Playhead,
}

/// What is drawn of a trace over its line style: the fade, the ticks, the arrows, the colouring and the head.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TraceLook {
    /// The least opacity the line fades to off the slice; `None` draws it unfaded.
    pub fade: Option<f64>,
    pub ticks: Option<TimeTicks>,
    pub arrows: Arrows,
    pub colouring: Colouring,
    pub animation: Animation,
    /// Whether the head is marked and labelled with its time, while the trace plays.
    pub head_marker: bool,
    /// Whether, while the trace plays, the rest of it is drawn faintly.
    pub ghost: bool,
}

impl Default for TraceLook {
    fn default() -> Self {
        Self {
            fade: Some(0.18),
            ticks: Some(TimeTicks {
                every: 2.0,
                labels: true,
            }),
            arrows: Arrows {
                shape: ArrowShape::Filled,
                size: 8.0,
                spacing: ArrowSpacing::Time(1.0),
                fill: true,
            },
            colouring: Colouring::Fixed,
            animation: Animation::Playhead,
            head_marker: true,
            ghost: false,
        }
    }
}

/// The kept traces' colours, taken in turn.
pub const TRACE_PALETTE: [Srgb8; 6] = [
    [0x7F, 0xE3, 0xFF],
    [0xFF, 0x9E, 0xC4],
    [0xB7, 0xF2, 0x8A],
    [0xFF, 0xB8, 0x6B],
    [0xC9, 0xA7, 0xFF],
    [0x9E, 0xF0, 0xD2],
];

/// A trajectory drawn as a line: how, not where. The path comes with each drawing ([`super::trace::Path`]), so one
/// `Trace` draws a run on the figure and in the orbit views alike.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    pub kind: TraceKind,
    pub line: LineRef,
    pub length: Length,
    /// Whether the line stops where the path leaves the chart; joined across the gap otherwise.
    pub break_at_chart_exit: bool,
    pub look: TraceLook,
}

impl Trace {
    /// A trace of `kind` in the Trace style.
    pub fn new(kind: TraceKind) -> Self {
        Self {
            kind,
            line: LineRef::named(TRACE),
            length: Length::ToPlayhead,
            break_at_chart_exit: true,
            look: TraceLook::default(),
        }
    }

    /// This trace as `kind`, for the `i`-th kept orbit in the palette's `i`-th colour.
    pub fn kept(&self, i: usize, library: &Library) -> Self {
        let mut trace = Self {
            kind: TraceKind::Kept(i as u64),
            ..self.clone()
        };
        trace.recolour(TRACE_PALETTE[i % TRACE_PALETTE.len()], library);
        trace
    }

    /// Overrides the line's colour, its other fields kept. Nothing where the library lacks the line's style.
    pub fn recolour(&mut self, colour: Srgb8, library: &Library) {
        if let Some(style) = library.resolve(&self.line) {
            self.line.overrides.stroke = Some(Stroke {
                colour,
                ..style.stroke
            });
            self.look.colouring = Colouring::Fixed;
        }
    }
}

/// What one side of the axes shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    Off,
    Primary,
    Secondary(String),
}

/// Which values get a major tick.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Major {
    /// The multiples of the step in range.
    Every(f64),
    /// Round values (1, 2 or 5 times a power of ten) at least this many px apart, so the ticks stay readable at
    /// any zoom.
    Auto(f64),
    /// This many ticks, evenly, the two ends included.
    Count(usize),
    List(Vec<f64>),
}

/// Which way a tick points from the figure's edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    In,
    Out,
    Across,
}

/// The major ticks of the axes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ticks {
    pub which: Major,
    pub length_px: f64,
    pub direction: Direction,
    pub line: LineRef,
}

/// The minor ticks: a number of intervals each major interval is divided into.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Minor {
    pub per_major: u32,
    pub length_px: f64,
    pub line: LineRef,
}

/// The tick labels. A stride labels every n-th major tick, so density and legibility are set separately.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickLabels {
    pub stride: usize,
    /// Which sides carry labels: bottom, left, top, right.
    pub on: [bool; 4],
    /// Inside the figure, on a halo, rather than outside it.
    pub inside: bool,
    pub style: LabelStyle,
}

/// The axes around the figure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Axes {
    pub bottom: Side,
    pub left: Side,
    pub top: Side,
    pub right: Side,
    pub frame: Option<LineRef>,
    pub major: Ticks,
    pub minor: Option<Minor>,
    pub labels: TickLabels,
    /// Today's look: no ticks, the range written at each end of each axis with its name.
    pub ends_only: bool,
}

/// Everything the line system holds: part of the exported view state, and none of the sim key.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lines {
    pub styles: Library,
    pub contours: Vec<ContourSet>,
    pub traces: Vec<Trace>,
    pub axes: Axes,
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            styles: Library::default(),
            contours: Vec::new(),
            traces: Vec::new(),
            axes: Axes::screen(),
        }
    }
}

impl Lines {
    /// The canonical serialisation: compact JSON with the fields in declaration order and the styles by name; a number
    /// is written as its shortest round-tripping decimal, so reading it back gives the same bits.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("the line model is plain data")
    }

    /// The inverse of [`Lines::to_json`].
    pub fn from_json(text: &str) -> Result<Self, String> {
        serde_json::from_str(text).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use validation::negative_control;

    /// A reference's override changes only its field; editing the library's style updates every line naming it; the
    /// model round-trips bitwise; and a style has no units field.
    fn model_holds(fork_on_override: bool) {
        let mut lib = Library::default();
        let base = lib.styles[GRID].clone();
        let mut line = LineRef::named(GRID);
        line.overrides.dash = Some(Dash::Dotted);
        let r = lib.resolve(&line).unwrap();
        assert_eq!(r.dash, Dash::Dotted);
        assert_eq!(
            LineStyle {
                dash: base.dash.clone(),
                ..r.clone()
            },
            base,
            "an override changed more than its field"
        );
        // Editing the library's style reaches both lines; a fork would keep the old width.
        let other = LineRef::named(GRID);
        let mut wide = lib.styles[GRID].clone();
        wide.stroke.width = 3.5;
        lib.styles.insert(GRID.to_owned(), wide);
        let follows = |l: &LineRef| (lib.resolve(l).unwrap().stroke.width - 3.5).abs() < 1e-12;
        assert!(
            follows(&other),
            "an unoverridden line stopped following its style"
        );
        let forked = if fork_on_override {
            // The broken variant resolves an override by copying the whole style at the time it was set.
            let mut copy = LineRef::named("copy");
            copy.overrides.stroke = Some(base.stroke.clone());
            copy.overrides.dash = Some(Dash::Dotted);
            copy.style = GRID.to_owned();
            copy
        } else {
            line.clone()
        };
        assert!(
            follows(&forked),
            "an override forked the style: it stopped following the library"
        );
        // The canonical serialisation round-trips bitwise, and carries no units.
        let mut lines = Lines {
            styles: lib,
            ..Lines::default()
        };
        lines.styles.styles.get_mut(GRID).unwrap().stroke.width = 0.1 + 0.2;
        let text = lines.to_json();
        let back = Lines::from_json(&text).unwrap();
        assert_eq!(back, lines);
        assert_eq!(back.to_json(), text);
        assert_eq!(
            back.styles.styles[GRID].stroke.width.to_bits(),
            (0.1f64 + 0.2).to_bits()
        );
        assert!(!text.contains("units"), "a style carries a units field");
    }

    /// The style library and axes as the mock-ups' boards set them (the style board, the contour editor, the smart
    /// ink board and the axes board): every number below is read from those boards' source. `widen` is the control:
    /// a style a tenth too wide.
    fn defaults_match(widen: bool) {
        let mut lib = Library::default();
        if widen {
            lib.styles.get_mut(SCREEN_CONTOUR).unwrap().stroke.width += 0.1;
        }
        let s = &lib.styles[SCREEN_CONTOUR];
        assert_eq!(s.stroke.colour, [0xFF; 3], "Screen contour colour");
        assert_eq!(s.stroke.width, 1.6, "Screen contour width");
        assert_eq!(s.stroke.opacity, 1.0);
        assert_eq!(s.dash, Dash::Solid);
        let o = s.outline.as_ref().expect("Screen contour has an outline");
        assert_eq!((o.colour, o.width), ([0x0B, 0x0B, 0x0E], 1.0));
        assert_eq!(s.ink, Ink::Fixed, "smart ink is off until asked for");
        let l = &s.label;
        assert!(l.show && l.upright && l.gap_under_label);
        assert_eq!(
            (l.size, l.spacing, l.offset_px, l.precision),
            (11.0, 260.0, 11.0, 3)
        );
        assert_eq!(l.position, Position::Above);
        assert_eq!(l.halo.as_ref().map(|h| h.colour), Some([0x0B, 0x0B, 0x0E]));
        let d = &lib.styles[DASHED_SECONDARY];
        assert_eq!((d.stroke.width, d.stroke.opacity), (1.1, 0.85));
        assert_eq!(d.dash.pattern(), vec![4.0, 3.0]);
        assert_eq!(d.outline.as_ref().map(|o| o.width), Some(0.8));
        assert!(!d.label.show, "Dashed secondary has no labels");
        let t = &lib.styles[TRACE];
        assert_eq!(t.stroke.colour, [0xFF, 0xF2, 0x7A]);
        assert_eq!(
            (t.stroke.width, t.outline.as_ref().map(|o| o.width)),
            (2.2, Some(1.1))
        );
        assert_eq!(t.outline.as_ref().map(|o| o.opacity), Some(0.9));
        assert_eq!((t.label.size, t.label.offset_px), (10.0, 6.0));
        assert_eq!((t.stroke.cap, t.stroke.join), (Cap::Round, Join::Round));
        let g = &lib.styles[GRID];
        assert_eq!((g.stroke.width, g.stroke.opacity), (0.8, 0.8));
        assert_eq!(g.outline.as_ref().map(|o| o.width), Some(0.5));
        assert_eq!(g.dash, Dash::Solid);
        assert!(!g.label.show, "the grid's values are on the axes");
        assert_eq!(
            g.ink,
            Ink::Smart {
                radius: 6.0,
                hysteresis: 0.25,
                mode: SmartMode::LightDark
            }
        );
        let p = &lib.styles[PRINT];
        assert_eq!((p.stroke.colour, p.stroke.width), ([0x1C, 0x1C, 0x1F], 1.0));
        assert!(p.outline.is_none());
        assert_eq!(p.label.size, 10.0);
        assert_eq!(
            p.label.halo.as_ref().map(|h| h.colour),
            Some([0xF4, 0xF2, 0xEC])
        );
        // The axes: no frame, major ticks out 7 px, minor ticks 4 px five to a major, mono labels of 11.
        let a = Axes::screen();
        assert!(a.frame.is_none() && !a.ends_only);
        assert_eq!(
            (a.major.length_px, a.major.direction),
            (7.0, Direction::Out)
        );
        assert_eq!(
            a.minor.as_ref().map(|m| (m.per_major, m.length_px)),
            Some((5, 4.0))
        );
        assert_eq!(a.labels.style.size, 11.0);
    }

    #[test]
    fn library_defaults() {
        defaults_match(false);
    }

    negative_control!(
        library_defaults,
        "a style a tenth too wide",
        expected = "Screen contour width",
        defaults_match(true)
    );

    #[test]
    fn line_model() {
        model_holds(false);
    }

    negative_control!(
        line_model,
        "an override that copies the stroke stops following the library's style",
        expected = "an override forked the style",
        model_holds(true)
    );
}
