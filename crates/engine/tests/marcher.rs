//! `engine::field::Marcher`: the CPU march one sample at a time, for a caller with no worker threads.
//!
//! **The criterion, written before the run:** on the app's zero view (the latent chart `z_α × z_β`, `z₀` at the
//! origin, horizon 50) at 8 × 8 samples, the samples asked for one at a time in reverse index order and stored at
//! their own index give, for every sample, the outcome and the record `Cpu`'s `stored` gives, equal field for field,
//! and the same read side values. No tolerance: the two run the same code.
//!
//! **Control:** two samples stored at each other's index fail it, naming the index.

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::{Cpu, FieldBackend, Marcher, Stored};
use engine::first_slice::Quad;
use kernel::chart::Latent;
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
    let marcher = Marcher::new(&sim, Window::SQUARE, SIZE, true).expect("the march");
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
    Cpu.stored(&zero_view(), Window::SQUARE, SIZE)
        .expect("the CPU field")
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
