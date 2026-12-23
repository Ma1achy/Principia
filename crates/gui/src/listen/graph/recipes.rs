//! The instruments (`principia_listen.md` §8): the timbre a line is voiced with, never its pitch or its weight. The
//! table is the demo's `INSTRUMENTS` field for field; a field a recipe leaves out has the demo's fallback, [`PLAIN`]'s.

/// An oscillator's wave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    Sine,
    Square,
    Sawtooth,
    Triangle,
    /// Harmonic `n + 1` at the sine amplitude of entry `n`.
    Harmonics(&'static [f32]),
}

/// How an instrument voices one line at `f` Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    pub id: &'static str,
    pub name: &'static str,
    /// The main oscillator.
    pub a: Wave,
    /// A second oscillator at `ratio × f`, `det` cents off, added at the gain `mix`, or with `fm` moving `a`'s
    /// frequency instead.
    pub b: Option<Wave>,
    pub mix: f32,
    pub ratio: f32,
    pub det: f32,
    /// The depth of `b` on `a`'s frequency, in `f`.
    pub fm: Option<f32>,
    /// The depth a note starts at and the one it settles to, in `f`, and the time constant between them in seconds.
    pub fmenv: Option<[f32; 3]>,
    /// The low-pass, in `f`, and its Q in decibels.
    pub lp: Option<f32>,
    pub q: f32,
    /// Fixed band-passes side by side in place of the low-pass: Hz and Q.
    pub formant: &'static [[f32; 2]],
    /// As `fmenv`, of the low-pass.
    pub fenv: Option<[f32; 3]>,
    /// The low-pass swept: Hz and depth in `f`.
    pub fsweep: Option<[f32; 2]>,
    /// Vibrato on every oscillator: Hz and cents.
    pub vib: Option<[f32; 2]>,
    /// Vibrato on `b` alone.
    pub bvib: Option<[f32; 2]>,
    /// Tremolo: Hz and depth.
    pub trem: Option<[f32; 2]>,
    /// Copies of `a`, each this many cents off, at the gain `umix`.
    pub unison: &'static [f32],
    pub umix: f32,
    /// Noise through a band-pass at `f`: its gain and the filter's Q.
    pub breath: Option<f32>,
    pub breath_q: f32,
    /// Whether the oscillators are silent, leaving the breath.
    pub osc_off: bool,
    /// The attack, in seconds: a level is reached at a time constant of a third of it at least.
    pub att: f32,
    /// The least time constant of a glide, in seconds.
    pub glide: f32,
    pub oct: i32,
    pub lvl: f32,
    /// Struck, decaying at a third of this many seconds to `sus` of its level.
    pub strike: Option<f32>,
    pub sus: f32,
    /// Whether the envelopes start again when the line moves on, the gain held.
    pub retrig: bool,
}

/// The demo's fallbacks.
pub const PLAIN: Recipe = Recipe {
    id: "",
    name: "",
    a: Wave::Sine,
    b: None,
    mix: 0.0,
    ratio: 1.0,
    det: 0.0,
    fm: None,
    fmenv: None,
    lp: None,
    q: 0.7,
    formant: &[],
    fenv: None,
    fsweep: None,
    vib: None,
    bvib: None,
    trem: None,
    unison: &[],
    umix: 0.5,
    breath: None,
    breath_q: 6.0,
    osc_off: false,
    att: 0.0,
    glide: 0.0,
    oct: 0,
    lvl: 1.0,
    strike: None,
    sus: 0.25,
    retrig: false,
};

/// An instrument: its place in [`INSTRUMENTS`]. The default is the first, the pure sine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Instrument(u8);

impl Instrument {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..INSTRUMENTS.len()).map(|i| Self(i as u8))
    }

    pub fn named(id: &str) -> Option<Self> {
        Self::all().find(|i| i.recipe().id == id)
    }

    pub fn recipe(self) -> &'static Recipe {
        &INSTRUMENTS[usize::from(self.0)]
    }

    /// Whether a beat makes it sound again.
    pub fn answers_beats(self) -> bool {
        self.recipe().strike.is_some() || self.recipe().retrig
    }
}

pub static INSTRUMENTS: [Recipe; 39] = [
    Recipe {
        id: "sine",
        name: "Sine (pure)",
        a: Wave::Sine,
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "warm",
        name: "Warm sine",
        a: Wave::Harmonics(&[1.0, 0.35, 0.12, 0.05]),
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "organ",
        name: "Organ",
        a: Wave::Harmonics(&[1.0, 0.8, 0.6, 0.0, 0.45, 0.0, 0.3, 0.25]),
        lvl: 0.55,
        vib: Some([6.0, 6.0]),
        ..PLAIN
    },
    Recipe {
        id: "pad",
        name: "Soft pad",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 1.0,
        ratio: 1.0,
        det: 9.0,
        lp: Some(2.2),
        q: 0.6,
        att: 0.35,
        lvl: 0.45,
        ..PLAIN
    },
    Recipe {
        id: "strings",
        name: "Strings",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.7,
        ratio: 1.0,
        det: -6.0,
        lp: Some(3.5),
        q: 0.8,
        vib: Some([5.5, 12.0]),
        att: 0.12,
        lvl: 0.4,
        ..PLAIN
    },
    Recipe {
        id: "cello",
        name: "Cello",
        a: Wave::Sawtooth,
        lp: Some(2.2),
        q: 2.5,
        vib: Some([4.8, 16.0]),
        att: 0.08,
        lvl: 0.5,
        oct: -1,
        ..PLAIN
    },
    Recipe {
        id: "choir",
        name: "Choir (aah)",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.8,
        ratio: 1.0,
        det: 7.0,
        formant: &[[730.0, 9.0], [1090.0, 11.0], [2440.0, 14.0]],
        vib: Some([5.0, 10.0]),
        att: 0.2,
        lvl: 1.4,
        ..PLAIN
    },
    Recipe {
        id: "flute",
        name: "Flute",
        a: Wave::Harmonics(&[1.0, 0.12, 0.05]),
        breath: Some(0.06),
        vib: Some([5.0, 8.0]),
        att: 0.06,
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "clarinet",
        name: "Clarinet",
        a: Wave::Harmonics(&[1.0, 0.0, 0.55, 0.0, 0.35, 0.0, 0.2, 0.0, 0.12]),
        lp: Some(6.0),
        q: 0.7,
        att: 0.04,
        lvl: 0.6,
        ..PLAIN
    },
    Recipe {
        id: "brass",
        name: "Brass",
        a: Wave::Sawtooth,
        lp: Some(5.0),
        q: 1.4,
        att: 0.05,
        lvl: 0.45,
        vib: Some([5.0, 5.0]),
        ..PLAIN
    },
    Recipe {
        id: "glass",
        name: "Glass bell (FM)",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        fm: Some(2.2),
        ratio: 3.5,
        strike: Some(1.6),
        sus: 0.25,
        lvl: 0.8,
        ..PLAIN
    },
    Recipe {
        id: "epiano",
        name: "Electric piano (FM)",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        fm: Some(1.1),
        ratio: 1.0,
        strike: Some(0.9),
        sus: 0.35,
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "marimba",
        name: "Marimba",
        a: Wave::Harmonics(&[1.0, 0.0, 0.0, 0.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.08]),
        strike: Some(0.35),
        sus: 0.2,
        lvl: 1.1,
        ..PLAIN
    },
    Recipe {
        id: "musicbox",
        name: "Music box",
        a: Wave::Harmonics(&[1.0, 0.0, 0.4, 0.0, 0.2]),
        strike: Some(0.8),
        sus: 0.25,
        oct: 1,
        lvl: 0.8,
        ..PLAIN
    },
    Recipe {
        id: "harp",
        name: "Harp",
        a: Wave::Sawtooth,
        lp: Some(4.0),
        q: 0.5,
        strike: Some(0.7),
        sus: 0.3,
        lvl: 0.55,
        ..PLAIN
    },
    Recipe {
        id: "chip",
        name: "Chiptune",
        a: Wave::Square,
        lvl: 0.3,
        ..PLAIN
    },
    Recipe {
        id: "theremin",
        name: "Theremin",
        a: Wave::Sine,
        vib: Some([6.5, 28.0]),
        glide: 0.12,
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "sub",
        name: "Sub drone",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.8,
        ratio: 0.5,
        lvl: 0.9,
        att: 0.3,
        ..PLAIN
    },
    Recipe {
        id: "saw",
        name: "Raw saw",
        a: Wave::Sawtooth,
        lvl: 0.35,
        ..PLAIN
    },
    Recipe {
        id: "kalimba",
        name: "Kalimba",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.35,
        ratio: 5.4,
        strike: Some(0.6),
        sus: 0.15,
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "steeldrum",
        name: "Steel drum",
        a: Wave::Harmonics(&[1.0, 0.55, 0.3, 0.12]),
        b: Some(Wave::Sine),
        mix: 0.3,
        ratio: 2.02,
        strike: Some(0.55),
        sus: 0.22,
        lvl: 0.8,
        ..PLAIN
    },
    Recipe {
        id: "vibes",
        name: "Vibraphone",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.22,
        ratio: 4.0,
        strike: Some(1.3),
        sus: 0.4,
        trem: Some([5.5, 0.45]),
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "celesta",
        name: "Celesta",
        a: Wave::Harmonics(&[1.0, 0.0, 0.3, 0.0, 0.1]),
        strike: Some(0.6),
        sus: 0.2,
        oct: 1,
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "glock",
        name: "Glockenspiel",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.4,
        ratio: 2.76,
        strike: Some(0.8),
        sus: 0.15,
        oct: 2,
        lvl: 0.7,
        ..PLAIN
    },
    Recipe {
        id: "tubular",
        name: "Tubular bells",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        fm: Some(1.3),
        ratio: 2.76,
        strike: Some(2.6),
        sus: 0.35,
        lvl: 0.8,
        ..PLAIN
    },
    Recipe {
        id: "gong",
        name: "Gong",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        fm: Some(0.1),
        ratio: 1.41,
        fmenv: Some([4.0, 0.8, 1.2]),
        retrig: true,
        strike: Some(3.2),
        sus: 0.4,
        oct: -1,
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "bowglass",
        name: "Bowed glass",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.15,
        ratio: 2.0,
        att: 0.6,
        trem: Some([0.35, 0.35]),
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "tanpura",
        name: "Tanpura / sitar drone",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.3,
        ratio: 2.0,
        lp: Some(3.0),
        q: 7.0,
        fsweep: Some([0.22, 2.2]),
        vib: Some([4.0, 4.0]),
        att: 0.15,
        lvl: 0.35,
        ..PLAIN
    },
    Recipe {
        id: "wind",
        name: "Wind (tuned noise)",
        a: Wave::Sine,
        osc_off: true,
        breath: Some(1.6),
        breath_q: 28.0,
        att: 0.25,
        lvl: 1.0,
        ..PLAIN
    },
    Recipe {
        id: "whistle",
        name: "Whistle",
        a: Wave::Sine,
        breath: Some(0.25),
        breath_q: 40.0,
        vib: Some([5.5, 10.0]),
        lvl: 0.8,
        ..PLAIN
    },
    Recipe {
        id: "ooh",
        name: "Voice: ooh",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.8,
        ratio: 1.0,
        det: 7.0,
        formant: &[[300.0, 10.0], [870.0, 12.0], [2240.0, 14.0]],
        vib: Some([5.0, 10.0]),
        att: 0.2,
        lvl: 1.6,
        ..PLAIN
    },
    Recipe {
        id: "ee",
        name: "Voice: ee",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.8,
        ratio: 1.0,
        det: 7.0,
        formant: &[[270.0, 10.0], [2290.0, 14.0], [3010.0, 16.0]],
        vib: Some([5.0, 10.0]),
        att: 0.2,
        lvl: 1.6,
        ..PLAIN
    },
    Recipe {
        id: "oh",
        name: "Voice: oh",
        a: Wave::Sawtooth,
        b: Some(Wave::Sawtooth),
        mix: 0.8,
        ratio: 1.0,
        det: 7.0,
        formant: &[[570.0, 10.0], [840.0, 12.0], [2410.0, 14.0]],
        vib: Some([5.0, 10.0]),
        att: 0.2,
        lvl: 1.5,
        ..PLAIN
    },
    Recipe {
        id: "grain",
        name: "Grain cloud (approximation)",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        mix: 0.5,
        ratio: 1.0,
        det: 13.0,
        trem: Some([23.0, 0.85]),
        vib: Some([9.0, 18.0]),
        lvl: 0.9,
        ..PLAIN
    },
    Recipe {
        id: "supersaw",
        name: "Synth: supersaw lead",
        a: Wave::Sawtooth,
        unison: &[-18.0, -9.0, 9.0, 18.0, -4.0],
        umix: 0.55,
        lp: Some(6.0),
        q: 0.9,
        att: 0.02,
        lvl: 0.22,
        ..PLAIN
    },
    Recipe {
        id: "anabass",
        name: "Synth: analogue bass",
        a: Wave::Sawtooth,
        b: Some(Wave::Square),
        mix: 0.6,
        ratio: 0.5,
        lp: Some(1.2),
        q: 4.0,
        fenv: Some([9.0, 1.4, 0.18]),
        retrig: true,
        oct: -1,
        lvl: 0.5,
        ..PLAIN
    },
    Recipe {
        id: "acid",
        name: "Synth: acid (resonant sweep)",
        a: Wave::Sawtooth,
        lp: Some(2.5),
        q: 14.0,
        fsweep: Some([0.6, 2.0]),
        fenv: Some([7.0, 2.5, 0.12]),
        retrig: true,
        lvl: 0.35,
        ..PLAIN
    },
    Recipe {
        id: "pwm",
        name: "Synth: PWM pad",
        a: Wave::Square,
        b: Some(Wave::Square),
        mix: 0.9,
        ratio: 1.0,
        det: 6.0,
        bvib: Some([0.35, 22.0]),
        lp: Some(3.0),
        q: 0.6,
        att: 0.4,
        lvl: 0.3,
        ..PLAIN
    },
    Recipe {
        id: "fmbass",
        name: "Synth: FM bass",
        a: Wave::Sine,
        b: Some(Wave::Sine),
        fm: Some(0.6),
        ratio: 1.0,
        fmenv: Some([3.2, 0.6, 0.2]),
        retrig: true,
        oct: -1,
        lvl: 0.95,
        ..PLAIN
    },
];
