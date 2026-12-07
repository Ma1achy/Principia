//! The descriptor's `rho_angle` read from the configuration block's own `(ρ̃, λ̃)`, `Φ`'s vectors (dd_decoder
//! §3.6; `kernel::decode::descriptor::config_angle`), on the CPU at f32 and f64:
//! - `rho_angle_latent_is_beta`: on the latent chart's decode, whose `ρ̃ = cos α·(1, 0)` and `λ̃ = sin α·(cos β, sin β)`
//!   (dd_decoder §3.2), `rho_angle` is the configuration block's `β`, on the circle, within a few ε of it, over
//!   random `z`, and is `config_angle` of the decode's configuration bit for bit; `η_E` (`energy_norm::apply_shared`,
//!   and `apply` through the free blocks) keeps it, bit for bit, since it moves only the momenta.
//! - `rho_angle_shape_pole`: on the shape sphere's exponential map at `(½, ½)`, where the point is `n₀`, at the exact
//!   `λ̃ = 0` pole `n₀ = (+1, ±0, ±0)` `rho_angle` is 0's bits at f32 and f64, at the phases `φ_f = 0`, `0.3` and `2`;
//!   near it, `n₀ = (+1, ε, 0)` and `(+1, 0, ε)` with `|ε|` from `10⁻¹²` to `10⁻⁴`, both signs, the f32 decode's
//!   `rho_angle` is within `4ε₃₂` of `Φ`'s f64 angle (physics measured at most `1.6·10⁻⁷` rad).
//!
//! Control: `rho_angle` read from the f32 decode's re-centred positions (`descriptor::describe`, which reads
//! positions, not `Φ`'s vectors), held to `Φ`'s f64 angle by the same check, is far from it near the pole: `C`'s
//! rounding residue in `λ` swamps `λ̃` there.

use kernel::chart::{Chart, ShapeMap, ShapeSphere};
use kernel::decode::descriptor::{angle, config_angle};
use kernel::decode::energy_norm::{apply, apply_shared};
use kernel::decode::{decode, Decoded, Free, Latent};
use kernel::generated::links::{Defaults, LinkReal};
use kernel::payload::PayloadReal;
use validation::negative_control;

/// The widths checked.
trait Width: LinkReal + PayloadReal + Copy + Into<f64> {
    const EPS: f64;
    const LABEL: &'static str;
    fn of(x: f64) -> Self;
    fn bits(self) -> u64;
}

impl Width for f32 {
    const EPS: f64 = f32::EPSILON as f64;
    const LABEL: &'static str = "f32";
    fn of(x: f64) -> Self {
        x as f32
    }
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
}

impl Width for f64 {
    const EPS: f64 = f64::EPSILON;
    const LABEL: &'static str = "f64";
    fn of(x: f64) -> Self {
        x
    }
    fn bits(self) -> u64 {
        self.to_bits()
    }
}

/// A SplitMix64 stream, for the draws.
struct Draws(u64);

impl Draws {
    /// A value on `[lo, hi)`.
    fn on(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        lo + (hi - lo) * (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The latent decode's `rho_angle` against its `β`, and through `η_E`, at the width `R`; `rewrite` turns each `η_E`
/// result into the decode checked (the identity, or the control's).
fn check_latent<R: Width>(rewrite: fn(Decoded<R>) -> Decoded<R>) {
    let mut draws = Draws(0x0628);
    for _ in 0..512 {
        let z: [R; 8] = core::array::from_fn(|_| R::of(draws.on(-4.0, 4.0)));
        let d = decode::<Defaults, R>(&Latent::new(z));
        let (got, beta) = (d.descriptor.rho_angle, d.config.beta);
        let at = format!("z = {:?} at {}", z.map(Into::into), R::LABEL);
        assert_eq!(
            got.bits(),
            config_angle(&d.config).bits(),
            "rho_angle is not the configuration's at {at}"
        );
        let (g, b): (f64, f64) = (got.into(), beta.into());
        // `β = z_β` is periodic, anywhere on the line: the two compared on the circle.
        let tau = std::f64::consts::TAU;
        let off = (g - b) - tau * ((g - b) / tau).round();
        assert!(
            off.abs() <= 16.0 * R::EPS * b.abs().max(1.0),
            "rho_angle {g:e} is not β = {b:e} at {at}"
        );
        let e = R::of(Into::<f64>::into(d.descriptor.V_0) + 0.5);
        for (name, (n, _)) in [
            ("apply_shared", apply_shared(d, Some(e), false)),
            (
                "apply",
                apply(&mut Free::<Defaults>::new(), d, Some(e), false),
            ),
        ] {
            let n = rewrite(n);
            assert_eq!(
                n.descriptor.rho_angle.bits(),
                got.bits(),
                "{name}'s η_E changed rho_angle at {at}"
            );
        }
    }
}

#[test]
fn rho_angle_latent_is_beta() {
    check_latent::<f32>(|n| n);
    check_latent::<f64>(|n| n);
}

/// `n` with its descriptor rewritten by `describe` from its positions, not from `Φ`'s vectors.
#[cfg(feature = "controls")]
fn positional<R: Width>(n: Decoded<R>) -> Decoded<R> {
    Decoded {
        descriptor: kernel::decode::descriptor::describe(&n.ic),
        ..n
    }
}

negative_control!(
    rho_angle_latent_is_beta,
    "an η_E that rewrites rho_angle from the positions, not the configuration block, must be found",
    expected = "η_E changed rho_angle",
    {
        check_latent::<f32>(positional::<f32>);
        check_latent::<f64>(positional::<f64>);
    }
);

/// The shape sphere at `n₀`, phase `phase`, its masses unequal so that `C`'s residue is not 0.
fn sphere(n0: [f32; 3], phase: f32) -> ShapeSphere<f32> {
    ShapeSphere {
        map: ShapeMap::Exponential,
        n0,
        e1: [0.0, 1.0, 0.0],
        e2: [0.0, 0.0, 1.0],
        scale: 1.0,
        inertia: 1.0,
        phase,
        z_mass: [0.7, -0.4],
        z_mom: [0.1, -0.2, 0.3, 0.05],
    }
}

/// `Φ`'s angle at f64: the f64 decode's configuration block, [`angle`] of its `ρ̃ × λ̃` and `ρ̃ · λ̃`, formed here.
fn phi_angle(c: &ShapeSphere<f32>) -> f64 {
    let k = c.decode::<Defaults, f64>(0.5, 0.5).config;
    let (r, l) = (k.rho_t, k.lambda_t);
    angle(r[0] * l[1] - r[1] * l[0], r[0] * l[0] + r[1] * l[1])
}

/// The phases.
const PHASES: [f32; 3] = [0.0, 0.3, 2.0];

/// The near-pole points: `(+1, ε, 0)` and `(+1, 0, ε)`, both signs, `|ε|` from `10⁻¹²` to `10⁻⁴`, at each phase.
fn near_pole() -> Vec<ShapeSphere<f32>> {
    let mut out = Vec::new();
    for phase in PHASES {
        for k in 0..=8 {
            let e = 10f32.powi(-12 + k);
            for eps in [e, -e] {
                out.push(sphere([1.0, eps, 0.0], phase));
                out.push(sphere([1.0, 0.0, eps], phase));
            }
        }
    }
    out
}

/// `got`, an f32 `rho_angle` at `c`, against `Φ`'s f64 angle within `4ε₃₂`, a whole turn apart counted as none.
fn check_phi(c: &ShapeSphere<f32>, who: &str, got: f32) {
    let truth = phi_angle(c);
    let tau = std::f64::consts::TAU;
    let d = (f64::from(got) - truth).rem_euclid(tau);
    let d = d.min(tau - d);
    assert!(
        d <= 4.0 * f64::from(f32::EPSILON) * truth.abs().max(1.0),
        "the {who} rho_angle {got:e} at n₀ = {:?}, φ_f = {} is not Φ's f64 angle {truth:e}",
        c.n0,
        c.phase
    );
}

#[test]
fn rho_angle_shape_pole() {
    for phase in PHASES {
        for zeros in [[0.0f32, 0.0], [0.0, -0.0], [-0.0, 0.0], [-0.0, -0.0]] {
            let c = sphere([1.0, zeros[0], zeros[1]], phase);
            let (d32, d64) = (
                c.decode::<Defaults, f32>(0.5, 0.5),
                c.decode::<Defaults, f64>(0.5, 0.5),
            );
            assert_eq!(
                [d32.config.lambda_t, d64.config.lambda_t.map(|x| x as f32)]
                    .map(|v| v.map(f32::abs)),
                [[0.0; 2]; 2],
                "Φ's λ̃ at n₀ = {:?} is not 0",
                c.n0
            );
            assert_eq!(
                (
                    d32.descriptor.rho_angle.to_bits(),
                    d64.descriptor.rho_angle.to_bits()
                ),
                (0, 0),
                "rho_angle at the λ̃ = 0 pole n₀ = {:?}, φ_f = {phase} is not 0's bits",
                c.n0
            );
        }
    }
    for c in near_pole() {
        check_phi(
            &c,
            "f32 decode's",
            c.decode::<Defaults, f32>(0.5, 0.5).descriptor.rho_angle,
        );
    }
}

negative_control!(
    rho_angle_shape_pole,
    "rho_angle read from the re-centred positions must be found far from Φ's near the λ̃ = 0 pole",
    expected = "is not Φ's f64 angle",
    for c in near_pole() {
        check_phi(
            &c,
            "positional",
            kernel::decode::descriptor::describe(&c.decode::<Defaults, f32>(0.5, 0.5).ic).rho_angle,
        );
    }
);

/// `rho_angle` on the axis and at the pole, written from dd_decoder §3.6's case-by-case definition and
/// §3.2's image of π, `π̂`, not from the implementation:
/// - `π̂` is §3.2's image of π: π rounded toward zero at f32 (f32's nearest π lies above π, so it is that value's
///   predecessor) and π's nearest value at f64;
/// - **antiparallel** (`ρ × λ = 0`, `ρ · λ < 0`): exactly `π̂`, whatever the sign of the zero `ρ × λ`
///   (`axis_antiparallel`);
/// - **parallel, or the pole** (`ρ × λ = 0`, `ρ · λ ≥ 0`): exactly 0, the poles where a −0 `ρ · λ` would make the CPU's
///   `atan2` read π included (`axis_parallel_and_pole`);
/// - **elsewhere**: `atan2(ρ × λ, ρ · λ)` on `(−π̂, π̂]` at each precision, a value just above the axis taken down to
///   `π̂` and one just below it, which stands for −π, read as `π̂`; every value of a sweep through the half turn lies
///   in `(−π̂, π̂]` and within the round-off of the angle (`rho_angle_half_turn`).
///
/// Each check runs at f64 and f32. Each negative control runs the same check on a descriptor whose
/// `rho_angle` is the bare `atan2(ρ × λ, ρ · λ)` at the precision, the value §3.6 says is not taken on the axis.
mod rho_angle_axis {
    use kernel::decode::descriptor::describe;
    use kernel::decode::Ic;
    use kernel::generated::links::LinkReal;
    use kernel::payload::{ICDescriptorOf, PayloadReal};
    use validation::negative_control;

    trait Fp: LinkReal + PayloadReal + std::fmt::Debug + Copy + PartialEq + 'static {
        const EPS: f64;
        fn of(x: f64) -> Self;
        fn f(self) -> f64;
        fn bits(self) -> u64;
        /// `π̂`, written here from the rule, not read from the code.
        fn pi_hat() -> Self;
    }

    impl Fp for f64 {
        const EPS: f64 = f64::EPSILON;
        fn of(x: f64) -> Self {
            x
        }
        fn f(self) -> f64 {
            self
        }
        fn bits(self) -> u64 {
            self.to_bits()
        }
        fn pi_hat() -> Self {
            // π's nearest f64.
            std::f64::consts::PI
        }
    }

    impl Fp for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        fn of(x: f64) -> Self {
            x as f32
        }
        fn f(self) -> f64 {
            self as f64
        }
        fn bits(self) -> u64 {
            self.to_bits() as u64
        }
        fn pi_hat() -> Self {
            // f32's nearest π lies above π (3.14159274… > 3.14159265…), so π rounded toward zero is its predecessor.
            let nearest = std::f32::consts::PI;
            assert!(nearest as f64 > std::f64::consts::PI);
            f32::from_bits(nearest.to_bits() - 1)
        }
    }

    type Describe<R> = fn(&Ic<R>) -> ICDescriptorOf<R>;

    /// An IC at rest with masses `m` and positions `r`, each written exactly at `R` (the zeros keep their signs).
    fn ic<R: Fp>(m: [f64; 3], r: [[f64; 2]; 3]) -> Ic<R> {
        Ic {
            m: m.map(R::of),
            r: r.map(|v| v.map(R::of)),
            p: [[R::of(0.0); 2]; 3],
        }
    }

    /// Equal inner masses with `r₀ = −r₁`: the inner pair's centre of mass is exactly the origin, so `λ = r₂` exactly.
    const M: [f64; 3] = [0.25, 0.25, 0.5];

    /// The descriptor's `rho_angle` on `(m, r)` is exactly `want`'s bits.
    fn check_exact<R: Fp>(desc: Describe<R>, m: [f64; 3], r: [[f64; 2]; 3], want: R, case: &str) {
        let got = desc(&ic::<R>(m, r)).rho_angle;
        assert!(
            got.bits() == want.bits(),
            "rho_angle = {got:?}, not {want:?} ({case}) at m = {m:?}, r = {r:?}, {}",
            R::NAME
        );
    }

    // ── Antiparallel: π̂ whatever the sign of the zero cross product ─────────────────────────────────────────────────

    /// Collinear ICs on the x axis, `λ` along `−ρ`; the `y` zeros written `+0` and `−0`, so `ρ × λ` is `+0` or `−0`.
    fn antiparallel<R: Fp>(desc: Describe<R>) {
        let pi = R::pi_hat();
        for (y0, y1, y2) in [
            (0.0, 0.0, 0.0),
            (-0.0, -0.0, -0.0),
            (0.0, -0.0, 0.0),
            (-0.0, 0.0, -0.0),
            (0.0, 0.0, -0.0),
        ] {
            // ρ = (1, ±0), λ = (−1, ±0); and mirrored in x, ρ = (−1, ±0), λ = (1, ±0).
            check_exact(
                desc,
                M,
                [[-0.5, y0], [0.5, y1], [-1.0, y2]],
                pi,
                "antiparallel",
            );
            check_exact(
                desc,
                M,
                [[0.5, y0], [-0.5, y1], [1.0, y2]],
                pi,
                "antiparallel",
            );
        }
        // Unequal masses, the bodies anywhere on a line through the origin at y = 0: λ antiparallel to ρ.
        check_exact(
            desc,
            [0.25, 0.35, 0.4],
            [[1.0, 0.0], [-1.0, 0.0], [2.0, 0.0]],
            pi,
            "antiparallel",
        );
        // Along the y axis: ρ = (±0, 1), λ = (±0, −1).
        check_exact(
            desc,
            M,
            [[0.0, -0.5], [-0.0, 0.5], [0.0, -1.0]],
            pi,
            "antiparallel",
        );
        check_exact(
            desc,
            M,
            [[-0.0, -0.5], [0.0, 0.5], [-0.0, -1.0]],
            pi,
            "antiparallel",
        );
    }

    #[test]
    fn axis_antiparallel() {
        antiparallel::<f64>(describe::<f64>);
        antiparallel::<f32>(describe::<f32>);
    }

    /// The descriptor with `rho_angle` the bare `atan2(ρ × λ, ρ · λ)`, its operands computed at `R` from §3.6's formulas.
    #[cfg(feature = "controls")]
    fn bare_atan2<R: Fp>(c: &Ic<R>) -> ICDescriptorOf<R> {
        let mut d = describe(c);
        let [m0, m1, _] = c.m;
        let m01 = m0 + m1;
        let rho = [c.r[1][0] - c.r[0][0], c.r[1][1] - c.r[0][1]];
        let lam = [
            c.r[2][0] - (m0 * c.r[0][0] + m1 * c.r[1][0]) / m01,
            c.r[2][1] - (m0 * c.r[0][1] + m1 * c.r[1][1]) / m01,
        ];
        let cross = rho[0] * lam[1] - rho[1] * lam[0];
        let dot = rho[0] * lam[0] + rho[1] * lam[1];
        // atan2 of the R values, correctly signed zeros kept, rounded once to R.
        d.rho_angle = R::of(cross.f().atan2(dot.f()));
        d
    }

    negative_control!(
        axis_antiparallel,
        "rho_angle the bare atan2, −π on a −0 cross product",
        expected = "(antiparallel) at m",
        antiparallel::<f64>(bare_atan2::<f64>)
    );

    // ── Parallel and the poles: exactly 0 ────────────────────────────────────────────────────────────────────────────

    fn parallel_and_pole<R: Fp>(desc: Describe<R>) {
        let zero = R::of(0.0);
        // Parallel: ρ = (1, ±0), λ = (1, ±0), so ρ × λ = ±0 and ρ · λ > 0.
        for (y0, y1, y2) in [(0.0, 0.0, 0.0), (-0.0, -0.0, -0.0), (0.0, -0.0, -0.0)] {
            let r = [[-0.5, y0], [0.5, y1], [1.0, y2]];
            let got = desc(&ic::<R>(M, r)).rho_angle;
            assert!(
                got == zero,
                "rho_angle = {got:?}, not 0 (parallel) at r = {r:?}, {}",
                R::NAME
            );
        }
        // The pole ρ = 0 (r₀ = r₁), with λ in the third quadrant: ρ · λ = (+0)(−1) + (+0)(−1) = −0 and ρ × λ = +0, where
        // the CPU's atan2(+0, −0) is π.
        let poles = [
            [[0.3, 0.2], [0.3, 0.2], [-1.0, -1.0]],
            [[0.0, 0.0], [0.0, 0.0], [-1.0, -2.0]],
            [[0.0, 0.0], [0.0, 0.0], [-1.0, 0.5]],
            [[0.0, 0.0], [0.0, 0.0], [1.0, 1.0]],
            // The pole λ = 0 (r₂ at the inner pair's centre of mass, the origin, written −0): λ = (−0, −0), ρ = (1, 0),
            // so ρ · λ = −0.
            [[-0.5, 0.0], [0.5, 0.0], [-0.0, -0.0]],
            [[-0.5, 0.0], [0.5, 0.0], [0.0, 0.0]],
            // Both: every body at the origin.
            [[0.0, 0.0], [0.0, 0.0], [-0.0, -0.0]],
        ];
        for r in poles {
            let got = desc(&ic::<R>(M, r)).rho_angle;
            assert!(
                got == zero,
                "rho_angle = {got:?}, not 0 (the pole) at r = {r:?}, {}",
                R::NAME
            );
        }
    }

    #[test]
    fn axis_parallel_and_pole() {
        parallel_and_pole::<f64>(describe::<f64>);
        parallel_and_pole::<f32>(describe::<f32>);
    }

    negative_control!(
        axis_parallel_and_pole,
        "rho_angle the bare atan2, π at the pole with a −0 dot product",
        expected = "not 0 (the pole)",
        parallel_and_pole::<f64>(bare_atan2::<f64>)
    );

    // ── Off the axis: (−π̂, π̂] at each precision ─────────────────────────────────────────────────────────────────────

    fn half_turn<R: Fp>(desc: Describe<R>) {
        let pi = R::pi_hat();
        // Just off the antiparallel axis, on either side: the angle is within a hair of ±π, nearer π or −π than any other
        // value of R, so §3.6 gives π̂ on both sides (above: atan2 taken down to π̂; below: at or below −π̂, read as π̂).
        let hair = if R::NAME == "f32" { 1e-10 } else { 1e-20 };
        for y in [hair, -hair] {
            check_exact(
                desc,
                M,
                [[-0.5, 0.0], [0.5, 0.0], [-1.0, y]],
                pi,
                "next to the half turn",
            );
        }
        // A sweep through the circle, densest near ±π: λ = (cos θ, sin θ), ρ = (1, 0), so the angle is θ.
        let mut thetas = Vec::new();
        for k in 0..=200 {
            thetas.push(-std::f64::consts::PI + std::f64::consts::TAU * k as f64 / 200.0);
        }
        for k in 1..=60 {
            let d = 2f64.powi(-k);
            thetas.extend([std::f64::consts::PI - d, -std::f64::consts::PI + d]);
        }
        for th in thetas {
            let lam = [R::of(th.cos()), R::of(th.sin())];
            let r = [[-0.5, 0.0], [0.5, 0.0], [lam[0].f(), lam[1].f()]];
            let got = desc(&ic::<R>(M, r)).rho_angle;
            let (g, p) = (got.f(), pi.f());
            assert!(
                g > -p && g <= p,
                "rho_angle = {g} outside (−π̂, π̂] = (−{p}, {p}] at θ = {th}, {}",
                R::NAME
            );
            // The angle of the vector as written at R, in f64; compared on the circle.
            let want = lam[1].f().atan2(lam[0].f());
            let diff = (g - want).abs();
            let diff = diff.min(std::f64::consts::TAU - diff);
            assert!(
                diff <= 8.0 * R::EPS * std::f64::consts::PI,
                "rho_angle = {g}, not the angle {want} at θ = {th}, {}",
                R::NAME
            );
        }
    }

    #[test]
    fn rho_angle_half_turn() {
        half_turn::<f64>(describe::<f64>);
        half_turn::<f32>(describe::<f32>);
    }

    negative_control!(
        rho_angle_half_turn,
        "rho_angle the bare atan2 at f32, whose nearest π lies above π̂",
        expected = "(next to the half turn) at m",
        half_turn::<f32>(bare_atan2::<f32>)
    );
}
