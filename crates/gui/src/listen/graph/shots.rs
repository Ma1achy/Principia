//! The events' sounds (`principia_listen.md` §9): each a few tones and bursts of noise, played once.

use super::dsp::{along, panned, wrap, Filter, Mono, Pass, Random, Waves, BLOCK};
use super::recipes::Wave;

/// Something that happened, as it is heard. Bodies are 0 to 2, and a pair is two of them, the lesser first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shot {
    /// A close approach and how deep, in `[0, 1]`.
    Close([u8; 2], f32),
    /// The collision that ended the run; none for a triple.
    Collision(Option<[u8; 2]>),
    /// The body that left; none for a triple ejection.
    Escape(Option<u8>),
    /// The body between the others.
    Syzygy(u8),
}

impl Shot {
    pub fn finite(&self) -> bool {
        !matches!(self, Shot::Close(_, depth) if !depth.is_finite())
    }
}

/// Bodies 1, 2 and 3 from left to right.
fn side(body: u8) -> f32 {
    f32::from(body.min(2)) * 0.8 - 0.8
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Source {
    Tone(Wave),
    Burst(Pass, f32),
}

/// A tone, or noise through a filter, going from one frequency to another as it dies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    source: Source,
    from: f32,
    to: f32,
    /// The seconds the frequency moves for, and the whole takes.
    bend: f32,
    length: f32,
    peak: f32,
    /// The seconds the peak is reached in.
    attack: f32,
    delay: f32,
    /// None goes to both ears at its full level, as a mono source unpanned does.
    pan: Option<f32>,
}

const TONE: Layer = Layer {
    source: Source::Tone(Wave::Sine),
    from: 440.0,
    to: 440.0,
    bend: 1.0,
    length: 0.2,
    peak: 0.5,
    attack: 0.0,
    delay: 0.0,
    pan: None,
};

const BURST: Layer = Layer {
    source: Source::Burst(Pass::Band, 1.0),
    attack: 0.003,
    ..TONE
};

/// The most a shot is made of: a triple ejection's three tones and three bursts.
const LAYERS: usize = 6;

impl Shot {
    pub fn layers(self) -> [Option<Layer>; LAYERS] {
        let mut out = [None; LAYERS];
        // A burst's frequency moves over the first 0.6 of it.
        let burst = |pass: Pass, q: f32, from: f32, to: f32, length: f32, peak: f32| Layer {
            source: Source::Burst(pass, q),
            from,
            to,
            bend: 0.6 * length,
            length,
            peak,
            ..BURST
        };
        let tone = |wave: Wave, from: f32, to: f32, length: f32, peak: f32| Layer {
            source: Source::Tone(wave),
            from,
            to,
            bend: length,
            length,
            peak,
            ..TONE
        };
        let mut pair = |pan: Option<f32>, layers: [Layer; 2]| {
            for (slot, layer) in out.iter_mut().zip(layers) {
                *slot = Some(Layer { pan, ..layer });
            }
        };
        match self {
            Shot::Close([i, j], depth) => {
                let whoosh = burst(
                    Pass::Band,
                    5.0,
                    280.0,
                    900.0 + 3200.0 * depth,
                    0.55,
                    0.35 + 0.4 * depth,
                );
                out[0] = Some(Layer {
                    attack: 0.18,
                    pan: Some((side(i) + side(j)) / 2.0),
                    ..whoosh
                });
            }
            Shot::Collision(None) => pair(
                None,
                [
                    burst(Pass::High, 0.7, 3500.0, 3500.0, 1.8, 0.6),
                    tone(Wave::Triangle, 420.0, 300.0, 0.6, 0.25),
                ],
            ),
            Shot::Collision(Some([i, j])) => pair(
                Some((side(i) + side(j)) / 2.0),
                match (i, j) {
                    (0, 1) => [
                        Layer {
                            bend: 0.25,
                            ..tone(Wave::Sine, 190.0, 70.0, 0.5, 0.9)
                        },
                        burst(Pass::Low, 1.0, 2500.0, 2500.0, 0.03, 0.4),
                    ],
                    (0, 2) => [
                        burst(Pass::High, 0.7, 1200.0, 1200.0, 0.22, 0.55),
                        tone(Wave::Triangle, 200.0, 170.0, 0.12, 0.45),
                    ],
                    _ => [
                        burst(Pass::Band, 9.0, 2600.0, 2600.0, 0.07, 0.8),
                        tone(Wave::Square, 1750.0, 1750.0, 0.05, 0.35),
                    ],
                },
            ),
            Shot::Escape(body) => {
                let bodies = body.map_or(0..3, |b| b..b + 1);
                for (k, body) in bodies.enumerate() {
                    let at = |layer: Layer| {
                        Some(Layer {
                            delay: 0.12 * k as f32,
                            pan: Some(side(body)),
                            ..layer
                        })
                    };
                    out[2 * k] = at(Layer {
                        bend: 1.2,
                        ..tone(Wave::Sine, 950.0 - 120.0 * k as f32, 110.0, 1.3, 0.45)
                    });
                    out[2 * k + 1] = at(Layer {
                        attack: 0.05,
                        ..burst(Pass::Band, 2.0, 2400.0, 300.0, 1.0, 0.12)
                    });
                }
            }
            Shot::Syzygy(body) => pair(
                Some(side(body)),
                [
                    tone(Wave::Sine, 1350.0, 1350.0, 0.06, 0.55),
                    tone(Wave::Sine, 2650.0, 2650.0, 0.035, 0.25),
                ],
            ),
        }
        out
    }
}

/// How low a layer dies to.
const FLOOR: f32 = 1e-4;
/// The seconds from the tick that passes an event to its sound.
const LATENCY: f32 = 0.005;

#[derive(Clone, Copy, Debug)]
struct Playing {
    layer: Layer,
    /// The blocks before it begins, and those played.
    wait: u32,
    blocks: u32,
    gain: [f32; 2],
    phase: f32,
    filter: Filter,
    /// Where a burst reads the noise.
    noise: usize,
    /// The amplitude and the cycles a frame at the last block's end.
    last: [f32; 2],
}

impl Layer {
    /// The frequency `t` seconds in.
    fn hz(&self, t: f32) -> f32 {
        self.from * libm::powf(self.to / self.from, (t / self.bend).min(1.0))
    }

    fn amplitude(&self, t: f32) -> f32 {
        if t < self.attack {
            return self.peak * t / self.attack;
        }
        let u = ((t - self.attack) / (self.length - self.attack)).min(1.0);
        self.peak * libm::powf(FLOOR / self.peak, u)
    }
}

/// The shots playing.
pub struct Shots {
    playing: Vec<Playing>,
    random: Random,
    /// How many shots were fired.
    pub fired: u32,
}

/// The layers that sound at once: ten triple ejections; a layer past them is dropped.
const MOST: usize = 60;

impl Shots {
    pub fn new(random: Random) -> Self {
        Shots {
            playing: Vec::with_capacity(MOST),
            random,
            fired: 0,
        }
    }

    pub fn fire(&mut self, shot: Shot, level: f32, rate: f32, dt: f32) {
        self.fired += 1;
        for layer in shot.layers().into_iter().flatten() {
            if self.playing.len() == MOST {
                return;
            }
            let noise = match layer.source {
                Source::Burst(..) => (self.random.draw() * f64::from(rate)) as usize,
                Source::Tone(_) => 0,
            };
            self.playing.push(Playing {
                layer,
                wait: libm::roundf((LATENCY + layer.delay) / dt) as u32,
                blocks: 0,
                gain: layer
                    .pan
                    .map_or([level; 2], |p| panned(p).map(|g| g * level)),
                phase: 0.0,
                filter: Filter::default(),
                noise,
                last: [layer.amplitude(0.0), layer.hz(0.0) / rate],
            });
        }
    }

    pub fn render(
        &mut self,
        waves: &Waves,
        noise: &[f32],
        rate: f32,
        dt: f32,
        out: &mut [Mono; 2],
    ) {
        for p in &mut self.playing {
            if p.wait > 0 {
                p.wait -= 1;
                continue;
            }
            p.blocks += 1;
            let t = p.blocks as f32 * dt;
            let hz = p.layer.hz(t);
            let [a0, s0] = p.last;
            let [a1, s1] = [p.layer.amplitude(t), hz / rate];
            p.last = [a1, s1];
            let mut x = [0.0f32; BLOCK];
            match p.layer.source {
                Source::Tone(wave) => {
                    let reading = waves.table(waves.index(wave)).at(hz, rate);
                    for (i, x) in x.iter_mut().enumerate() {
                        *x = reading.sample(p.phase);
                        p.phase = wrap(p.phase + s0 + (s1 - s0) * along(i));
                    }
                }
                Source::Burst(pass, q) => {
                    p.filter.tune(pass, hz, q, rate);
                    for x in &mut x {
                        *x = p.filter.run(noise[p.noise % noise.len()]);
                        p.noise += 1;
                    }
                }
            }
            for (i, x) in x.iter().enumerate() {
                let y = x * (a0 + (a1 - a0) * along(i));
                out[0][i] += y * p.gain[0];
                out[1][i] += y * p.gain[1];
            }
        }
        self.playing
            .retain(|p| p.blocks as f32 * dt < p.layer.length);
    }

    pub fn silent(&self) -> bool {
        self.playing.is_empty()
    }
}
