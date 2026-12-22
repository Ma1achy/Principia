//! The input the engine's worker reads at the top of every frame: the pointer, and the pan, zoom and tilt accumulated since
//! the page opened. The page writes it as [`Cell::COUNT`] signed 32-bit cells, one layout for both transports: shared
//! memory where the page is cross-origin isolated, otherwise one message an animation frame. The page picks one at start
//! (`web/skeleton/input.js`); past [`Source`] nothing knows which.
//!
//! **Totals, not deltas.** The gesture cells hold running totals in fixed point ([`SCALE`]) that wrap, and [`Input`] takes
//! the difference from the last ones it read. Don't send deltas: a state overwritten before the engine reads it, or two
//! messages folded into one, would lose motion.
//!
//! **Whole states.** The page makes [`Cell::Version`] odd while it writes, and a reader that sees it odd or changed keeps
//! the last frame's input. The totals carry what it skipped into the next frame.
//!
//! **In order with the edits.** An edit travels as a message and can arrive after shared memory already shows what the user
//! did next. Each edit carries the cells as they stood when it was sent, and [`Cell::Edits`] counts the edits sent: input
//! that follows an edit still on its way waits for it. So a pan before Home lands before it and a pan after lands after.

/// The cells, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Cell {
    /// Odd while the page is writing; each whole state's own even number.
    Version,
    /// The edits sent before this state.
    Edits,
    /// The pointer on the canvas, in points.
    PointerX,
    PointerY,
    /// Bit 0: the pointer is on the canvas. Above it, the DOM's `buttons`.
    Buttons,
    /// The totals.
    PanX,
    PanY,
    Zoom,
    TiltX,
    TiltY,
}

impl Cell {
    /// Every cell with its name in `input.js`'s layout, at its index.
    pub const ALL: &'static [(Cell, &'static str)] = &[
        (Cell::Version, "version"),
        (Cell::Edits, "edits"),
        (Cell::PointerX, "pointerX"),
        (Cell::PointerY, "pointerY"),
        (Cell::Buttons, "buttons"),
        (Cell::PanX, "panX"),
        (Cell::PanY, "panY"),
        (Cell::Zoom, "zoom"),
        (Cell::TiltX, "tiltX"),
        (Cell::TiltY, "tiltY"),
    ];
    pub const COUNT: usize = Cell::ALL.len();
}

/// The fixed-point steps in one point of a cell.
pub const SCALE: f64 = ledger::constants::INPUT_SCALE.number();

/// One whole state of the cells.
pub type Cells = [i32; Cell::COUNT];

/// Where a frame's cells come from.
pub trait Source {
    /// The newest whole state, or none where there is none to read this frame. Never waits.
    fn newest(&mut self) -> Option<Cells>;
}

/// Shared memory, read cell by cell through `load`, an atomic load.
pub struct Shared<F: Fn(usize) -> i32> {
    load: F,
}

impl<F: Fn(usize) -> i32> Shared<F> {
    pub fn new(load: F) -> Self {
        Self { load }
    }
}

impl<F: Fn(usize) -> i32> Source for Shared<F> {
    fn newest(&mut self) -> Option<Cells> {
        let version = Cell::Version as usize;
        let before = (self.load)(version);
        let cells: Cells = std::array::from_fn(&self.load);
        let whole = before & 1 == 0 && cells[version] == before && (self.load)(version) == before;
        whole.then_some(cells)
    }
}

/// Messages: the last one posted.
#[derive(Default)]
pub struct Posted(std::rc::Rc<std::cell::Cell<Option<Cells>>>);

/// The end of [`Posted`] the worker's message handler writes.
#[derive(Clone)]
pub struct Post(std::rc::Rc<std::cell::Cell<Option<Cells>>>);

impl Posted {
    /// The end that takes the messages in.
    pub fn post(&self) -> Post {
        Post(self.0.clone())
    }
}

impl Post {
    pub fn put(&self, cells: Cells) {
        self.0.set(Some(cells));
    }
}

impl Source for Posted {
    fn newest(&mut self) -> Option<Cells> {
        self.0.take()
    }
}

/// What one frame, or the stretch between two edits, did: the pointer as it stands and the gesture since the last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// The pointer on the canvas, in points; none off it.
    pub pointer: Option<[f64; 2]>,
    /// The DOM's `buttons`.
    pub buttons: u32,
    pub pan: [f64; 2],
    pub zoom: f64,
    pub tilt: [f64; 2],
}

/// The cells last applied, and the motion from them.
#[derive(Clone, Debug, Default)]
pub struct Input {
    last: Cells,
}

impl Input {
    /// The motion up to `cells`, which become the last. None where they are no newer than the last, or follow an edit not
    /// yet `received`.
    pub fn advance(&mut self, cells: Cells, received: i32) -> Option<Motion> {
        let of = |c: &Cells, cell: Cell| c[cell as usize];
        let newer = of(&cells, Cell::Version).wrapping_sub(of(&self.last, Cell::Version)) > 0;
        let edits_in = of(&cells, Cell::Edits).wrapping_sub(received) <= 0;
        if !(newer && edits_in) {
            return None;
        }
        let last = std::mem::replace(&mut self.last, cells);
        let at = |cell| f64::from(of(&cells, cell)) / SCALE;
        let moved = |cell| f64::from(of(&cells, cell).wrapping_sub(of(&last, cell))) / SCALE;
        let buttons = of(&cells, Cell::Buttons);
        Some(Motion {
            pointer: (buttons & 1 == 1).then(|| [at(Cell::PointerX), at(Cell::PointerY)]),
            buttons: buttons as u32 >> 1,
            pan: [moved(Cell::PanX), moved(Cell::PanY)],
            zoom: moved(Cell::Zoom),
            tilt: [moved(Cell::TiltX), moved(Cell::TiltY)],
        })
    }
}
