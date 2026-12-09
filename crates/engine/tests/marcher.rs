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
//! value [`MAIN`] holds, taken from the CPU path before the march was resumable, and the same hash comes out
//! - of the slots advanced whole, by a prime count, and by 1 step a call (on the default rule and word);
//! - of lanes on the calling thread, on 1 worker and on 3;
//! - of a batch cancelled part-way and advanced again to its end.
//!
//! No tolerance. **Controls:** a hash of `MAIN` with one bit flipped, and two slots swapped between calls, fail it.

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
        horizon: Horizon { t: 50.0 },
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

/// The hash of every pair, rule, stop option and word at 3 × 3, horizon 8, from the CPU path as it was before the
/// march was resumable: `(regularisation, stepper, rule, stop_on_escape, word, hash)`.
#[rustfmt::skip]
const MAIN: [(&str, &str, &str, bool, bool, u64); 192] = [
    ("None", "Kdk", "Fewbody", false, false, 0xd2b6e983afb1d40d),
    ("None", "Kdk", "Fewbody", false, true, 0xb1123b6a3dca6e80),
    ("None", "Kdk", "Closure", false, false, 0x46a780bf184a53b5),
    ("None", "Kdk", "Closure", false, true, 0x63a911908c3a681c),
    ("None", "Kdk", "EnergyFloor", false, false, 0x04b493fa335e53e5),
    ("None", "Kdk", "EnergyFloor", false, true, 0xfb21246837c48a6c),
    ("None", "Kdk", "DistanceFloor", false, false, 0x04b493fa335e53e5),
    ("None", "Kdk", "DistanceFloor", false, true, 0xfb21246837c48a6c),
    ("None", "Kdk", "Chazy", false, false, 0xd2b6e983afb1d40d),
    ("None", "Kdk", "Chazy", false, true, 0xb1123b6a3dca6e80),
    ("None", "Kdk", "Fewbody", true, false, 0xd2b6e983afb1d40d),
    ("None", "Kdk", "Fewbody", true, true, 0xb1123b6a3dca6e80),
    ("None", "Yoshida4", "Fewbody", false, false, 0x6b6ec087337709ce),
    ("None", "Yoshida4", "Fewbody", false, true, 0xc4d345acc7ede6d5),
    ("None", "Yoshida4", "Closure", false, false, 0x9939cd350ec7869a),
    ("None", "Yoshida4", "Closure", false, true, 0xa5f8543a7602e469),
    ("None", "Yoshida4", "EnergyFloor", false, false, 0x17b2d7b6b79cc875),
    ("None", "Yoshida4", "EnergyFloor", false, true, 0xabfc1ca621c90322),
    ("None", "Yoshida4", "DistanceFloor", false, false, 0x17b2d7b6b79cc875),
    ("None", "Yoshida4", "DistanceFloor", false, true, 0xabfc1ca621c90322),
    ("None", "Yoshida4", "Chazy", false, false, 0x6b6ec087337709ce),
    ("None", "Yoshida4", "Chazy", false, true, 0xc4d345acc7ede6d5),
    ("None", "Yoshida4", "Fewbody", true, false, 0x6b6ec087337709ce),
    ("None", "Yoshida4", "Fewbody", true, true, 0xc4d345acc7ede6d5),
    ("None", "Yoshida6", "Fewbody", false, false, 0x4837b2b0a60c33ac),
    ("None", "Yoshida6", "Fewbody", false, true, 0xb80e1a70a7c19ec2),
    ("None", "Yoshida6", "Closure", false, false, 0xde3147d4fc67af8e),
    ("None", "Yoshida6", "Closure", false, true, 0x0c397592c3cc37d0),
    ("None", "Yoshida6", "EnergyFloor", false, false, 0xfd6ac2c802867327),
    ("None", "Yoshida6", "EnergyFloor", false, true, 0x00828926586959e5),
    ("None", "Yoshida6", "DistanceFloor", false, false, 0xfd6ac2c802867327),
    ("None", "Yoshida6", "DistanceFloor", false, true, 0x00828926586959e5),
    ("None", "Yoshida6", "Chazy", false, false, 0x4837b2b0a60c33ac),
    ("None", "Yoshida6", "Chazy", false, true, 0xb80e1a70a7c19ec2),
    ("None", "Yoshida6", "Fewbody", true, false, 0x4837b2b0a60c33ac),
    ("None", "Yoshida6", "Fewbody", true, true, 0xb80e1a70a7c19ec2),
    ("None", "Rk4", "Fewbody", false, false, 0x7777d00c54a2f427),
    ("None", "Rk4", "Fewbody", false, true, 0x6f4f25d1719bed19),
    ("None", "Rk4", "Closure", false, false, 0x6f3a40b303b595be),
    ("None", "Rk4", "Closure", false, true, 0x32ef7e4b3f3686dc),
    ("None", "Rk4", "EnergyFloor", false, false, 0x6ce2cb650570932c),
    ("None", "Rk4", "EnergyFloor", false, true, 0xdaf747f2a01c934a),
    ("None", "Rk4", "DistanceFloor", false, false, 0x6ce2cb650570932c),
    ("None", "Rk4", "DistanceFloor", false, true, 0xdaf747f2a01c934a),
    ("None", "Rk4", "Chazy", false, false, 0x7777d00c54a2f427),
    ("None", "Rk4", "Chazy", false, true, 0x6f4f25d1719bed19),
    ("None", "Rk4", "Fewbody", true, false, 0x7777d00c54a2f427),
    ("None", "Rk4", "Fewbody", true, true, 0x6f4f25d1719bed19),
    ("AarsethZare", "Kdk", "Fewbody", false, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "Fewbody", false, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Kdk", "Closure", false, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "Closure", false, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Kdk", "EnergyFloor", false, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "EnergyFloor", false, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Kdk", "DistanceFloor", false, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "DistanceFloor", false, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Kdk", "Chazy", false, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "Chazy", false, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Kdk", "Fewbody", true, false, 0x7c53557bef55cac3),
    ("AarsethZare", "Kdk", "Fewbody", true, true, 0xf8c9dfc336ce27a1),
    ("AarsethZare", "Yoshida4", "Fewbody", false, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "Fewbody", false, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida4", "Closure", false, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "Closure", false, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida4", "EnergyFloor", false, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "EnergyFloor", false, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida4", "DistanceFloor", false, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "DistanceFloor", false, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida4", "Chazy", false, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "Chazy", false, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida4", "Fewbody", true, false, 0xec0cdb212b2127dc),
    ("AarsethZare", "Yoshida4", "Fewbody", true, true, 0x53edd56e57f5130f),
    ("AarsethZare", "Yoshida6", "Fewbody", false, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "Fewbody", false, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Yoshida6", "Closure", false, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "Closure", false, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Yoshida6", "EnergyFloor", false, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "EnergyFloor", false, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Yoshida6", "DistanceFloor", false, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "DistanceFloor", false, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Yoshida6", "Chazy", false, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "Chazy", false, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Yoshida6", "Fewbody", true, false, 0x8b71ef1fde5db990),
    ("AarsethZare", "Yoshida6", "Fewbody", true, true, 0x0a1978eae7ebac72),
    ("AarsethZare", "Rk4", "Fewbody", false, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "Fewbody", false, true, 0x0fc53c698b8a84ed),
    ("AarsethZare", "Rk4", "Closure", false, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "Closure", false, true, 0x0fc53c698b8a84ed),
    ("AarsethZare", "Rk4", "EnergyFloor", false, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "EnergyFloor", false, true, 0x0fc53c698b8a84ed),
    ("AarsethZare", "Rk4", "DistanceFloor", false, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "DistanceFloor", false, true, 0x0fc53c698b8a84ed),
    ("AarsethZare", "Rk4", "Chazy", false, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "Chazy", false, true, 0x0fc53c698b8a84ed),
    ("AarsethZare", "Rk4", "Fewbody", true, false, 0x571b46b6c0e53e27),
    ("AarsethZare", "Rk4", "Fewbody", true, true, 0x0fc53c698b8a84ed),
    ("Heggie", "Kdk", "Fewbody", false, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "Fewbody", false, true, 0x39b4383df4b60975),
    ("Heggie", "Kdk", "Closure", false, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "Closure", false, true, 0x39b4383df4b60975),
    ("Heggie", "Kdk", "EnergyFloor", false, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "EnergyFloor", false, true, 0x39b4383df4b60975),
    ("Heggie", "Kdk", "DistanceFloor", false, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "DistanceFloor", false, true, 0x39b4383df4b60975),
    ("Heggie", "Kdk", "Chazy", false, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "Chazy", false, true, 0x39b4383df4b60975),
    ("Heggie", "Kdk", "Fewbody", true, false, 0xc43541282576e7eb),
    ("Heggie", "Kdk", "Fewbody", true, true, 0x39b4383df4b60975),
    ("Heggie", "Yoshida4", "Fewbody", false, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "Fewbody", false, true, 0x32800434012111d7),
    ("Heggie", "Yoshida4", "Closure", false, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "Closure", false, true, 0x32800434012111d7),
    ("Heggie", "Yoshida4", "EnergyFloor", false, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "EnergyFloor", false, true, 0x32800434012111d7),
    ("Heggie", "Yoshida4", "DistanceFloor", false, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "DistanceFloor", false, true, 0x32800434012111d7),
    ("Heggie", "Yoshida4", "Chazy", false, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "Chazy", false, true, 0x32800434012111d7),
    ("Heggie", "Yoshida4", "Fewbody", true, false, 0xf98abe2079f887ad),
    ("Heggie", "Yoshida4", "Fewbody", true, true, 0x32800434012111d7),
    ("Heggie", "Yoshida6", "Fewbody", false, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "Fewbody", false, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Yoshida6", "Closure", false, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "Closure", false, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Yoshida6", "EnergyFloor", false, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "EnergyFloor", false, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Yoshida6", "DistanceFloor", false, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "DistanceFloor", false, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Yoshida6", "Chazy", false, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "Chazy", false, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Yoshida6", "Fewbody", true, false, 0xb672859c8f75b35a),
    ("Heggie", "Yoshida6", "Fewbody", true, true, 0xa8c663d0fea4e07b),
    ("Heggie", "Rk4", "Fewbody", false, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "Fewbody", false, true, 0xd839f3b1338cda08),
    ("Heggie", "Rk4", "Closure", false, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "Closure", false, true, 0xd839f3b1338cda08),
    ("Heggie", "Rk4", "EnergyFloor", false, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "EnergyFloor", false, true, 0xd839f3b1338cda08),
    ("Heggie", "Rk4", "DistanceFloor", false, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "DistanceFloor", false, true, 0xd839f3b1338cda08),
    ("Heggie", "Rk4", "Chazy", false, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "Chazy", false, true, 0xd839f3b1338cda08),
    ("Heggie", "Rk4", "Fewbody", true, false, 0x30bec60e7f1a9bd6),
    ("Heggie", "Rk4", "Fewbody", true, true, 0xd839f3b1338cda08),
    ("LogH", "Kdk", "Fewbody", false, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "Fewbody", false, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Kdk", "Closure", false, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "Closure", false, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Kdk", "EnergyFloor", false, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "EnergyFloor", false, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Kdk", "DistanceFloor", false, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "DistanceFloor", false, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Kdk", "Chazy", false, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "Chazy", false, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Kdk", "Fewbody", true, false, 0x8eca37f9075fd8d4),
    ("LogH", "Kdk", "Fewbody", true, true, 0xd3bb1fc20cbe6a36),
    ("LogH", "Yoshida4", "Fewbody", false, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "Fewbody", false, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida4", "Closure", false, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "Closure", false, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida4", "EnergyFloor", false, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "EnergyFloor", false, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida4", "DistanceFloor", false, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "DistanceFloor", false, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida4", "Chazy", false, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "Chazy", false, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida4", "Fewbody", true, false, 0x47f4a874f9e2400f),
    ("LogH", "Yoshida4", "Fewbody", true, true, 0x3020ef4ed30897a5),
    ("LogH", "Yoshida6", "Fewbody", false, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "Fewbody", false, true, 0xad3f2413ae7ce58f),
    ("LogH", "Yoshida6", "Closure", false, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "Closure", false, true, 0xad3f2413ae7ce58f),
    ("LogH", "Yoshida6", "EnergyFloor", false, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "EnergyFloor", false, true, 0xad3f2413ae7ce58f),
    ("LogH", "Yoshida6", "DistanceFloor", false, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "DistanceFloor", false, true, 0xad3f2413ae7ce58f),
    ("LogH", "Yoshida6", "Chazy", false, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "Chazy", false, true, 0xad3f2413ae7ce58f),
    ("LogH", "Yoshida6", "Fewbody", true, false, 0x7e36d872485d95d1),
    ("LogH", "Yoshida6", "Fewbody", true, true, 0xad3f2413ae7ce58f),
    ("LogH", "Rk4", "Fewbody", false, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "Fewbody", false, true, 0x3c1bc793f0097977),
    ("LogH", "Rk4", "Closure", false, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "Closure", false, true, 0x3c1bc793f0097977),
    ("LogH", "Rk4", "EnergyFloor", false, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "EnergyFloor", false, true, 0x3c1bc793f0097977),
    ("LogH", "Rk4", "DistanceFloor", false, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "DistanceFloor", false, true, 0x3c1bc793f0097977),
    ("LogH", "Rk4", "Chazy", false, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "Chazy", false, true, 0x3c1bc793f0097977),
    ("LogH", "Rk4", "Fewbody", true, false, 0x129f59e3d64de7d1),
    ("LogH", "Rk4", "Fewbody", true, true, 0x3c1bc793f0097977),
];

fn fnv(h: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(h, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

fn view(reg: Regularisation, step: Stepper, rule: EscapeRule, stop: bool) -> SimConfig {
    let mut sim = zero_view();
    sim.horizon = Horizon { t: 8.0 };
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
    for (reg, step, rule, stop, word, want) in MAIN {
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
fn the_march_is_mains_whole_and_by_a_prime_count() {
    for work in [u32::MAX, 13] {
        let bad = mismatches(work);
        assert!(
            bad.is_empty(),
            "{} of 192 differ from main at {work} steps a call: {bad:#?}",
            bad.len()
        );
    }
}

negative_control!(
    the_march_is_mains_whole_and_by_a_prime_count,
    "two slots swapped between 13-step calls",
    expected = "differs from main",
    {
        let want = MAIN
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
        assert_eq!(got, want, "differs from main");
    }
);

#[test]
fn one_step_a_call_is_mains() {
    for reg in Regularisation::ALL {
        for step in Stepper::ALL {
            let sim = view(reg, step, EscapeRule::Fewbody, false);
            let want = MAIN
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
    one_step_a_call_is_mains,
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

// ---- The device behind `Dispatch` --------------------------------------------------------------------------------
//
// **The criterion, written before the run:** on the default pair (Heggie × RK4), the default escape rule, the zero view
// at 8 × 8 samples and horizon 8, the field marched by `Device<HostLanes>` (the survey's lanes, the device's own
// arithmetic) has, for every sample, the outcome, the IC record bytes, `(r, p)`, `E_0`, `Lz_0`, `total_substeps` and
// `packed_a` of the host `Lanes` field, bit for bit, `packed_a`'s `last_symbol` bits (8 and 9) aside: the device marches no
// word, so they read invalid there (measured: they are the only words that differ, on 54 of the 64 samples). No
// tolerance. The step counts and the Welford sums are on the survey's grid and are not compared. A batch of one quad a submission gives the same bits as a batch of all; a cancel between submissions leaves
// the later slots as they were and a second call finishes them, to the same bits.
//
// **Controls:** two samples compared at each other's index fail it, naming the sample; a rule the survey has no entry
// for is refused with the rule's name, not marched as the default.

use engine::field::{Device, HostLanes, Marching, On, SurveyBatch};

fn default_view() -> SimConfig {
    view(
        Regularisation::Heggie,
        Stepper::Rk4,
        EscapeRule::default(),
        false,
    )
}

fn on_host_lanes() -> Stored {
    On(Lanes::inline())
        .stored(&default_view(), SIZE)
        .expect("the host field")
}

fn on_device(batch_quads: usize) -> Stored {
    On(Device::new(HostLanes, batch_quads))
        .stored(&default_view(), SIZE)
        .expect("the device field")
}

/// `packed_a`'s `last_symbol` bits, which a device with no word reads invalid.
const LAST_SYMBOL: u32 = 0x300;

/// Four quads of samples, so a submission of one quad leaves three.
const BIG: [usize; 2] = [16, 16];

/// Sample `i` of `got` against sample `at(i)` of `want`.
fn same_where_measured(got: &Stored, want: &Stored, at: impl Fn(usize) -> usize) {
    for i in 0..got.records.len() {
        let j = at(i);
        let (g, w) = (&got.records[i], &want.records[j]);
        assert_eq!(
            got.field.outcomes[i], want.field.outcomes[j],
            "sample {i}'s outcome differs"
        );
        assert_eq!(g.ic, w.ic, "sample {i}'s IC record differs");
        assert!(
            g.sim.r == w.sim.r
                && g.sim.p == w.sim.p
                && g.sim.E_0 == w.sim.E_0
                && g.sim.Lz_0 == w.sim.Lz_0
                && g.sim.total_substeps == w.sim.total_substeps
                && g.sim.packed_a & !LAST_SYMBOL == w.sim.packed_a & !LAST_SYMBOL,
            "sample {i}'s measured record words differ"
        );
    }
}

#[test]
fn the_device_marches_the_host_lanes_samples() {
    let want = on_host_lanes();
    same_where_measured(&on_device(1), &want, |i| i);
    same_where_measured(&on_device(1 << 16), &want, |i| i);
}

negative_control!(
    the_device_marches_the_host_lanes_samples,
    "two samples compared at each other's index",
    expected = "differs",
    {
        let want = on_host_lanes();
        let got = on_device(1);
        // The field varies across the window, so a swapped pair differs somewhere.
        same_where_measured(&got, &want, |i| (i + 9) % want.records.len());
    }
);

/// Marches through `HostLanes` and sets `cancel` after the first batch: a cancel between submissions.
struct CancelsAfterOne<'a> {
    cancel: &'a Cancel,
    calls: std::sync::atomic::AtomicUsize,
}

impl Marching for CancelsAfterOne<'_> {
    fn march(&self, batch: &SurveyBatch<'_>) -> Result<Vec<u32>, engine::field::FieldError> {
        if self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
            self.cancel.set();
        }
        HostLanes.march(batch)
    }
}

#[test]
fn a_cancelled_device_call_goes_on_where_it_stopped() {
    let sim = default_view();
    let want = On(Lanes::inline())
        .stored(&sim, BIG)
        .expect("the host field");
    let marcher = Marcher::new(&sim, BIG, true).expect("the march");
    let slots = SlotBuffers::new(marcher.len(), marcher.len());
    let cancel = Cancel::new();
    let device = Device::new(
        CancelsAfterOne {
            cancel: &cancel,
            calls: Default::default(),
        },
        1,
    );
    let stopped = Batch {
        marcher: &marcher,
        cancel: Some(&cancel),
    };
    assert_eq!(
        device.advance(&stopped, &slots, u32::MAX).expect("a call"),
        Poll::More,
        "a cancelled call is not done"
    );
    let reached = slots.settled();
    assert!(
        reached > 0 && reached < slots.len(),
        "the cancel must fall between submissions, with {reached} of {} settled",
        slots.len()
    );
    let live = Batch {
        marcher: &marcher,
        cancel: None,
    };
    assert_eq!(
        device.advance(&live, &slots, u32::MAX).expect("a call"),
        Poll::Done
    );
    let (outcomes, records) = slots.into_samples().into_iter().unzip();
    let resumed = marcher.stored(outcomes, records).expect("the field");
    same_where_measured(&resumed, &want, |i| i);
}

negative_control!(
    a_cancelled_device_call_goes_on_where_it_stopped,
    "a device call never cancelled settles every slot at once",
    expected = "the cancel must fall between submissions",
    {
        let marcher = Marcher::new(&default_view(), BIG, true).expect("the march");
        let slots = SlotBuffers::new(marcher.len(), marcher.len());
        let live = Batch {
            marcher: &marcher,
            cancel: None,
        };
        Device::new(HostLanes, 1)
            .advance(&live, &slots, u32::MAX)
            .expect("a call");
        let reached = slots.settled();
        assert!(
            reached > 0 && reached < slots.len(),
            "the cancel must fall between submissions, with {reached} of {} settled",
            slots.len()
        );
    }
);

#[test]
fn the_device_refuses_the_rule_it_has_no_entry_for() {
    let mut sim = default_view();
    sim.escape.rule = EscapeRule::Closure;
    let err = match On(Device::new(HostLanes, 1)).stored(&sim, SMALL) {
        Ok(_) => panic!("a rule the survey cannot mark was marched"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("Closure"), "the refusal names the rule: {err}");
}

negative_control!(
    the_device_refuses_the_rule_it_has_no_entry_for,
    "the default rule is not refused",
    expected = "the refusal names the rule",
    {
        let err = match On(Device::new(HostLanes, 1)).stored(&default_view(), SMALL) {
            Ok(_) => "no refusal".to_owned(),
            Err(e) => e.to_string(),
        };
        assert!(err.contains("Closure"), "the refusal names the rule: {err}");
    }
);

// **The progress count with copies.** The criterion, written before the run: a pass over a field of `n` samples at
// `E = 2` marches 3·`n` slots and the job's `(done, total)` ends at `(3n, 3n)`; counted against the pixels, `n`, the bar
// would fill at a third of the work.
//
// **Control:** the same pass checked against `n` fails it.

fn check_copy_progress(expected: u64) {
    let pool = Pool::with_threads(NonZeroUsize::new(2).unwrap()).expect("a pool");
    let cancel = Cancel::new();
    let _ = Cpu
        .supersampled_until(&pool, &default_view(), SIZE, 2, Some(&cancel))
        .expect("a march")
        .expect("not cancelled");
    assert_eq!(
        cancel.progress(),
        (expected, expected),
        "the progress count is not the copies marched"
    );
}

#[test]
fn the_progress_counts_every_copy() {
    check_copy_progress(3 * (SIZE[0] * SIZE[1]) as u64);
}

negative_control!(
    the_progress_counts_every_copy,
    "the count taken in pixels",
    expected = "the progress count is not the copies marched",
    check_copy_progress((SIZE[0] * SIZE[1]) as u64)
);
