//! `engine::field::Marcher`: the CPU march one sample at a time, for a caller with no worker threads.
//!
//! **The criterion, written before the run:** on the app's zero view (the latent chart `z_α × z_β`, `z₀` at the
//! origin, horizon 50) at 8 × 8 samples, the samples asked for one at a time in reverse index order and stored at
//! their own index give, for every sample, the outcome and the record `Cpu`'s `stored` gives, equal field for field,
//! and the same read side values. No tolerance: the two run the same code.
//!
//! **Control:** two samples stored at each other's index fail it, naming the index.
//!
//! **The one march** (below `marcher_samples_are_the_cpus`). The criterion, written before the run: for every pair of
//! the 16 (regularisation × stepper), every escape rule, with the stop-on-escape option on the default rule, with and
//! without the word, a 3 × 3 field at horizon 8 hashes (FNV-1a over the outcomes and the three record buffers) to the
//! value [`HELD`] holds, the one loop's records, and the same hash comes out
//! - of the slots advanced whole, by a prime count, and by 1 step a call (on the default rule and word);
//! - of lanes on the calling thread, on 1 worker and on 3;
//! - of a batch cancelled part-way and advanced again to its end.
//!
//! No tolerance. **Controls:** a hash of `HELD` with one bit flipped, and two slots swapped between calls, fail it.
//!
//! The held hashes move only where a stored field moves by design (the one march's guard 3): re-blessing them names the
//! fields. Against the wrapper's march, the ticks, the closure registers, and under `none` Welford, `θ̃`, `saturated`
//! and the escape registers moved.

use engine::contract::sim_config::{EscapeRule, Integrator, Regularisation, Stepper};
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{
    Batch, Cancel, Cpu, Dispatch, FieldBackend, Lanes, Marcher, Poll, SlotBuffers, Stored,
};
use engine::first_slice::Quad;
use engine::pool::Pool;
use kernel::chart::Latent;
use std::num::NonZeroUsize;
use validation::negative_control;

const SIZE: [usize; 2] = [8, 8];

fn zero_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(50.0),
        ..quad.sim_key()
    }
}

/// The records `Marcher` gives, asked for in reverse order, and stored at `place(i)` for sample `i`.
fn by_marcher(place: impl Fn(usize) -> usize) -> Stored {
    let sim = zero_view();
    let marcher = Marcher::new(&sim, SIZE, true).expect("the march");
    let n = marcher.len();
    let mut slots = vec![None; n];
    for i in (0..n).rev() {
        slots[place(i)] = Some(marcher.sample(i).expect("a sample"));
    }
    let (outcomes, records) = slots.into_iter().map(|s| s.expect("every slot")).unzip();
    marcher.stored(outcomes, records).expect("the field")
}

fn check(got: &Stored, want: &Stored) {
    assert_eq!(got.read, want.read, "the read side's values differ");
    for i in 0..want.records.len() {
        assert_eq!(
            got.field.outcomes[i], want.field.outcomes[i],
            "sample {i}'s outcome differs from Cpu's"
        );
        assert!(
            got.records[i] == want.records[i],
            "sample {i}'s record differs from Cpu's"
        );
    }
}

fn cpu() -> Stored {
    Cpu.stored(&zero_view(), SIZE).expect("the CPU field")
}

#[test]
fn marcher_samples_are_the_cpus() {
    check(&by_marcher(|i| i), &cpu());
}

negative_control!(
    marcher_samples_are_the_cpus,
    "two samples stored at each other's index",
    expected = "differs from Cpu's",
    check(
        &by_marcher(|i| match i {
            0 => 63,
            63 => 0,
            i => i,
        }),
        &cpu()
    )
);

/// The hash of every pair, rule, stop option and word at 3 × 3, horizon 8, from the one loop:
/// `(regularisation, stepper, rule, stop_on_escape, word, hash)`.
#[rustfmt::skip]
const HELD: [(&str, &str, &str, bool, bool, u64); 192] = [
    ("None", "Kdk", "Fewbody", false, false, 0xd3a8edcb9a21496d),
    ("None", "Kdk", "Fewbody", false, true, 0x834ad1a87ac40fd4),
    ("None", "Kdk", "Closure", false, false, 0xf4c85255858a10f1),
    ("None", "Kdk", "Closure", false, true, 0xc013958d52181544),
    ("None", "Kdk", "EnergyFloor", false, false, 0x95580808f556f611),
    ("None", "Kdk", "EnergyFloor", false, true, 0x74be5e3a7a671134),
    ("None", "Kdk", "DistanceFloor", false, false, 0x95580808f556f611),
    ("None", "Kdk", "DistanceFloor", false, true, 0x74be5e3a7a671134),
    ("None", "Kdk", "Chazy", false, false, 0xd3a8edcb9a21496d),
    ("None", "Kdk", "Chazy", false, true, 0x834ad1a87ac40fd4),
    ("None", "Kdk", "Fewbody", true, false, 0xd3a8edcb9a21496d),
    ("None", "Kdk", "Fewbody", true, true, 0x834ad1a87ac40fd4),
    ("None", "Yoshida4", "Fewbody", false, false, 0xea946fbfdc122de4),
    ("None", "Yoshida4", "Fewbody", false, true, 0x931c7d50ddf7ffb3),
    ("None", "Yoshida4", "Closure", false, false, 0xdaf4bc45b086767c),
    ("None", "Yoshida4", "Closure", false, true, 0x23618303f5f6b003),
    ("None", "Yoshida4", "EnergyFloor", false, false, 0x5492c4eb2ab699cf),
    ("None", "Yoshida4", "EnergyFloor", false, true, 0x0a6387b055cd10cc),
    ("None", "Yoshida4", "DistanceFloor", false, false, 0x5492c4eb2ab699cf),
    ("None", "Yoshida4", "DistanceFloor", false, true, 0x0a6387b055cd10cc),
    ("None", "Yoshida4", "Chazy", false, false, 0xea946fbfdc122de4),
    ("None", "Yoshida4", "Chazy", false, true, 0x931c7d50ddf7ffb3),
    ("None", "Yoshida4", "Fewbody", true, false, 0xea946fbfdc122de4),
    ("None", "Yoshida4", "Fewbody", true, true, 0x931c7d50ddf7ffb3),
    ("None", "Yoshida6", "Fewbody", false, false, 0xac27930b7551976b),
    ("None", "Yoshida6", "Fewbody", false, true, 0x1a3ca61de9316d41),
    ("None", "Yoshida6", "Closure", false, false, 0x2566c8977bcc979d),
    ("None", "Yoshida6", "Closure", false, true, 0xd5e0a6c15b793707),
    ("None", "Yoshida6", "EnergyFloor", false, false, 0xc3a17ab297b02bf0),
    ("None", "Yoshida6", "EnergyFloor", false, true, 0xc17d8bb26a96d7a6),
    ("None", "Yoshida6", "DistanceFloor", false, false, 0xc3a17ab297b02bf0),
    ("None", "Yoshida6", "DistanceFloor", false, true, 0xc17d8bb26a96d7a6),
    ("None", "Yoshida6", "Chazy", false, false, 0xac27930b7551976b),
    ("None", "Yoshida6", "Chazy", false, true, 0x1a3ca61de9316d41),
    ("None", "Yoshida6", "Fewbody", true, false, 0xac27930b7551976b),
    ("None", "Yoshida6", "Fewbody", true, true, 0x1a3ca61de9316d41),
    ("None", "Rk4", "Fewbody", false, false, 0x5c0d310f60844b91),
    ("None", "Rk4", "Fewbody", false, true, 0x83edc0c590ec0123),
    ("None", "Rk4", "Closure", false, false, 0x3ef7da794bf51e28),
    ("None", "Rk4", "Closure", false, true, 0x12cf471fb3063686),
    ("None", "Rk4", "EnergyFloor", false, false, 0xeb20003b98b5a63e),
    ("None", "Rk4", "EnergyFloor", false, true, 0x4a4a47c1429fef3c),
    ("None", "Rk4", "DistanceFloor", false, false, 0xeb20003b98b5a63e),
    ("None", "Rk4", "DistanceFloor", false, true, 0x4a4a47c1429fef3c),
    ("None", "Rk4", "Chazy", false, false, 0x5c0d310f60844b91),
    ("None", "Rk4", "Chazy", false, true, 0x83edc0c590ec0123),
    ("None", "Rk4", "Fewbody", true, false, 0x5c0d310f60844b91),
    ("None", "Rk4", "Fewbody", true, true, 0x83edc0c590ec0123),
    ("AarsethZare", "Kdk", "Fewbody", false, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "Fewbody", false, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Kdk", "Closure", false, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "Closure", false, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Kdk", "EnergyFloor", false, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "EnergyFloor", false, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Kdk", "DistanceFloor", false, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "DistanceFloor", false, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Kdk", "Chazy", false, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "Chazy", false, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Kdk", "Fewbody", true, false, 0xf0842c3eeecdcac9),
    ("AarsethZare", "Kdk", "Fewbody", true, true, 0xcb5bfc346da670af),
    ("AarsethZare", "Yoshida4", "Fewbody", false, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "Fewbody", false, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida4", "Closure", false, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "Closure", false, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida4", "EnergyFloor", false, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "EnergyFloor", false, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida4", "DistanceFloor", false, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "DistanceFloor", false, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida4", "Chazy", false, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "Chazy", false, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida4", "Fewbody", true, false, 0x3aa55a370c79049d),
    ("AarsethZare", "Yoshida4", "Fewbody", true, true, 0x95a406f6c4349883),
    ("AarsethZare", "Yoshida6", "Fewbody", false, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "Fewbody", false, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Yoshida6", "Closure", false, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "Closure", false, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Yoshida6", "EnergyFloor", false, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "EnergyFloor", false, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Yoshida6", "DistanceFloor", false, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "DistanceFloor", false, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Yoshida6", "Chazy", false, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "Chazy", false, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Yoshida6", "Fewbody", true, false, 0x93e6e3e7595ef35b),
    ("AarsethZare", "Yoshida6", "Fewbody", true, true, 0x4f83e25653f7ad9d),
    ("AarsethZare", "Rk4", "Fewbody", false, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "Fewbody", false, true, 0x98e1b3f6a6d025ca),
    ("AarsethZare", "Rk4", "Closure", false, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "Closure", false, true, 0x98e1b3f6a6d025ca),
    ("AarsethZare", "Rk4", "EnergyFloor", false, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "EnergyFloor", false, true, 0x98e1b3f6a6d025ca),
    ("AarsethZare", "Rk4", "DistanceFloor", false, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "DistanceFloor", false, true, 0x98e1b3f6a6d025ca),
    ("AarsethZare", "Rk4", "Chazy", false, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "Chazy", false, true, 0x98e1b3f6a6d025ca),
    ("AarsethZare", "Rk4", "Fewbody", true, false, 0x65c6b4c9ab8941c8),
    ("AarsethZare", "Rk4", "Fewbody", true, true, 0x98e1b3f6a6d025ca),
    ("Heggie", "Kdk", "Fewbody", false, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "Fewbody", false, true, 0xb1499d61dcfb544b),
    ("Heggie", "Kdk", "Closure", false, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "Closure", false, true, 0xb1499d61dcfb544b),
    ("Heggie", "Kdk", "EnergyFloor", false, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "EnergyFloor", false, true, 0xb1499d61dcfb544b),
    ("Heggie", "Kdk", "DistanceFloor", false, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "DistanceFloor", false, true, 0xb1499d61dcfb544b),
    ("Heggie", "Kdk", "Chazy", false, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "Chazy", false, true, 0xb1499d61dcfb544b),
    ("Heggie", "Kdk", "Fewbody", true, false, 0x35969ef428572dfd),
    ("Heggie", "Kdk", "Fewbody", true, true, 0xb1499d61dcfb544b),
    ("Heggie", "Yoshida4", "Fewbody", false, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "Fewbody", false, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida4", "Closure", false, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "Closure", false, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida4", "EnergyFloor", false, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "EnergyFloor", false, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida4", "DistanceFloor", false, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "DistanceFloor", false, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida4", "Chazy", false, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "Chazy", false, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida4", "Fewbody", true, false, 0x60396c9e160baeca),
    ("Heggie", "Yoshida4", "Fewbody", true, true, 0x19b542246f79ba2c),
    ("Heggie", "Yoshida6", "Fewbody", false, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "Fewbody", false, true, 0xc551bd659cec6e27),
    ("Heggie", "Yoshida6", "Closure", false, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "Closure", false, true, 0xc551bd659cec6e27),
    ("Heggie", "Yoshida6", "EnergyFloor", false, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "EnergyFloor", false, true, 0xc551bd659cec6e27),
    ("Heggie", "Yoshida6", "DistanceFloor", false, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "DistanceFloor", false, true, 0xc551bd659cec6e27),
    ("Heggie", "Yoshida6", "Chazy", false, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "Chazy", false, true, 0xc551bd659cec6e27),
    ("Heggie", "Yoshida6", "Fewbody", true, false, 0x1422773754cba37a),
    ("Heggie", "Yoshida6", "Fewbody", true, true, 0xc551bd659cec6e27),
    ("Heggie", "Rk4", "Fewbody", false, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "Fewbody", false, true, 0x87bd63827bfa32ff),
    ("Heggie", "Rk4", "Closure", false, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "Closure", false, true, 0x87bd63827bfa32ff),
    ("Heggie", "Rk4", "EnergyFloor", false, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "EnergyFloor", false, true, 0x87bd63827bfa32ff),
    ("Heggie", "Rk4", "DistanceFloor", false, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "DistanceFloor", false, true, 0x87bd63827bfa32ff),
    ("Heggie", "Rk4", "Chazy", false, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "Chazy", false, true, 0x87bd63827bfa32ff),
    ("Heggie", "Rk4", "Fewbody", true, false, 0x69f19f09c9e4baa5),
    ("Heggie", "Rk4", "Fewbody", true, true, 0x87bd63827bfa32ff),
    ("LogH", "Kdk", "Fewbody", false, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "Fewbody", false, true, 0x314f9646beb8dd36),
    ("LogH", "Kdk", "Closure", false, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "Closure", false, true, 0x314f9646beb8dd36),
    ("LogH", "Kdk", "EnergyFloor", false, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "EnergyFloor", false, true, 0x314f9646beb8dd36),
    ("LogH", "Kdk", "DistanceFloor", false, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "DistanceFloor", false, true, 0x314f9646beb8dd36),
    ("LogH", "Kdk", "Chazy", false, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "Chazy", false, true, 0x314f9646beb8dd36),
    ("LogH", "Kdk", "Fewbody", true, false, 0xae9edaecf17fbffc),
    ("LogH", "Kdk", "Fewbody", true, true, 0x314f9646beb8dd36),
    ("LogH", "Yoshida4", "Fewbody", false, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "Fewbody", false, true, 0xee53012e1482abda),
    ("LogH", "Yoshida4", "Closure", false, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "Closure", false, true, 0xee53012e1482abda),
    ("LogH", "Yoshida4", "EnergyFloor", false, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "EnergyFloor", false, true, 0xee53012e1482abda),
    ("LogH", "Yoshida4", "DistanceFloor", false, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "DistanceFloor", false, true, 0xee53012e1482abda),
    ("LogH", "Yoshida4", "Chazy", false, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "Chazy", false, true, 0xee53012e1482abda),
    ("LogH", "Yoshida4", "Fewbody", true, false, 0x2679885e8f7c0204),
    ("LogH", "Yoshida4", "Fewbody", true, true, 0xee53012e1482abda),
    ("LogH", "Yoshida6", "Fewbody", false, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "Fewbody", false, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Yoshida6", "Closure", false, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "Closure", false, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Yoshida6", "EnergyFloor", false, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "EnergyFloor", false, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Yoshida6", "DistanceFloor", false, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "DistanceFloor", false, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Yoshida6", "Chazy", false, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "Chazy", false, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Yoshida6", "Fewbody", true, false, 0x481b901fb8044ce5),
    ("LogH", "Yoshida6", "Fewbody", true, true, 0x37bcf5a21b7f92ef),
    ("LogH", "Rk4", "Fewbody", false, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "Fewbody", false, true, 0xb339500be80967f5),
    ("LogH", "Rk4", "Closure", false, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "Closure", false, true, 0xb339500be80967f5),
    ("LogH", "Rk4", "EnergyFloor", false, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "EnergyFloor", false, true, 0xb339500be80967f5),
    ("LogH", "Rk4", "DistanceFloor", false, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "DistanceFloor", false, true, 0xb339500be80967f5),
    ("LogH", "Rk4", "Chazy", false, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "Chazy", false, true, 0xb339500be80967f5),
    ("LogH", "Rk4", "Fewbody", true, false, 0xe9f37050120d6693),
    ("LogH", "Rk4", "Fewbody", true, true, 0xb339500be80967f5),
];

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn view(reg: Regularisation, step: Stepper, rule: EscapeRule, stop: bool) -> SimConfig {
    let mut sim = zero_view();
    sim.horizon = Horizon::at(8.0);
    sim.integrator = Integrator {
        regularisation: reg,
        stepper: step,
    };
    sim.escape.rule = rule;
    sim.escape.stop_on_escape = stop;
    sim
}

fn hash(stored: &Stored) -> u64 {
    let b = stored.bytes();
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for o in &stored.field.outcomes {
        h = fnv(h, &o.state.to_le_bytes());
        h = fnv(h, &o.detail.to_le_bytes());
    }
    h = fnv(h, &b.simstate);
    h = fnv(h, &b.word);
    fnv(h, &b.ic)
}

const SMALL: [usize; 2] = [3, 3];

/// The field of `sim` with its slots advanced `work` steps a call on `lanes`; `between` runs after each call.
fn by_calls(
    sim: &SimConfig,
    word: bool,
    lanes: &Lanes<'_>,
    work: u32,
    mut between: impl FnMut(&SlotBuffers, u32),
) -> Stored {
    let marcher = Marcher::new(sim, SMALL, word).expect("the march");
    let slots = SlotBuffers::new(marcher.len(), marcher.len());
    let batch = Batch {
        marcher: &marcher,
        cancel: None,
    };
    let mut calls = 0;
    while lanes.advance(&batch, &slots, work).expect("a call") != Poll::Done {
        calls += 1;
        between(&slots, calls);
    }
    let (outcomes, records) = slots.into_samples().into_iter().unzip();
    marcher.stored(outcomes, records).expect("the field")
}

fn each_case(mut f: impl FnMut(&SimConfig, bool, u64, &str)) {
    for (reg, step, rule, stop, word, want) in HELD {
        let find = |name: &str, all: &[Regularisation]| {
            all.iter().copied().find(|r| format!("{r:?}") == name)
        };
        let reg = find(reg, &Regularisation::ALL).expect("a regularisation");
        let step = Stepper::ALL
            .into_iter()
            .find(|s| format!("{s:?}") == step)
            .expect("a stepper");
        let rule = EscapeRule::ALL
            .into_iter()
            .find(|r| format!("{r:?}") == rule)
            .expect("a rule");
        let label = format!("{reg:?} {step:?} {rule:?} stop={stop} word={word}");
        f(&view(reg, step, rule, stop), word, want, &label);
    }
}

fn on_one_thread() -> Lanes<'static> {
    Lanes::inline()
}

fn mismatches(work: u32) -> Vec<String> {
    let mut bad = Vec::new();
    each_case(|sim, word, want, label| {
        let got = hash(&by_calls(sim, word, &on_one_thread(), work, |_, _| {}));
        if got != want {
            bad.push(format!("{label}: {got:016x} against {want:016x}"));
        }
    });
    bad
}

#[test]
fn the_march_is_held_whole_and_by_a_prime_count() {
    for work in [u32::MAX, 13] {
        let bad = mismatches(work);
        assert!(
            bad.is_empty(),
            "{} of 192 differ from the held hashes at {work} steps a call: {bad:#?}",
            bad.len()
        );
    }
}

negative_control!(
    the_march_is_held_whole_and_by_a_prime_count,
    "two slots swapped between 13-step calls",
    expected = "differs from the held hash",
    {
        let want = HELD
            .iter()
            .find(|m| (m.0, m.1, m.2, m.3, m.4) == ("Heggie", "Rk4", "Fewbody", false, true))
            .expect("a row")
            .5;
        let sim = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let got = hash(&by_calls(
            &sim,
            true,
            &Lanes::inline(),
            13,
            |slots, calls| {
                if calls == 3 {
                    slots.swap(0, 1);
                }
            },
        ));
        assert_eq!(got, want, "differs from the held hash");
    }
);

#[test]
fn one_step_a_call_is_held() {
    for reg in Regularisation::ALL {
        for step in Stepper::ALL {
            let sim = view(reg, step, EscapeRule::Fewbody, false);
            let want = HELD
                .iter()
                .find(|m| {
                    (m.0, m.1, m.2, m.3, m.4)
                        == (
                            &*format!("{reg:?}"),
                            &*format!("{step:?}"),
                            "Fewbody",
                            false,
                            true,
                        )
                })
                .expect("a row")
                .5;
            let got = hash(&by_calls(&sim, true, &on_one_thread(), 1, |_, _| {}));
            assert_eq!(got, want, "{reg:?} {step:?} at 1 step a call");
        }
    }
}

negative_control!(
    one_step_a_call_is_held,
    "two slots swapped between calls",
    expected = "differs from the whole march",
    {
        let sim = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let whole = hash(&by_calls(&sim, true, &Lanes::inline(), u32::MAX, |_, _| {}));
        let swapped = hash(&by_calls(
            &sim,
            true,
            &Lanes::inline(),
            1,
            |slots, calls| {
                if calls == 3 {
                    slots.swap(0, 1);
                }
            },
        ));
        assert_eq!(swapped, whole, "differs from the whole march");
    }
);

#[test]
fn workers_change_no_bit() {
    let sim = view(
        Regularisation::AarsethZare,
        Stepper::Yoshida4,
        EscapeRule::Closure,
        false,
    );
    let one = Pool::with_threads(NonZeroUsize::new(1).unwrap()).expect("a pool");
    let three = Pool::with_threads(NonZeroUsize::new(3).unwrap()).expect("a pool");
    let inline = hash(&by_calls(&sim, true, &Lanes::inline(), 97, |_, _| {}));
    let on_one = hash(&by_calls(&sim, true, &Lanes::on(&one), 97, |_, _| {}));
    let on_three = hash(&by_calls(&sim, true, &Lanes::on(&three), 97, |_, _| {}));
    assert_eq!(
        (inline, on_one),
        (on_three, on_three),
        "1 against 3 workers"
    );
}

negative_control!(
    workers_change_no_bit,
    "a different occupant",
    expected = "1 against 3 workers",
    {
        let a = view(
            Regularisation::AarsethZare,
            Stepper::Yoshida4,
            EscapeRule::Closure,
            false,
        );
        let b = view(
            Regularisation::Heggie,
            Stepper::Kdk,
            EscapeRule::Closure,
            false,
        );
        let ha = hash(&by_calls(&a, true, &Lanes::inline(), 97, |_, _| {}));
        let hb = hash(&by_calls(&b, true, &Lanes::inline(), 97, |_, _| {}));
        assert_eq!((ha, ha), (hb, hb), "1 against 3 workers");
    }
);

#[test]
fn a_cancelled_batch_goes_on_where_it_stopped() {
    let sim = view(
        Regularisation::LogH,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let whole = hash(&by_calls(&sim, true, &Lanes::inline(), u32::MAX, |_, _| {}));
    let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
    let slots = SlotBuffers::new(marcher.len(), marcher.len());
    let lanes = Lanes::inline();
    let live = Batch {
        marcher: &marcher,
        cancel: None,
    };
    assert_eq!(
        lanes.advance(&live, &slots, 50).expect("a call"),
        Poll::More
    );
    let cancel = Cancel::new();
    cancel.set();
    let stopped = Batch {
        marcher: &marcher,
        cancel: Some(&cancel),
    };
    let before = slots.settled();
    assert_eq!(
        lanes.advance(&stopped, &slots, u32::MAX).expect("a call"),
        Poll::More,
        "a cancelled call is not done"
    );
    assert_eq!(before, slots.settled(), "a cancelled call advanced a slot");
    while lanes.advance(&live, &slots, 50).expect("a call") != Poll::Done {}
    let (outcomes, records) = slots.into_samples().into_iter().unzip();
    let resumed = hash(&marcher.stored(outcomes, records).expect("the field"));
    assert_eq!(
        resumed, whole,
        "cancel and resume differs from the whole march"
    );
}

negative_control!(
    a_cancelled_batch_goes_on_where_it_stopped,
    "a cancelled call that still advances",
    expected = "a cancelled call advanced a slot",
    {
        let sim = view(
            Regularisation::LogH,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
        let slots = SlotBuffers::new(marcher.len(), marcher.len());
        let live = Batch {
            marcher: &marcher,
            cancel: None,
        };
        let before = slots.settled();
        Lanes::inline()
            .advance(&live, &slots, u32::MAX)
            .expect("a call");
        assert_eq!(before, slots.settled(), "a cancelled call advanced a slot");
    }
);

// **The column march** (`SlotBuffers::want`, `Slot::want`): one march to the top, stopping on the rows asked for, each
// row's record what a march to that row stores.
//
// **The criterion, written before the run:** for every sample of a 3 × 3 field at horizon 8, with the word, the record
// and the outcome on each of a set of rows (the first boundaries, a few between, the one before the top and the top)
// equal, field for field, those of a render whose march ends on that row: `Marcher::with_top(row)`, and for the
// regularised occupant also the render whose horizon is that row's time (`row·Δ_sync`), which the two agree on. The
// rows are taken in one march, advanced by a prime count of steps a call through `Lanes`, and again in one call, and the
// two give the same records. No tolerance. The unregularised arm is the same under `Regularisation::None`, whose rows
// are macro-steps. **Controls:** a row read one boundary off; a row re-integrated at a horizon past 65.535, where
// `dt_macro` has changed.
//
// The word's column (`time_column_matches_playhead_word`): a sample is found, scanning an 8 × 8 field at horizon 50, whose
// word at some row is longer than at the top, a later crossing having cancelled symbols, so that no row's word is a
// prefix of the top's; its rows hold. **Control:** a row reading the column's final word.

/// A column: each row's grid point, outcome and record.
type Column = Vec<(u32, engine::field::Outcome, engine::field::Record)>;

fn rows_of(top: u32) -> Vec<u32> {
    let mut rows: Vec<u32> = [0, 1, 2, 3, 5, 8, 13, 21]
        .into_iter()
        .chain([top / 4, top / 2, top.saturating_sub(1), top])
        .filter(|&r| r <= top)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows
}

/// Sample `i`'s rows from one march of `sim`'s field, `work` steps a call.
fn column_rows(sim: &SimConfig, size: [usize; 2], i: usize, rows: &[u32], work: u32) -> Column {
    let marcher = Marcher::new(sim, size, true).expect("the march");
    let slots = SlotBuffers::new(1, 1);
    let (slot, descriptor) = marcher.begin(i, 0).expect("a slot");
    slots.put(0, slot, descriptor);
    slots.want(0, rows).expect("the rows");
    let batch = Batch {
        marcher: &marcher,
        cancel: None,
    };
    while Lanes::inline()
        .advance(&batch, &slots, work)
        .expect("a call")
        != Poll::Done
    {}
    slots.take(0)
}

fn render_at(
    sim: &SimConfig,
    size: [usize; 2],
    i: usize,
    row: u32,
) -> (engine::field::Outcome, engine::field::Record) {
    Marcher::new(sim, size, true)
        .expect("the march")
        .with_top(row)
        .sample(i)
        .expect("a render")
}

/// Every row of every sample's column against the render ending on it: how many rows differ, naming the first.
fn column_mismatches(sim: &SimConfig, other: Option<&SimConfig>, shift: u32) -> Vec<String> {
    let top = Marcher::new(sim, SMALL, true).expect("the march").top();
    let rows = rows_of(top);
    let mut bad = Vec::new();
    for i in 0..SMALL[0] * SMALL[1] {
        let whole = column_rows(sim, SMALL, i, &rows, u32::MAX);
        let by_primes = column_rows(sim, SMALL, i, &rows, 13);
        if whole != by_primes {
            bad.push(format!(
                "sample {i}: the column differs by the count of steps a call"
            ));
        }
        for (row, outcome, record) in &whole {
            let at = (row + shift).min(top);
            let want = render_at(other.unwrap_or(sim), SMALL, i, at);
            if (*outcome, *record) != want {
                bad.push(format!(
                    "sample {i}, row {row}: differs from the render ending on {at}"
                ));
            }
        }
    }
    bad
}

#[test]
fn time_column_matches_playhead() {
    let sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let bad = column_mismatches(&sim, None, 0);
    assert!(
        bad.is_empty(),
        "{} rows differ: {:#?}",
        bad.len(),
        &bad[..bad.len().min(6)]
    );
    // The render whose horizon is the row's time is the render ending on the row.
    let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
    let top = marcher.top();
    let delta = f64::from(kernel::regularisation::sync::delta_sync::<f32>());
    // A horizon under the escape window (0.4) is refused, so the earliest rows have no render of their own to name.
    for row in rows_of(top)
        .into_iter()
        .filter(|&r| f64::from(r) * delta >= 0.5)
    {
        let mut at = sim.clone();
        at.horizon = Horizon {
            t: f64::from(row) * delta,
            ..sim.horizon.clone()
        };
        let by_horizon = Marcher::new(&at, SMALL, true).expect("the march");
        assert_eq!(
            by_horizon.top(),
            row,
            "the horizon of row {row}'s time does not target it"
        );
        for i in 0..SMALL[0] * SMALL[1] {
            assert_eq!(
                by_horizon.sample(i).expect("a render"),
                render_at(&sim, SMALL, i, row),
                "sample {i}: the render at row {row}'s time is not the render ending on it"
            );
        }
    }
}

negative_control!(
    time_column_matches_playhead,
    "a row read one boundary off",
    expected = "differs from the render ending on",
    {
        let sim = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let bad = column_mismatches(&sim, None, 1);
        assert!(
            bad.is_empty(),
            "{} rows differ from the render ending on the next: {bad:?}",
            bad.len()
        );
    }
);

// **The unregularised column** (`time_column_matches_playhead_unregularised`): the same criterion under
// `Regularisation::None`, whose rows are macro-steps of `dt_macro`. **Control:** each row read from a march whose horizon
// is 70, past 65.535, where `dt_macro` has changed and the grids differ.

#[test]
fn time_column_matches_playhead_unregularised() {
    let sim = view(
        Regularisation::None,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let bad = column_mismatches(&sim, None, 0);
    assert!(
        bad.is_empty(),
        "{} rows differ: {:#?}",
        bad.len(),
        &bad[..bad.len().min(6)]
    );
}

negative_control!(
    time_column_matches_playhead_unregularised,
    "rows read from a march at another horizon past 65.535",
    expected = "differs from the render ending on",
    {
        let sim = view(
            Regularisation::None,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let mut late = sim.clone();
        late.horizon = Horizon::at(70.0);
        let bad = column_mismatches(&sim, Some(&late), 0);
        assert!(
            bad.is_empty(),
            "{} rows differ from the render ending on the row: {bad:?}",
            bad.len()
        );
    }
);

// **The word's column** (`time_column_matches_playhead_word`): a sample is found, scanning an 8 × 8 field at horizon 50,
// whose word at some row is not a prefix of its word at the top, a later crossing having cancelled symbols; each of its
// rows is the word of the render ending there. **Control:** each row read as the column's final word, which fails on the
// cancelling sample.

const WORDY: [usize; 2] = [8, 8];

fn symbols(word: [u32; 4]) -> Vec<u32> {
    kernel::word::fgw_decode(word).collect()
}

/// The first sample of the 8 × 8 field whose column has a row whose word is not a prefix of the top's, and its rows.
fn cancelling_column(sim: &SimConfig) -> Option<(usize, Column)> {
    let top = Marcher::new(sim, WORDY, true).expect("the march").top();
    let rows = rows_of(top);
    for i in 0..WORDY[0] * WORDY[1] {
        let column = column_rows(sim, WORDY, i, &rows, u32::MAX);
        let last = symbols(column.last().expect("the top row").2.word);
        if column
            .iter()
            .any(|(_, _, r)| !last.starts_with(&symbols(r.word)))
        {
            return Some((i, column));
        }
    }
    None
}

fn word_rows_differ(sim: &SimConfig, read_final: bool) -> Vec<String> {
    let (i, column) =
        cancelling_column(sim).expect("a column whose later crossing cancels symbols");
    let final_word = column.last().expect("the top row").2.word;
    let mut bad = Vec::new();
    for (row, _, record) in &column {
        let want = render_at(sim, WORDY, i, *row).1.word;
        let got = if read_final { final_word } else { record.word };
        if got != want {
            bad.push(format!(
                "row {row}: the word differs from the render ending on it"
            ));
        }
    }
    bad
}

#[test]
fn time_column_matches_playhead_word() {
    let mut sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    sim.horizon = Horizon::at(50.0);
    let bad = word_rows_differ(&sim, false);
    assert!(bad.is_empty(), "{bad:?}");
}

negative_control!(
    time_column_matches_playhead_word,
    "a row reading the column's final word",
    expected = "the word differs from the render ending on it",
    {
        let mut sim = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        sim.horizon = Horizon::at(50.0);
        let bad = word_rows_differ(&sim, true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **The extension** (`time_extend_continues`, `Slot::raise_top`): a column marched to a lower top and then raised to the
// top of the horizon holds, on every row both reach, the one march to that top. Within `T = 65.535` the tick does not
// move, and the rows are that march's bit for bit. Past it the tick stretches to `T/65535`: the raise moves the held
// ticks to the new tick ([`engine::field::record::retick`]), and the rows hold the one march's states, words, counts and
// landing counts `n_land` bit for bit, their event ticks (`t_end_step`, `t_dmin_step`, `closure_step`) within one tick.
// **Control:** the raise taken across that line holding the old tick.

fn extended(
    low: &Marcher,
    to: &engine::field::record::Grid,
    i: usize,
    lo: &[u32],
    hi: &[u32],
) -> Result<Column, engine::field::ColumnRefused> {
    let slots = SlotBuffers::new(1, 1);
    let (slot, descriptor) = low.begin(i, 0).expect("a slot");
    slots.put(0, slot, descriptor);
    slots.want(0, lo).expect("the rows");
    let batch = Batch {
        marcher: low,
        cancel: None,
    };
    while Lanes::inline().advance(&batch, &slots, 13).expect("a call") != Poll::Done {}
    let mut got = slots.take(0);
    slots.raise_top(0, to)?;
    // The rows taken before the raise move with it, as a column's held entries do (`Column::retarget`).
    for (_, _, record) in got.iter_mut() {
        record.sim = engine::field::record::retick(record.sim, low.grid(), to);
    }
    slots.want(0, hi).expect("the rows");
    while Lanes::inline().advance(&batch, &slots, 13).expect("a call") != Poll::Done {}
    got.extend(slots.take(0));
    Ok(got)
}

/// A record's event ticks: `t_end_step`, `t_dmin_step`, `closure_step`.
fn event_ticks(r: &engine::field::Record) -> [u32; 3] {
    use kernel::payload::{tm_t_dmin_step, tm_t_end_step};
    [
        tm_t_end_step(r.sim.times),
        tm_t_dmin_step(r.sim.times),
        u32::from(r.sim.closure_step),
    ]
}

/// The largest distance in ticks between two records' event ticks.
fn tick_offset(x: &engine::field::Record, y: &engine::field::Record) -> u32 {
    let (tx, ty) = (event_ticks(x), event_ticks(y));
    tx.iter()
        .zip(&ty)
        .map(|(p, q)| p.abs_diff(*q))
        .max()
        .unwrap_or(0)
}

/// How one row of a raised column differs from the one march's, read at the one march's `read`: `None` where its
/// outcome, word, IC, states and counts are equal bit for bit, its `n_land` equal, and each event tick within `slack`.
fn row_differs(
    got: &(u32, engine::field::Outcome, engine::field::Record),
    want: &(u32, engine::field::Outcome, engine::field::Record),
    read: &kernel::payload::ReadParams,
    slack: u32,
) -> Option<String> {
    use kernel::payload::landings;
    let (row, a, x) = got;
    let (_, b, y) = want;
    if a != b || x.word != y.word || x.ic != y.ic {
        return Some(format!("row {row}: the outcome, word or IC differs"));
    }
    let (tx, ty) = (event_ticks(x), event_ticks(y));
    let off = tick_offset(x, y);
    if off > slack {
        return Some(format!(
            "row {row}: event ticks {tx:?} against {ty:?}, {off} apart, more than {slack}"
        ));
    }
    let n_land = |t: u32| landings(t, read.delta_sync, read.dt_macro);
    if n_land(tx[0]) != n_land(ty[0]) {
        return Some(format!(
            "row {row}: n_land {} against {}",
            n_land(tx[0]),
            n_land(ty[0])
        ));
    }
    let mut same = x.sim;
    same.times = y.sim.times;
    same.closure_step = y.sim.closure_step;
    (same != y.sim).then(|| format!("row {row}: a state or count differs"))
}

/// Each sample of `sim`'s field, raised to `long`'s horizon, against one march of `long`: the rows that differ. Where the
/// tick is unchanged the rows must be equal bit for bit; where it stretched, within [`row_differs`]'s one tick.
fn extension_differs(sim: &SimConfig, long: &SimConfig, hold_grid: bool) -> Vec<String> {
    let high = Marcher::new(long, SMALL, true).expect("the march");
    let low = Marcher::new(sim, SMALL, true).expect("the march");
    let (top_lo, top_hi) = (low.top(), high.top());
    let low = if hold_grid { low.with_top(top_lo) } else { low };
    let hold = high.grid();
    let slack = u32::from(low.grid().values.tick != hold.values.tick);
    let read = high.read();
    let lo = rows_of(top_lo);
    let hi: Vec<u32> = rows_of(top_hi)
        .into_iter()
        .filter(|&r| r > top_lo)
        .collect();
    let all: Vec<u32> = lo.iter().chain(&hi).copied().collect();
    let mut bad = Vec::new();
    let mut offsets = [0u32; 3];
    for i in 0..SMALL[0] * SMALL[1] {
        let to = if hold_grid {
            low.grid().with_top(top_hi)
        } else {
            *hold
        };
        let got = match extended(&low, &to, i, &lo, &hi) {
            Ok(g) => g,
            Err(e) => {
                bad.push(format!("sample {i}: the raise is refused: {e:?}"));
                continue;
            }
        };
        let want = column_rows(long, SMALL, i, &all, u32::MAX);
        if got.len() != want.len() {
            bad.push(format!(
                "sample {i}: {} rows against {}",
                got.len(),
                want.len()
            ));
            continue;
        }
        for (g, w) in got.iter().zip(&want) {
            offsets[tick_offset(&g.2, &w.2).min(2) as usize] += 1;
            if let Some(why) = row_differs(g, w, &read, slack) {
                bad.push(format!(
                    "sample {i}: the extension differs from the one march: {why}"
                ));
                break;
            }
        }
    }
    println!(
        "T {} → {}: rows with event ticks 0, 1 and 2+ apart from the one march: {offsets:?}",
        sim.horizon.t, long.horizon.t
    );
    bad
}

#[test]
fn time_extend_continues() {
    let mut long = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    long.horizon = Horizon::at(20.0);
    let sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let bad = extension_differs(&sim, &long, false);
    assert!(bad.is_empty(), "{bad:?}");

    // Across 65.535 the tick stretches: the raise goes on, its ticks moved.
    let sim = view(
        Regularisation::None,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let mut late = sim.clone();
    late.horizon = Horizon::at(70.0);
    let bad = extension_differs(&sim, &late, false);
    assert!(bad.is_empty(), "{bad:?}");
}

negative_control!(
    time_extend_continues,
    "the old tick held across the stretch",
    expected = "the extension differs from the one march",
    {
        let sim = view(
            Regularisation::None,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        let mut late = sim.clone();
        late.horizon = Horizon::at(70.0);
        let bad = extension_differs(&sim, &late, true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **Raising `T` from 50 to 100** (`raise_rescales_the_ticks`). The criterion, written before the run: for Heggie × RK4
// and `none` × RK4 on the 3 × 3 zero view, every sample's column marched to `T = 50` (tick 0.001) and raised to
// `T = 100` (tick `100/65535`) goes on with no restart, and on every row both reach holds the march to 100 from the
// start: states, words and counts bit for bit, `n_land` equal, `t_end_step`, `t_dmin_step` and `closure_step` within one
// tick. **Control:** the raise holding the old tick fails it.

fn raise_50_to_100(hold_tick: bool) -> Vec<String> {
    let mut bad = Vec::new();
    for reg in [Regularisation::Heggie, Regularisation::None] {
        let mut sim = view(reg, Stepper::Rk4, EscapeRule::Fewbody, false);
        sim.horizon = Horizon::at(50.0);
        let mut long = sim.clone();
        long.horizon = Horizon::at(100.0);
        bad.extend(
            extension_differs(&sim, &long, hold_tick)
                .into_iter()
                .map(|b| format!("{reg:?}: {b}")),
        );
    }
    bad
}

#[test]
fn raise_rescales_the_ticks() {
    let bad = raise_50_to_100(false);
    assert!(bad.is_empty(), "{bad:?}");
}

negative_control!(
    raise_rescales_the_ticks,
    "a raise that keeps the old tick",
    expected = "the extension differs from the one march",
    {
        let bad = raise_50_to_100(true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **A drag past the stretch** (`a_second_stretch_restarts_and_the_drag_stays_within_one_tick`). The criterion, written before the run:
// for Heggie × RK4 on the 3 × 3 zero view, each sample's column marched to `T = 50`, raised to 70 and then to 100 in
// steps of 0.5 (a drag sends one raise a frame) holds at row 400 the march to 100 from the start: states, words and counts
// bit for bit, event ticks within one tick. The first stretch keeps the column; a raise from an already stretched tick
// empties it. **Control:** the
// row reticked from each step's tick to the next, which floors at every step and drifts.

fn dragged(chain: bool) -> Vec<String> {
    use engine::field::record::retick;
    use engine::field::rows::{Column, Row};
    let at = |t: f64| {
        let mut s = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        s.horizon = Horizon::at(t);
        s
    };
    let mut ts = vec![50.0, 70.0];
    while ts[ts.len() - 1] < 100.0 {
        ts.push(ts[ts.len() - 1] + 0.5);
    }
    let marchers: Vec<Marcher> = ts
        .iter()
        .map(|&t| Marcher::new(&at(t), SMALL, true).expect("the march"))
        .collect();
    let last = marchers.last().expect("a march");
    let (row, read) = (marchers[0].top(), last.read());
    let mut bad = Vec::new();
    let mut offsets = [0u32; 3];
    for i in 0..SMALL[0] * SMALL[1] {
        let mut col = Column::new(i, KEEP);
        col.window(&[row]).expect("a window");
        while col.poll(&marchers[0], u32::MAX).expect("a poll") != Poll::Done {}
        let got = if chain {
            let Row::Ready(&(o, mut r)) = col.row(row) else {
                panic!("row {row} not held after the march");
            };
            for w in marchers.windows(2) {
                r.sim = retick(r.sim, w[0].grid(), w[1].grid());
            }
            (o, r)
        } else {
            for (n, m) in marchers.iter().enumerate().skip(1) {
                col.retarget(m);
                if n == 1 && col.store().is_empty() {
                    bad.push(format!("sample {i}: the first stretch dropped the column"));
                }
                if n == 2 && !col.store().is_empty() {
                    bad.push(format!("sample {i}: a second stretch kept the column"));
                }
            }
            col.window(&[row]).expect("a window");
            while col.poll(last, u32::MAX).expect("a poll") != Poll::Done {}
            let Row::Ready(&held) = col.row(row) else {
                panic!("row {row} not held after the drag");
            };
            held
        };
        let want = render_at(&at(100.0), SMALL, i, row);
        offsets[tick_offset(&got.1, &want.1).min(2) as usize] += 1;
        if let Some(why) = row_differs(&(row, got.0, got.1), &(row, want.0, want.1), &read, 1) {
            bad.push(format!(
                "sample {i}: the drag differs from the one march: {why}"
            ));
        }
    }
    println!("drag 50 → 70 → 100 by 0.5, chained {chain}: samples with event ticks 0, 1 and 2+ apart: {offsets:?}");
    bad
}

#[test]
fn a_second_stretch_restarts_and_the_drag_stays_within_one_tick() {
    let bad = dragged(false);
    assert!(bad.is_empty(), "{bad:?}");
}

negative_control!(
    a_second_stretch_restarts_and_the_drag_stays_within_one_tick,
    "each step reticked from the last",
    expected = "the drag differs from the one march",
    {
        let bad = dragged(true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **The refusals** (`time_column_refuses`): rows out of order, past the top, behind the march, or asked of a slot that
// has not begun are refused by name, and a refusal leaves the column as it was. **Control:** a row behind the march
// accepted.

fn refusals(accept_behind: bool) -> Vec<String> {
    let sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
    let top = marcher.top();
    let slots = SlotBuffers::new(1, 1);
    let mut bad = Vec::new();
    if slots.want(0, &[1]) != Err(engine::field::ColumnRefused::NotMarching) {
        bad.push("a slot that has not begun took rows".to_string());
    }
    let (slot, descriptor) = marcher.begin(0, 0).expect("a slot");
    slots.put(0, slot, descriptor);
    if slots.want(0, &[3, 3]) != Err(engine::field::ColumnRefused::Order) {
        bad.push("rows not distinct were taken".to_string());
    }
    if !matches!(
        slots.want(0, &[top + 1]),
        Err(engine::field::ColumnRefused::PastTop { .. })
    ) {
        bad.push("a row past the top was taken".to_string());
    }
    slots.want(0, &[5, 40]).expect("the rows");
    let batch = Batch {
        marcher: &marcher,
        cancel: None,
    };
    while Lanes::inline()
        .advance(&batch, &slots, u32::MAX)
        .expect("a call")
        != Poll::Done
    {}
    let behind = slots.want(0, &[3]);
    if accept_behind && behind.is_err() {
        bad.push("a row behind the march was refused".to_string());
    }
    if !accept_behind && !matches!(behind, Err(engine::field::ColumnRefused::Behind { .. })) {
        bad.push("a row behind the march was accepted".to_string());
    }
    bad
}

#[test]
fn time_column_refuses() {
    let bad = refusals(false);
    assert!(bad.is_empty(), "{bad:?}");
}

negative_control!(
    time_column_refuses,
    "a row behind the march expected to be taken",
    expected = "a row behind the march was refused",
    {
        let bad = refusals(true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **The row store** (`engine::field::rows`): per column, boundary states by boundary index, at most `K` of them.
//
// **The criterion, written before the run:** three columns of a 3 × 3 field (regularised, Fewbody, RK4) are driven by
// 120 random events from a fixed seed: a pan or zoom of the time window, a change of rows or warp (linear or log), a
// window moved to the top, `T` raised, `T` lowered, with the horizon one of 6, 8 and 12, and a random count of steps a
// call after each. `K = 10`, and no window has more than 10 rows. After every call: the store holds at most `K` entries;
// a required boundary below the front that is not held reads "arriving", never a record; every record a row reads is
// bit-for-bit the render ending on its boundary. Settled (polled to done), every required boundary is held, and the
// held required boundaries are the same in every column. **Controls:** no ceiling (the store cap 1000, `K` still the
// bound); a row reading another held boundary's record in place of its own; and, for the eviction order, a store that
// drops by age alone.

const KEEP: usize = 10;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// The boundaries a window of `h` rows over `[t_lo, t_hi]` reads, ascending and distinct, none above `top`.
fn window_boundaries(t_lo: f64, t_hi: f64, h: u64, log: bool, top: u32) -> Vec<u32> {
    let delta = f64::from(kernel::regularisation::sync::delta_sync::<f32>());
    let mut out: Vec<u32> = (0..h)
        .map(|i| {
            let s = i as f64 / (h - 1).max(1) as f64;
            let t = if log {
                t_lo.max(delta) * (t_hi / t_lo.max(delta)).powf(s)
            } else {
                t_lo + (t_hi - t_lo) * s
            };
            kernel::regularisation::sync::boundary_at_or_before(t, delta)
        })
        .filter(|&k| k <= top)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The events run; every violation named. `cap` is the store's ceiling, `bound` the one the checks hold it to.
fn drive_store(cap: usize, bound: usize, read_other: bool) -> Vec<String> {
    use engine::field::rows::{Column, Row};
    let horizons = [6.0, 8.0, 12.0];
    let sims: Vec<SimConfig> = horizons
        .iter()
        .map(|&t| {
            let mut s = view(
                Regularisation::Heggie,
                Stepper::Rk4,
                EscapeRule::Fewbody,
                false,
            );
            s.horizon = Horizon::at(t);
            s
        })
        .collect();
    let marchers: Vec<Marcher> = sims
        .iter()
        .map(|s| Marcher::new(s, SMALL, true).expect("the march"))
        .collect();
    let delta = f64::from(kernel::regularisation::sync::delta_sync::<f32>());
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let mut cols: Vec<Column> = (0..3).map(|i| Column::new(i, cap)).collect();
    let (mut h_now, mut now, mut log) = (6u64, 1usize, false);
    let (mut t_lo, mut t_hi) = (0.0f64, 4.0f64);
    let mut bad = Vec::new();
    for step in 0..120 {
        let top = marchers[now].top();
        let reach = f64::from(top) * delta;
        match rng.below(6) {
            0 => {
                t_lo = reach * (rng.below(60) as f64 / 100.0);
                t_hi = (t_lo + reach * (0.1 + rng.below(70) as f64 / 100.0)).min(reach);
            }
            1 => h_now = 2 + rng.below(KEEP as u64 - 1),
            2 => log = !log,
            3 => {
                t_lo = reach * 0.7;
                t_hi = reach;
            }
            4 => {
                let to = (now + 1).min(2);
                if to != now {
                    now = to;
                    cols.iter_mut().for_each(|c| c.retarget(&marchers[now]));
                }
            }
            _ => {
                let to = now.saturating_sub(1);
                if to != now {
                    now = to;
                    cols.iter_mut().for_each(|c| c.retarget(&marchers[now]));
                }
            }
        }
        let top = marchers[now].top();
        let reach = f64::from(top) * delta;
        let boundaries = window_boundaries(
            t_lo.min(reach),
            t_hi.min(reach).max(t_lo.min(reach)),
            h_now,
            log,
            top,
        );
        for c in &mut cols {
            if c.window(&boundaries).is_err() {
                bad.push(format!(
                    "step {step}: a window of {} boundaries refused",
                    boundaries.len()
                ));
            }
        }
        let settle = step % 10 == 9;
        for _ in 0..(if settle { 100_000 } else { rng.below(4) }) {
            let work = 1 + rng.below(30) as u32;
            let mut all = true;
            for c in &mut cols {
                all &= c.poll(&marchers[now], work).expect("a poll") == Poll::Done;
            }
            if all {
                break;
            }
        }
        for (j, c) in cols.iter_mut().enumerate() {
            if c.store().len() > bound {
                bad.push(format!(
                    "step {step}, column {j}: {} entries over the ceiling {bound}",
                    c.store().len()
                ));
            }
            for k in c.store().arriving() {
                if !matches!(c.row(k), Row::Arriving) {
                    bad.push(format!("step {step}, column {j}: row {k} below the front read a record it does not hold"));
                }
            }
            if settle && !c.store().missing().is_empty() {
                bad.push(format!(
                    "step {step}, column {j}: a required boundary is neither held nor arriving"
                ));
            }
        }
        if settle {
            let held: Vec<Vec<u32>> = cols
                .iter()
                .map(|c| {
                    boundaries
                        .iter()
                        .copied()
                        .filter(|&k| c.store().holds(k))
                        .collect()
                })
                .collect();
            if held.windows(2).any(|w| w[0] != w[1]) {
                bad.push(format!(
                    "step {step}: the held required boundaries differ across columns"
                ));
            }
        }
        // One held row of one column against the render ending on its boundary.
        let j = rng.below(3) as usize;
        let keys = cols[j].store().keys();
        if !keys.is_empty() {
            let k = keys[rng.below(keys.len() as u64) as usize];
            let source = if read_other {
                keys.iter().copied().find(|&o| o != k).unwrap_or(k)
            } else {
                k
            };
            let got = match cols[j].row(source) {
                Row::Ready(r) => *r,
                Row::Arriving => continue,
            };
            if got != render_at(&sims[now], SMALL, j, k) {
                bad.push(format!(
                    "step {step}, column {j}: row {k} differs from the render ending on it"
                ));
            }
        }
    }
    bad
}

#[test]
fn time_memory_budget() {
    let bad = drive_store(KEEP, KEEP, false);
    assert!(
        bad.is_empty(),
        "{} violations: {:#?}",
        bad.len(),
        &bad[..bad.len().min(6)]
    );
}

negative_control!(
    time_memory_budget,
    "a store with no ceiling",
    expected = "entries over the ceiling",
    {
        let bad = drive_store(1000, KEEP, false);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

#[test]
fn time_column_matches_playhead_store() {
    let bad = drive_store(KEEP, KEEP, false);
    assert!(
        !bad.iter().any(|b| b.contains("differs from the render")),
        "{bad:?}"
    );
}

negative_control!(
    time_column_matches_playhead_store,
    "a row reading another held boundary's record",
    expected = "differs from the render ending on it",
    {
        let bad = drive_store(KEEP, KEEP, true);
        assert!(bad.is_empty(), "{bad:?}");
    }
);

// **The eviction order** (`time_memory_budget_evicts_outside_first`): at the ceiling a required boundary is never
// dropped while one outside the window's set is held. **Control:** a store the window is never told of, which
// drops by age alone.

fn evicts_required(window_unread: bool) -> bool {
    use engine::field::rows::RowStore;
    let mut store: RowStore<u32> = RowStore::new(3);
    store.require(&[1, 2, 3]).expect("within the ceiling");
    for k in [1, 2, 3] {
        store.put(k, k);
    }
    // The window moves to 1, 2, 4: boundary 3, the most recently stored, is now outside it. The defect is a store the
    // window never tells, which can only drop by age, and drops boundary 1.
    if !window_unread {
        store.require(&[1, 2, 4]).expect("within the ceiling");
    }
    store.put(4, 4);
    !(store.holds(1) && store.holds(2) && store.holds(4))
}

#[test]
fn time_memory_budget_evicts_outside_first() {
    assert!(
        !evicts_required(false),
        "a required boundary was evicted while one outside the set remained"
    );
}

negative_control!(
    time_memory_budget_evicts_outside_first,
    "a store the window move is never told to",
    expected = "a required boundary was evicted",
    {
        assert!(
            !evicts_required(true),
            "a required boundary was evicted while one outside the set remained"
        );
    }
);

// **The restart test reads where the march stands** (`time_column_restarts_behind_the_march`): a poll that runs out of
// work part-way leaves the march past every row taken, and a window then asking for a row behind it restarts from
// `t = 0` instead of being refused. **Control:** the same window change with the march still short of that row, which
// the test's own precondition rejects (the case it guards was not reached).

fn behind_the_march(work: u32) -> Result<(), String> {
    use engine::field::rows::Column;
    let mut sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    sim.horizon = Horizon::at(12.0);
    let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
    let mut col = Column::new(0, KEEP);
    col.window(&[9]).map_err(|e| format!("{e:?}"))?;
    col.poll(&marcher, work).map_err(|e| format!("{e:?}"))?;
    if col.stands() < 2 || col.store().holds(9) {
        return Err(format!(
            "the march stands on {}: not part-way past row 1",
            col.stands()
        ));
    }
    col.window(&[1, 9]).map_err(|e| format!("{e:?}"))?;
    for _ in 0..100_000 {
        if col.poll(&marcher, 50).map_err(|e| format!("{e:?}"))? == Poll::Done {
            break;
        }
    }
    if col.store().holds(1) && col.store().holds(9) {
        Ok(())
    } else {
        Err("rows 1 and 9 not both held".into())
    }
}

#[test]
fn time_column_restarts_behind_the_march() {
    behind_the_march(450).expect("a row behind the march restarts it");
}

negative_control!(
    time_column_restarts_behind_the_march,
    "the march not yet past the row",
    expected = "not part-way past row 1",
    {
        behind_the_march(40).expect("a row behind the march restarts it");
    }
);

// **A row taken, evicted and asked for again** (`time_column_retakes_the_row_it_stands_on`): with room for one entry the
// march stands on the row just taken; asking for that row again must still be served.

fn retaken(cap: usize) {
    use engine::field::rows::Column;
    let mut sim = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    sim.horizon = Horizon::at(12.0);
    let marcher = Marcher::new(&sim, SMALL, true).expect("the march");
    let mut col = Column::new(0, cap);
    let settle = |col: &mut Column, row: u32| {
        col.window(&[row]).expect("one row fits");
        for _ in 0..100_000 {
            if col.poll(&marcher, 50).expect("a poll") == Poll::Done {
                return;
            }
        }
        panic!("row {row} never settled");
    };
    settle(&mut col, 5);
    settle(&mut col, 6);
    assert!(!col.store().holds(5), "row 5 should have been evicted");
    settle(&mut col, 5);
    assert!(col.store().holds(5));
}

#[test]
fn time_column_retakes_the_row_it_stands_on() {
    retaken(1);
}

negative_control!(
    time_column_retakes_the_row_it_stands_on,
    "room for two entries, so nothing is evicted",
    expected = "row 5 should have been evicted",
    {
        retaken(2);
    }
);

// **The extension's store arm** (`time_extend_continues_store`): raising `T` on the regularised grid keeps every entry
// the column holds and goes on from its front, and the rows it then reads are the renders ending on them; across the
// unregularised stretched tick it keeps them too, their ticks moved; on another Δ_sync it is a new run, empty. **Control:** the raise taken as a new run on the regularised
// grid, which drops the entries.

fn raised_column(drop_on_raise: bool) -> (usize, usize) {
    use engine::field::rows::{Column, Row};
    let mut low = view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    low.horizon = Horizon::at(6.0);
    let mut high = low.clone();
    high.horizon = Horizon::at(12.0);
    let (a, b) = (
        Marcher::new(&low, SMALL, true).expect("the march"),
        Marcher::new(&high, SMALL, true).expect("the march"),
    );
    let mut col = Column::new(0, KEEP);
    let near: Vec<u32> = rows_of(a.top()).into_iter().take(KEEP).collect();
    col.window(&near).expect("a window");
    while col.poll(&a, u32::MAX).expect("a poll") != Poll::Done {}
    let held = col.store().len();
    if drop_on_raise {
        col.reset();
    } else {
        col.retarget(&b);
    }
    let kept = col.store().len();
    let far: Vec<u32> = vec![a.top() + 3, b.top()];
    col.window(&far).expect("a window");
    while col.poll(&b, 7).expect("a poll") != Poll::Done {}
    for &k in &far {
        let Row::Ready(r) = col.row(k) else {
            panic!("row {k} not held after the march");
        };
        assert_eq!(
            *r,
            render_at(&high, SMALL, 0, k),
            "row {k} differs from the render ending on it"
        );
    }
    (held, kept)
}

#[test]
fn time_extend_continues_store() {
    let (held, kept) = raised_column(false);
    assert!(
        held > 0 && kept == held,
        "a raise lost entries: {held} held, {kept} kept"
    );
    // Across the stretched tick the entries are kept, their ticks moved; on another landing grid they are dropped.
    use engine::field::rows::{Column, Row};
    let mut sim = view(
        Regularisation::None,
        Stepper::Rk4,
        EscapeRule::Fewbody,
        false,
    );
    let early = Marcher::new(&sim, SMALL, true).expect("the march");
    sim.horizon = Horizon::at(70.0);
    let late = Marcher::new(&sim, SMALL, true).expect("the march");
    let mut col = Column::new(0, KEEP);
    col.window(&[1, 2]).expect("a window");
    while col.poll(&early, u32::MAX).expect("a poll") != Poll::Done {}
    assert_eq!(col.store().len(), 2);
    col.retarget(&late);
    assert_eq!(
        col.store().len(),
        2,
        "a raise across the stretch lost entries"
    );
    for k in [1, 2] {
        let Row::Ready(r) = col.row(k) else {
            panic!("row {k} not held after the raise");
        };
        let got = (k, r.0, r.1);
        let (o, w) = render_at(&sim, SMALL, 0, k);
        assert_eq!(row_differs(&got, &(k, o, w), &late.read(), 1), None);
    }
    let mut other = sim.clone();
    other.horizon.delta_sync = 0.25;
    col.retarget(&Marcher::new(&other, SMALL, true).expect("the march"));
    assert_eq!(col.store().len(), 0, "a new run kept the old run's entries");
}

negative_control!(
    time_extend_continues_store,
    "a raise taken as a new run",
    expected = "a raise lost entries",
    {
        let (held, kept) = raised_column(true);
        assert!(
            held > 0 && kept == held,
            "a raise lost entries: {held} held, {kept} kept"
        );
    }
);

// **The stretched tick** (`horizon_200_runs_on_the_stretched_tick`): `T = 200`, past the 16-bit tick's 65.535 at
// `dt_step`, marches on the tick `T / 65535`, and every sample bounded to the horizon ends on landing
// ⌊t_end_step·τ/Δ_sync⌋ = 1600, the read side's `landings`. **Controls:** a march refused past 65.535; the ticks
// read at `dt_step`.

fn check_horizon_200(
    march: &dyn Fn(&SimConfig) -> Result<Marcher, engine::field::FieldError>,
    read_tick: &dyn Fn(f32) -> f32,
) {
    use kernel::payload::{landings, tm_t_end_step, STATE_BOUNDED};
    // This view under Heggie collides in every sample before the horizon, at the same physical times as at T = 50, so
    // only `none` has samples bounded to it.
    let mut bounded = 0;
    for reg in [Regularisation::None, Regularisation::Heggie] {
        let mut sim = view(reg, Stepper::Rk4, EscapeRule::Fewbody, false);
        sim.horizon = Horizon::at(200.0);
        let m = march(&sim).unwrap_or_else(|e| panic!("T = 200 under {reg:?} is refused: {e:?}"));
        let v = m.grid().values;
        assert!(
            v.tick > v.dt_step,
            "the tick {} under {reg:?} is not stretched past dt_step {}",
            v.tick,
            v.dt_step
        );
        for i in 0..SMALL[0] * SMALL[1] {
            let (o, r) = m.sample(i).expect("a sample");
            if o.state != STATE_BOUNDED {
                continue;
            }
            bounded += 1;
            let t = tm_t_end_step(r.sim.times);
            // n_land at the read side's own f32 width, as the march places landings: an f64 floor of `t·τ/Δ_sync`
            // reads 1599 where 65535·τ falls an ulp short of 200.
            let landing = landings(t, v.delta_sync, read_tick(v.tick));
            println!(
                "{reg:?} sample {i}: t_end_step {t}, tick {}, landing {landing}",
                v.tick
            );
            assert_eq!(
                landing, 1600,
                "{reg:?} sample {i} ends on landing {landing}"
            );
        }
    }
    assert!(bounded > 0, "no sample is bounded to the horizon");
}

#[test]
fn horizon_200_runs_on_the_stretched_tick() {
    check_horizon_200(&|s| Marcher::new(s, SMALL, true), &|tick| tick);
}

#[cfg(feature = "controls")]
mod horizon_200_controls {
    use super::*;

    negative_control!(
        horizon_200_runs_on_the_stretched_tick_read,
        "the ticks read at dt_step, not the stretched tick",
        expected = "ends on landing",
        check_horizon_200(&|s| Marcher::new(s, SMALL, true), &|_| 0.001)
    );
}

negative_control!(
    horizon_200_runs_on_the_stretched_tick,
    "a march refused past the 16-bit tick at dt_step",
    expected = "is refused",
    check_horizon_200(
        &|s| {
            if s.horizon.t > 65.535 {
                Err(engine::field::FieldError::from(
                    engine::dispatch::validate::DispatchError::SyncQuantum {
                        delta_sync: s.horizon.delta_sync,
                    },
                ))
            } else {
                Marcher::new(s, SMALL, true)
            }
        },
        &|tick| tick
    )
);

// **A field on another grid** (`a_field_marches_and_reads_on_the_keys_delta_sync`): under none × RK4 to `T = 8`, at
// `Δ_sync = 0.25` and at the non-dyadic 0.1, the march stops on landing ⌊T/Δ_sync⌋ (32, 80), and every sample bounded
// to the horizon reads `n_land` = ⌊T/Δ_sync⌋ through the key's read params. **Control:** the same field read on the
// default 1/8 grid, 64 landings.

fn check_keys_grid(read_delta: &dyn Fn(f32) -> f32) {
    use kernel::payload::{landings, tm_t_end_step, STATE_BOUNDED};
    let mut bounded = 0;
    for (delta, want) in [(0.25, 32), (0.1, 80)] {
        let mut sim = view(
            Regularisation::None,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        sim.horizon.delta_sync = delta;
        let m = Marcher::new(&sim, SMALL, true).expect("the march");
        let read = m.read();
        assert_eq!(
            read.delta_sync, delta as f32,
            "the read side is not on the key's grid"
        );
        assert_eq!(
            m.top(),
            want,
            "Δ_sync = {delta}: the march stops on landing {}",
            m.top()
        );
        for i in 0..SMALL[0] * SMALL[1] {
            let (o, r) = m.sample(i).expect("a sample");
            if o.state != STATE_BOUNDED {
                continue;
            }
            bounded += 1;
            let t = tm_t_end_step(r.sim.times);
            let n = landings(t, read_delta(read.delta_sync), read.dt_macro);
            println!("Δ_sync = {delta}, sample {i}: t_end_step {t}, n_land {n}");
            assert_eq!(
                n, want,
                "Δ_sync = {delta}, sample {i}: n_land {n}, not {want}"
            );
        }
    }
    assert!(bounded > 0, "no sample is bounded to the horizon");
}

#[test]
fn a_field_marches_and_reads_on_the_keys_delta_sync() {
    check_keys_grid(&|d| d);
}

negative_control!(
    a_field_marches_and_reads_on_the_keys_delta_sync,
    "the field read on the default 1/8 grid",
    expected = "n_land",
    check_keys_grid(&|_| 0.125)
);

// **The kernel marches on the key's grid** (`a_heggie_march_runs_on_the_keys_delta_sync`): under `none` the end tick is
// `T` whatever grid the kernel synced on, so the test above cannot see the march's own Δ_sync. Heggie re-syncs its
// time transform at each landing, so its trajectory depends on Δ_sync. Criterion, written before the run: Heggie × RK4
// to `T = 8` at Δ_sync = 0.1 ends at other positions and momenta than the 1/8 march in at least one sample (under
// `none` the same comparison finds none: its fixed steps do not see the grid), and every sample bounded to the horizon
// reads `n_land` = 80. **Control:** the 1/8 march compared with itself, which is what a march blind to the key's
// Δ_sync gives.

fn check_kernel_grid(other: f64) {
    use kernel::payload::{landings, tm_t_end_step, STATE_BOUNDED};
    let march = |delta: f64| {
        let mut sim = view(
            Regularisation::Heggie,
            Stepper::Rk4,
            EscapeRule::Fewbody,
            false,
        );
        sim.horizon.delta_sync = delta;
        Marcher::new(&sim, SMALL, true).expect("the march")
    };
    let (base, m) = (march(0.125), march(other));
    let read = m.read();
    let mut differ = 0;
    for i in 0..SMALL[0] * SMALL[1] {
        let (o, r) = m.sample(i).expect("a sample");
        let (_, b) = base.sample(i).expect("a sample");
        if format!("{:?}", (r.sim.r, r.sim.p)) != format!("{:?}", (b.sim.r, b.sim.p)) {
            differ += 1;
        }
        if o.state == STATE_BOUNDED {
            let t = tm_t_end_step(r.sim.times);
            let n = landings(t, read.delta_sync, read.dt_macro);
            let want = (8.0 / other).floor() as u32;
            println!("Δ_sync = {other}, sample {i}: bounded, t_end_step {t}, n_land {n}");
            assert_eq!(n, want, "sample {i}: n_land {n}, not {want}");
        }
    }
    println!("Δ_sync = {other} against 1/8 under Heggie: {differ} of 9 samples differ");
    assert!(differ > 0, "the march at Δ_sync = {other} is the 1/8 march");
}

#[test]
fn a_heggie_march_runs_on_the_keys_delta_sync() {
    check_kernel_grid(0.1);
}

negative_control!(
    a_heggie_march_runs_on_the_keys_delta_sync,
    "a march blind to the key's Δ_sync",
    expected = "is the 1/8 march",
    check_kernel_grid(0.125)
);
