//! The host export decoder (render contract Part 5 (c); RQ-217; TASK-M1-08), generated from the layout table into
//! `engine::export`: a synthetic sample decodes to every ledger field, each through its accessor, the vectors
//! flattened, the shadow from the stored struct and the descriptor's fields from the descriptor (REQ-GEN-010). Each
//! test has a registered negative control (R-176).

use engine::export::{decode, Decoded};
use kernel::payload::*;
use validation::negative_control;

/// A sample with every stored field set: its `SimStateFTLE`, word and `ICDescriptor`.
fn sample() -> (SimStateFTLE, [u32; 4], ICDescriptor) {
    let mut s = SimStateFTLE {
        r: [[1.0, 2.0], [3.0, 4.0], [5.0, 6.5]],
        p: [[0.5, 0.25], [-0.5, 0.75], [0.0, -1.0]],
        r_sh: [[1.5, 2.0], [3.0, 4.0], [5.0, 6.5]],
        p_sh: [[0.5, 0.25], [-0.5, 0.75], [0.0, -1.25]],
        S: 0.75,
        theta: -7.0,
        mean_y: 0.125,
        C_ty: 3.0,
        E_0: -2.5,
        Lz_0: 0.5,
        total_substeps: 1000,
        closure_min: 0.0625,
        closure_step: 77,
        ..SimStateFTLE::default()
    };
    s.packed_a = set_state(s.packed_a, STATE_COLLISION);
    s.packed_a = set_detail(s.packed_a, 1);
    s.packed_a = set_saturated(s.packed_a, true);
    s.packed_a = set_dmin_pair(s.packed_a, 2);
    s.packed_a = set_last_symbol(s.packed_a, 3);
    s.packed_a = insert(s.packed_a, u32::from(f32_to_f16_bits(1.5)), 16, 16);
    s.packed_b = pack_packed_b(0.25, 0.375);
    s.times = pack_times(400, 120);
    let word = fgw_pack([7, 8, 9, 10], 12);
    let ic = ICDescriptor {
        m0: 1.0,
        m1: 2.0,
        m2: 3.0,
        rho_angle: 0.5,
        r_min_pair_0: 0.25,
        ..ICDescriptor::default()
    };
    (s, word, ic)
}

fn params() -> ReadParams {
    ReadParams {
        dt_macro: 0.01,
        delta_0: 1e-6,
        n_renorm: 16,
        horizon_steps: 1000,
        delta_sync: 0.125,
    }
}

/// `d`, decoded from [`sample`], holds every field the sample stores, and the drifts the read side derives.
fn check_decoded(d: &Decoded) {
    let (s, word, ic) = sample();
    assert_eq!(
        (d.state, d.detail, d.saturated, d.dmin_pair, d.last_symbol),
        (STATE_COLLISION, 1, true, 2, 3),
        "the descriptor's fields"
    );
    assert_eq!(
        (d.d_min, d.dE_max, d.dLz_max),
        (1.5, 0.25, 0.375),
        "the f16 latches"
    );
    assert_eq!((d.t_end_step, d.t_dmin_step), (400, 120), "the times");
    assert_eq!(
        (d.total_substeps, d.closure_step),
        (1000, 77),
        "the counters"
    );
    assert_eq!(d.r, [1.0, 2.0, 3.0, 4.0, 5.0, 6.5], "`r` flattened");
    assert_eq!(
        d.p_sh,
        [0.5, 0.25, -0.5, 0.75, 0.0, -1.25],
        "the shadow's `p_sh`"
    );
    assert_eq!((d.length, d.payload), (12, 10), "the word's `.w` fields");
    assert_eq!(
        (d.m2, d.rho_angle, d.r_min_pair_0),
        (3.0, 0.5, 0.25),
        "the descriptor"
    );
    assert_eq!((d.S, d.theta, d.E_0), (0.75, -7.0, -2.5), "the scalars");
    let m = [ic.m0, ic.m1, ic.m2];
    assert_eq!(
        d.energy_drift.to_bits(),
        energy_drift(s.r, s.p, m, s.E_0).to_bits(),
        "`energy_drift`"
    );
    assert_eq!(fgw_length_raw(word), d.length, "the word's length");
}

#[test]
fn export_decodes_every_field() {
    let (s, word, ic) = sample();
    check_decoded(&decode(&s, word, &ic, &params()));
}

negative_control!(
    export_decodes_every_field,
    "a sample whose word holds another length decodes another length",
    expected = "the word's `.w` fields",
    {
        let (s, _, ic) = sample();
        check_decoded(&decode(&s, fgw_pack([7, 8, 9, 10], 13), &ic, &params()));
    }
);

/// The host decoder reads every ledger field and the stored and derived values.
/// The f32 bound on a derived value is the test's first-order forward error, `ops · u · Σ|terms|`, `u = 2⁻²⁴`,
/// with its operation counts (`ftle` 40, the drifts 30, `diffusion` 10). Each test has a registered negative control
/// .
mod export_decoder {
    use engine::export::{decode, Decoded};
    use kernel::payload::*;
    use validation::negative_control;

    const U: f64 = 1.0 / 16_777_216.0;

    /// Hand configuration A (masses 1, 1, 2): K = 1, V = −(1/2 + 2 + 2) = −4.5, H = −3.5; L_z = 1 + 1 = 2.
    const R: [[f32; 2]; 3] = [[1.0, 0.0], [-1.0, 0.0], [0.0, 0.0]];
    const P: [[f32; 2]; 3] = [[0.0, 1.0], [0.0, -1.0], [0.0, 0.0]];

    /// The hand-filled sample: state, word, descriptor and read parameters.
    struct Sample {
        s: SimStateFTLE,
        word: [u32; 4],
        ic: ICDescriptor,
        params: ReadParams,
    }

    fn sample() -> Sample {
        let mut r_sh = R;
        r_sh[0][0] += 0.5; // δ = 0.5
        let mut p_sh = P;
        p_sh[2] = [0.0, 0.0];
        let packed_a = 2 | (1 << 3) | (1 << 5) | (2 << 6) | (3 << 8) | (0x3800 << 16);
        let s = SimStateFTLE {
            r: R,
            p: P,
            r_sh,
            p_sh,
            S: 1.75,
            theta: 0.5,
            mean_y: 0.25,
            C_ty: 3.0,
            E_0: -3.25,
            Lz_0: 1.5,
            packed_a,
            // dE_max 0.25 and dLz_max 2.0 in the `log16` form (payload §2): 0x3400 and 0x4000 in binary16 before.
            packed_b: 0x5e01 | (0x6101 << 16),
            times: 30 | (7 << 16),
            total_substeps: 1000,
            budget_bits: 0,
            dE_reg: 0,
            closure_min: 0.125,
            closure_step: 9,
            _reserved: 0,
            coll_floor_bits: 0,
            _nhat_lag_0: 0.0,
            _nhat_lag_1: 0.0,
            _nhat_lag_2: 0.0,
            _dmin_d2: 0,
            _march_bits: 0,
            _tail: [],
        };
        let ic = ICDescriptor {
            m0: 1.0,
            m1: 1.0,
            m2: 2.0,
            q_mass: 0.375,
            rho_mag: 1.25,
            lambda_mag: 0.625,
            rho_ratio: 2.5,
            rho_angle: 0.875,
            K_0: 3.5,
            V_0: -4.75,
            virial_ratio: 0.4375,
            r_min_pair_0: 0.3125,
            ..ICDescriptor::default()
        };
        Sample {
            s,
            word: [0x1234_5678, 0x9abc_def0, 0x0fed_cba9, (5 << 25) | 0x0123],
            ic,
            params: ReadParams {
                dt_macro: 0.125,
                delta_0: 0.0625, // δ/δ₀ = 8
                n_renorm: 16,
                horizon_steps: 1000,
                delta_sync: 0.125,
            },
        }
    }

    fn decoded(x: &Sample) -> Decoded {
        decode(&x.s, x.word, &x.ic, &x.params)
    }

    fn flat(v: [[f32; 2]; 3]) -> [u32; 6] {
        [v[0][0], v[0][1], v[1][0], v[1][1], v[2][0], v[2][1]].map(f32::to_bits)
    }

    fn near(got: f32, want: f64, mag: f64, ops: u32) -> bool {
        let g = f64::from(got);
        g.is_finite() && (g - want).abs() <= f64::from(ops) * U * mag
    }

    // ── Every ledger field, in order ──────────────────────────────────────────────────────────────────────────────────

    /// The members of `Decoded`, in declaration order, from its pretty `Debug` form (one member a line, 4 spaces in).
    fn members(d: &Decoded) -> Vec<String> {
        format!("{d:#?}")
            .lines()
            .filter_map(|l| {
                let rest = l.strip_prefix("    ")?;
                if rest.starts_with(' ') {
                    return None;
                }
                let (name, _) = rest.split_once(": ")?;
                Some(name.to_owned())
            })
            .collect()
    }

    fn check_every_field(d: &Decoded, ledger: &[&str]) {
        assert_eq!(
            members(d),
            ledger,
            "the export decoder's members are not the ledger's fields, in order"
        );
    }

    fn ledger_names() -> Vec<&'static str> {
        ledger::layout()
            .entries
            .iter()
            .map(|e| e.name.expect("named"))
            .collect()
    }

    #[test]
    fn decoder_decodes_every_ledger_field() {
        let names = ledger_names();
        for f in [
            "r_sh",
            "p_sh",
            "rho_angle",
            "r_min_pair_0",
            "payload",
            "length",
        ] {
            assert!(names.contains(&f), "`{f}` is not a ledger field");
        }
        check_every_field(&decoded(&sample()), &names);
    }

    negative_control!(
        decoder_decodes_every_ledger_field,
        "a ledger with one more field than the decoder decodes is not covered",
        expected = "the export decoder's members are not the ledger's fields",
        {
            let mut names = ledger_names();
            names.push("extra");
            check_every_field(&decoded(&sample()), &names)
        }
    );

    // ── Each value ────────────────────────────────────────────────────────────────────────────────────────────────────

    /// `d` is `x` decoded: each field the value `x` stores at its place, or its payload §5 formula.
    fn check_values(x: &Sample, d: &Decoded) {
        let s = &x.s;
        // Stored scalars and vectors (payload §1), flat (§3.8); the shadow as stored.
        assert_eq!(d.r.map(f32::to_bits), flat(s.r), "r");
        assert_eq!(d.p.map(f32::to_bits), flat(s.p), "p");
        assert_eq!(
            d.r_sh.map(f32::to_bits),
            flat(s.r_sh),
            "r_sh is not the stored shadow"
        );
        assert_eq!(
            d.p_sh.map(f32::to_bits),
            flat(s.p_sh),
            "p_sh is not the stored shadow"
        );
        for (name, got, want) in [
            ("S", d.S, 1.75),
            ("theta", d.theta, 0.5),
            ("mean_y", d.mean_y, 0.25),
            ("C_ty", d.C_ty, 3.0),
            ("E_0", d.E_0, -3.25),
            ("Lz_0", d.Lz_0, 1.5),
            ("closure_min", d.closure_min, 0.125),
            // 16-bit fields, by their known bits: d_min binary16, the drifts `log16`.
            ("d_min", d.d_min, 0.5),
            ("dE_max", d.dE_max, 0.25),
            ("dLz_max", d.dLz_max, 2.0),
        ] {
            assert_eq!(
                got.to_bits(),
                f32::to_bits(want),
                "{name} is {got}, not {want}"
            );
        }
        // Packed bits (payload §2, §3).
        for (name, got, want) in [
            ("total_substeps", d.total_substeps, 1000),
            ("closure_step", d.closure_step, 9),
            ("state", d.state, 2),
            ("detail", d.detail, 1),
            ("dmin_pair", d.dmin_pair, 2),
            ("last_symbol", d.last_symbol, 3),
            ("t_end_step", d.t_end_step, 30),
            ("t_dmin_step", d.t_dmin_step, 7),
            ("payload", d.payload, 0x0123),
            ("length", d.length, 5),
        ] {
            assert_eq!(got, want, "{name} is {got}, not {want}");
        }
        assert!(d.saturated, "saturated is not the stored bit");
        // The twelve ICDescriptor fields as stored.
        let ic = &x.ic;
        for (name, got, want) in [
            ("m0", d.m0, ic.m0),
            ("m1", d.m1, ic.m1),
            ("m2", d.m2, ic.m2),
            ("q_mass", d.q_mass, ic.q_mass),
            ("rho_mag", d.rho_mag, ic.rho_mag),
            ("lambda_mag", d.lambda_mag, ic.lambda_mag),
            ("rho_ratio", d.rho_ratio, ic.rho_ratio),
            ("rho_angle", d.rho_angle, ic.rho_angle),
            ("K_0", d.K_0, ic.K_0),
            ("V_0", d.V_0, ic.V_0),
            ("virial_ratio", d.virial_ratio, ic.virial_ratio),
            ("r_min_pair_0", d.r_min_pair_0, ic.r_min_pair_0),
        ] {
            assert_eq!(
                got.to_bits(),
                want.to_bits(),
                "{name} is {got}, not the stored {want}"
            );
        }
        // Derived (payload §5), in f64.
        let n = 30.0;
        let dt = f64::from(x.params.dt_macro);
        let l = (0.5f64 / f64::from(x.params.delta_0)).ln();
        let ftle = (1.75 + l) / (n * dt);
        assert!(
            near(d.ftle, ftle, (1.75 + l.abs() + 1.0) / (n * dt), 40),
            "ftle is {}, not (S + ln(δ/δ₀))/(n·dt) = {ftle}",
            d.ftle
        );
        assert!(
            near(d.energy_drift, -0.25, 1.0 + 4.5 + 3.25, 30),
            "energy_drift is {}, not H − E_0 = −0.25",
            d.energy_drift
        );
        assert!(
            near(d.Lz_drift, 0.5, 2.0 + 1.5, 30),
            "Lz_drift is {}, not L_z − Lz_0 = 0.5",
            d.Lz_drift
        );
        let diffusion = 3.0 / (dt * dt * n * (n * n - 1.0) / 12.0);
        assert!(
            near(d.diffusion, diffusion, diffusion, 10),
            "diffusion is {}, not C_ty / C_tt(n) = {diffusion}",
            d.diffusion
        );
    }

    #[test]
    fn decoder_values_are_the_stored_and_derived() {
        let x = sample();
        check_values(&x, &decoded(&x));
    }

    negative_control!(
        decoder_values_are_the_stored_and_derived,
        "a decoder giving `rho_ratio` for `rho_angle` decodes another descriptor field",
        expected = "rho_angle is 2.5, not the stored 0.875",
        {
            let x = sample();
            let mut d = decoded(&x);
            d.rho_angle = d.rho_ratio;
            check_values(&x, &d)
        }
    );

    /// a decoder reading the state for the shadow is caught.
    #[cfg(feature = "controls")]
    mod decoder_values_are_the_stored_and_derived_shadow {
        use super::*;

        negative_control!(
            decoder_values_are_the_stored_and_derived,
            "a decoder giving `r` for `r_sh` does not decode the stored shadow",
            expected = "r_sh is not the stored shadow",
            {
                let x = sample();
                let mut d = decoded(&x);
                d.r_sh = d.r;
                check_values(&x, &d)
            }
        );
    }

    /// A decoder that takes `length` from the bits below `payload`'s top is caught.
    #[cfg(feature = "controls")]
    mod decoder_values_are_the_stored_and_derived_word {
        use super::*;

        negative_control!(
            decoder_values_are_the_stored_and_derived,
            "a `length` read from bits 24–30 is not the stored length",
            expected = "length is 10, not 5",
            {
                let x = sample();
                let mut d = decoded(&x);
                d.length = (x.word[3] >> 24) & 0x7f;
                check_values(&x, &d)
            }
        );
    }
}
