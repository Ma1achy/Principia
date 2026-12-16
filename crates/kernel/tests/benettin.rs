//! The Benettin FTLE shadow (`kernel::driver::benettin`; dd_integrator §2, §3.4, §3.8, §5 tests 10 and 11;
//! integrator_contract Part 5; payload §5):
//! - `shadow_not_in_pool` (dd test 11): the FTLE tier's sample is the base tier's, bit for bit, and the
//!   state it gives the colour/spread pool is its own `(r, p)`, never the shadow's, which a scrambled shadow leaves
//!   unchanged; the read side's sample agrees.
//! - `shadow_own_projection`: the sample and its shadow, whose roundoff differs (unequal masses, so the
//!   shadow's CoM starts off the origin), each project with their own `R_com`; the shadow's FTLE is bit for bit that of
//!   a reference that marches the shadow apart through its own cadence, and differs from one where the shadow inherits
//!   the sample's projection.
//! - `benettin_ftle` (dd test 10): halving `‖δ₀‖` and doubling `n_renorm` leave `λ_T` within the proposed
//!   tolerance on the Kepler-embedded orbit and the Burrau IC at f32 and f64; `λ_T ≈ 0` on the
//!   Kepler-embedded orbit (it falls as `T` doubles) and large on Burrau (at least five times it); a read between renormalisation boundaries is not biased low; the read is
//!   NaN without a completed renormalisation or on a failed sample, and agrees with the generated read side at f32.
//! - `shadow_lockstep`: where the sample's `done` cuts a macro-step short, the shadow stops at the same substep, and that
//!   macro-step, not completed, is not counted towards a renormalisation; in each form, the displacement forms' joint
//!   march included.
//! - `shadow_forms_agree`: at f64, where rounding is far below the separation, both
//!   displacement forms, (a1) and (a2), marched by the joint step, read the absolute form's `λ_T`, to rounding: the
//!   joint step is the same discrete map's separation, formed another way.
//! - `shadow_terminal_only_watches`: at a nonzero `r_coll` that only the shadow
//!   comes inside, the shadow's detector fires and the shadow marches on, bit for bit as at `r_coll = 0`; the sample is
//!   untouched and its FTLE valid and finite.
//! - `shadow_failed_sum`: at a nonzero `r_coll`, a shadow whose sum goes non-finite
//!   stores the failed-state values, never NaN: `S` the mark `s_failed` and `r_sh`, `p_sh` the sample's own;
//!   `ftle_valid` is false and `ftle` NaN, in the kernel's read and the generated read side; the sample is untouched.
//! - `shadow_tiny_delta0_finite` (the mark's boundary): a finite finalised sum is not marked where `δ·δ₀`
//!   would underflow, and `‖δ₀‖ = 0` is.
//!
//! **Domain** (pitfalls §10): Yoshida-4, the steppers' march at `r_coll = 0`, so no terminal fires, but for the two
//! shadow-terminal tests, which run the close pair at a nonzero `r_coll`; the orbits are
//! `validation::measure::benettin`'s, which the calibration gate runs.

use kernel::driver::march::march_detecting;
use std::cell::RefCell;

use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::driver::advance::{Advance, AdvanceParams, Cadence};
use kernel::driver::benettin::{
    completed_renorms, delta, ftle, ftle_read, offset, pool_member, s_failed, sum_failed, Absolute,
    Benettin, BenettinParams, CancellationFree, Displacement, Plain, ShadowForm,
};
use kernel::driver::cadence::monitored;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::march::{CoMarch, WrapperReal, WrapperUniforms};
use kernel::driver::project::ComProjection;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::{Geom, State};
use kernel::payload::{
    sd_state, set_state, sim_state_from_ftle, tm_t_end_step, ReadParams, SimStateBaseOf,
    SimStateFTLEOf, STATE_COLLISION, STATE_SIM_FAILED, S_FAILED_BITS,
};
use spirv_std::num_traits::Float;
use validation::drift::{ic_at, sim_key, AsR};
use validation::measure::benettin::{
    burrau, kepler_embedded, lagrange, measure, Orbit, Precision, Test10, PROPOSED_DELTA_0,
    PROPOSED_N_RENORM, PROPOSED_TOLERANCE,
};
use validation::negative_control;

/// A precision the tests run at.
trait P: WrapperReal + Into<f64> + std::fmt::Debug {
    fn bits(self) -> u64;
}

impl P for f32 {
    fn bits(self) -> u64 {
        u64::from(self.to_bits())
    }
}

impl P for f64 {
    fn bits(self) -> u64 {
        self.to_bits()
    }
}

/// The proposed Benettin values at `R`.
fn proposed<R: P>() -> BenettinParams<R>
where
    f64: AsR<R>,
{
    BenettinParams {
        delta_0: PROPOSED_DELTA_0.to_r(),
        n_renorm: PROPOSED_N_RENORM,
    }
}

/// `orbit`'s IC at `R` and its sim key at horizon `t`.
fn setup<R: P>(orbit: &Orbit, t: f64) -> (Ic<R>, WrapperUniforms<R>)
where
    f64: AsR<R>,
{
    (ic_at::<R>(&orbit.ic), sim_key::<R>(t))
}

// ── shadow_not_in_pool (dd test 11) ──────────────────────────────────────────────────────────────────────────────

/// The pool member a sample gives, by `member`.
type Member<R> = fn(&SimStateFTLEOf<R>) -> ([[R; 2]; 3], [[R; 2]; 3]);

/// `s` with its shadow scrambled: `r_sh`, `p_sh` and `S` replaced.
fn scrambled<R: P>(s: &SimStateFTLEOf<R>) -> SimStateFTLEOf<R> {
    let nine = R::count(9);
    SimStateFTLEOf {
        r_sh: s.r_sh.map(|v| v.map(|x| x + nine)),
        p_sh: s.p_sh.map(|v| v.map(|x| x - nine)),
        S: s.S + nine,
        ..*s
    }
}

fn bits6<R: P>(x: &[[R; 2]; 3]) -> Vec<u64> {
    x.iter().flatten().map(|v| v.bits()).collect()
}

/// The sample's stored fields, every one the base tier has, as bits.
/// Every member of a base `SimState` but `S`, by its bits, in declaration order; the struct is destructured with no
/// `..`, so a member the schema adds fails to compile here until it is compared.
fn members<R: P>(b: &SimStateBaseOf<R>) -> Vec<u64> {
    let SimStateBaseOf {
        r,
        p,
        S: _,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2,
        _dmin_d2,
        _march_bits,
        _tail: _,
    } = *b;
    let mut v = bits6(&r);
    v.extend(bits6(&p));
    v.extend(
        [
            theta,
            mean_y,
            C_ty,
            E_0,
            Lz_0,
            closure_min,
            _nhat_lag_0,
            _nhat_lag_1,
            _nhat_lag_2,
        ]
        .map(P::bits),
    );
    v.extend(
        [
            packed_a,
            packed_b,
            times,
            total_substeps,
            budget_bits,
            dE_reg,
            coll_floor_bits,
            _dmin_d2,
            _march_bits,
        ]
        .map(u64::from),
    );
    v.extend([u64::from(closure_step), u64::from(_reserved)]);
    v
}

/// The FTLE tier's base members, as [`members`] reads them; destructured with no `..` likewise.
fn ftle_members<R: P>(s: &SimStateFTLEOf<R>) -> Vec<u64> {
    let SimStateFTLEOf {
        r,
        p,
        r_sh: _,
        p_sh: _,
        S: _,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2,
        _dmin_d2,
        _march_bits,
        _tail: _,
    } = *s;
    members(&SimStateBaseOf {
        r,
        p,
        S: R::default(),
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2,
        _dmin_d2,
        _march_bits,
        _tail: Default::default(),
    })
}

/// dd test 11 on `orbit` at `R`, the pool's member taken by `member`.
fn check_not_in_pool<R: P>(orbit: &Orbit, member: Member<R>)
where
    f64: AsR<R>,
{
    let (ic, key) = setup::<R>(orbit, 5.0);
    let s = crate::march_support::ftle::<Yoshida4, R>(
        &ic,
        &key,
        CollisionRadius::none(),
        proposed(),
        false,
    );
    let b = march_detecting::<Yoshida4, R>(
        &ic,
        &kernel::driver::march::LoopUniforms::defaults(&key),
        CollisionRadius::none(),
        false,
        u32::MAX,
    );
    assert_eq!(
        ftle_members(&s),
        members(&b),
        "{}: the FTLE tier's sample differs from the base tier's: the shadow reached it",
        orbit.name
    );
    assert_ne!(
        bits6(&s.r_sh),
        bits6(&s.r),
        "{}: no shadow was marched",
        orbit.name
    );
    for t in [s, scrambled(&s)] {
        let (r, p) = member(&t);
        assert!(
            bits6(&r) == bits6(&b.r) && bits6(&p) == bits6(&b.p),
            "{}: the pool's member is not the sample's own (r, p): the pool reads the shadow",
            orbit.name
        );
    }
}

#[test]
fn shadow_not_in_pool() {
    for orbit in [burrau(), kepler_embedded()] {
        check_not_in_pool::<f64>(&orbit, pool_member::<f64>);
        check_not_in_pool::<f32>(&orbit, pool_member::<f32>);
    }
    // The read side's sample: its `(r, p)` is the pool's member, its shadow a separate field.
    let (ic, key) = setup::<f32>(&burrau(), 5.0);
    let s = crate::march_support::ftle::<Yoshida4, f32>(
        &ic,
        &key,
        CollisionRadius::none(),
        proposed(),
        false,
    );
    let read = sim_state_from_ftle(&s, [0; 4], false, 0.0, false, ic.m, &ReadParams::default());
    assert_eq!((read.r, read.p), pool_member(&s));
    assert_eq!((read.r_sh, read.p_sh), (s.r_sh, s.p_sh));
}

negative_control!(
    shadow_not_in_pool,
    "a pool that takes the shadow's state as a sample's must fail",
    expected = "the pool reads the shadow",
    check_not_in_pool::<f64>(&burrau(), |s| (s.r_sh, s.p_sh))
);

/// How a sample's base `SimState` becomes the FTLE tier's, beside its shadow.
type Writer = fn(&Benettin<f64, Absolute>, SimStateBaseOf<f64>) -> SimStateFTLEOf<f64>;

/// `write` keeps every field of the sample's `SimState` and adds the shadow's `r_sh`, `p_sh` and `S`: each field is
/// set to a value of its own, so a field dropped or crossed shows. With `failed`, the sample is `sim_failed` and the
/// shadow stored is the failed one ([`kernel::driver::failure::failed_shadow`]): `r_sh`, `p_sh` the sample's own and
/// `S` the failed mark, every other field kept as well.
fn check_write(write: Writer, failed: bool) {
    let packed_a = if failed {
        set_state(18, STATE_SIM_FAILED)
    } else {
        18
    };
    // A shadow that has marched and renormalised, so its momenta and `S` are not the zeros a dropped field reads.
    let (ic, key) = setup::<f64>(&burrau(), 5.0);
    let params = BenettinParams {
        n_renorm: 1,
        ..proposed()
    };
    let (_, shadow) = crate::march_support::ftle_with::<Yoshida4, f64, Absolute>(
        &ic,
        &key,
        CollisionRadius::none(),
        params,
        false,
    );
    let k = |i: u8| f64::from(i) + 0.25;
    let out = SimStateBaseOf::<f64> {
        r: [[k(1), k(2)], [k(3), k(4)], [k(5), k(6)]],
        p: [[k(7), k(8)], [k(9), k(10)], [k(11), k(12)]],
        S: 0.0,
        theta: k(13),
        mean_y: k(14),
        C_ty: k(15),
        E_0: k(16),
        Lz_0: k(17),
        packed_a,
        packed_b: 19,
        times: 20,
        total_substeps: 21,
        budget_bits: 26,
        dE_reg: 27,
        closure_min: k(22),
        closure_step: 23,
        _reserved: 24,
        coll_floor_bits: 25,
        _nhat_lag_0: k(28),
        _nhat_lag_1: k(29),
        _nhat_lag_2: k(30),
        _dmin_d2: 31,
        _march_bits: 32,
        _tail: Default::default(),
    };
    let s = write(&shadow, out);
    assert!(
        ftle_members(&s) == members(&out),
        "the FTLE tier's SimState does not carry the sample's fields"
    );
    if failed {
        assert!(
            bits6(&s.r_sh) == bits6(&out.r)
                && bits6(&s.p_sh) == bits6(&out.p)
                && s.S.bits() == s_failed::<f64>().bits(),
            "the failed sample's FTLE tier does not carry the failed shadow"
        );
        return;
    }
    let sh = shadow.shadow(&State {
        m: ic.m,
        r: out.r,
        p: out.p,
    });
    assert!(
        shadow.s_sum() != 0.0 && sh.p.iter().flatten().all(|&v| v != 0.0),
        "the marched shadow's S or a momentum is zero, the value a dropped field reads"
    );
    assert!(
        bits6(&s.r_sh) == bits6(&sh.r)
            && bits6(&s.p_sh) == bits6(&sh.p)
            && s.S.bits() == shadow.s_sum().bits(),
        "the FTLE tier's SimState does not carry the shadow's state and S"
    );
}

#[test]
fn shadow_write() {
    check_write(|b, out| b.write(out), false);
}

/// A `sim_failed` sample through the same writer: the failed shadow, and every base member kept, the budget word and
/// the regularised drift included (payload §1's failed-state table).
#[test]
fn shadow_write_failed() {
    check_write(|b, out| b.write(out), true);
}

negative_control!(
    shadow_write,
    "a writer that drops the sample's theta must fail",
    expected = "does not carry",
    check_write(
        |b, out| SimStateFTLEOf {
            theta: 0.0,
            ..b.write(out)
        },
        false
    )
);

negative_control!(
    shadow_write_floor,
    "a writer that drops the sample's coll_floor_bits must fail",
    expected = "does not carry",
    check_write(
        |b, out| SimStateFTLEOf {
            coll_floor_bits: 0,
            ..b.write(out)
        },
        false
    )
);

negative_control!(
    shadow_write_regularised_drift,
    "a writer that drops the sample's dE_reg, as this tier's writer once did, must fail",
    expected = "does not carry the sample's fields",
    check_write(
        |b, out| SimStateFTLEOf {
            dE_reg: 0,
            ..b.write(out)
        },
        false
    )
);

negative_control!(
    shadow_write_failed,
    "a failed-shadow writer that drops the sample's budget_bits must fail",
    expected = "does not carry the sample's fields",
    check_write(
        |b, out| SimStateFTLEOf {
            budget_bits: 0,
            ..b.write(out)
        },
        true
    )
);

// ── shadow_own_projection ───────────────────────────────────────────────────────────────────────────────────────

/// `R_com` and `P_com` of a state as its projection forms them.
type Com<R> = ([R; 2], [R; 2]);

/// The sample's cadence, recording the `(R_com, P_com)` its projection removes at each substep.
struct Recording<'a, R> {
    inner: WrapperCadence<R>,
    log: &'a RefCell<Vec<Com<R>>>,
}

impl<R: WrapperReal> Cadence<R> for Recording<'_, R> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        let com = (
            self.inner.projection().weighted_mean(&state.r),
            ComProjection::total_momentum(&state.p),
        );
        self.log.borrow_mut().push(com);
        self.inner.after_step(state, geom);
    }

    fn done(&self) -> bool {
        self.inner.done()
    }
}

/// The shadow's cadence in the reference: its own [`WrapperCadence`] (recording its own `R_com`), or the sample's
/// projection inherited, each substep's recorded `(R_com, P_com)` subtracted as the sample's projection did.
enum ShadowProjection<R> {
    Own(WrapperCadence<R>, Vec<[R; 2]>),
    Inherited(ComProjection<R>, Vec<Com<R>>, usize),
}

impl<R: WrapperReal> Cadence<R> for ShadowProjection<R> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        match self {
            Self::Own(c, coms) => {
                coms.push(c.projection().weighted_mean(&state.r));
                c.after_step(state, geom);
            }
            Self::Inherited(proj, log, at) => {
                let (c, q) = log[*at];
                *at += 1;
                let total = proj.total_mass();
                for i in 0..3 {
                    let w = -(proj.masses()[i] / total);
                    for k in 0..2 {
                        state.r[i][k] = state.r[i][k] - c[k];
                        state.p[i][k] = w.fma(q[k], state.p[i][k]);
                    }
                }
                *geom = Geom::new(&state.m, &state.r);
            }
        }
    }

    fn done(&self) -> bool {
        false
    }
}

/// The reference's shadow: marched apart from the sample, renormalised as §3.8 writes it.
struct Reference<'a, R> {
    shadow: State<R>,
    geom: Geom<R>,
    projection: ShadowProjection<R>,
    base_log: &'a RefCell<Vec<Com<R>>>,
    params: BenettinParams<R>,
    s_sum: R,
    since: u32,
}

impl<R: WrapperReal> CoMarch<R> for Reference<'_, R> {
    fn after_block<A: Advance>(
        &mut self,
        _start: &State<R>,
        _end: &State<R>,
        t_now: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    ) {
        if let ShadowProjection::Inherited(_, log, _) = &mut self.projection {
            *log = self.base_log.borrow().clone();
        }
        let out = Yoshida4::advance(
            &self.shadow,
            &self.geom,
            t_now,
            t_now + 1,
            params,
            &mut self.projection,
        );
        assert_eq!(out.substeps, taken);
        self.shadow = out.state;
        self.geom = out.geom;
    }

    /// At every `n_renorm`-th landing, the renormalisation at the landing's state.
    fn on_landing(&mut self, end: &State<R>) {
        self.since += 1;
        if self.since == self.params.n_renorm {
            self.since = 0;
            let mut d = self.shadow;
            for i in 0..3 {
                for k in 0..2 {
                    d.r[i][k] = self.shadow.r[i][k] - end.r[i][k];
                    d.p[i][k] = self.shadow.p[i][k] - end.p[i][k];
                }
            }
            let zero = [[R::default(); 2]; 3];
            let dist = delta(&zero, &zero, &d.r, &d.p);
            self.s_sum = self.s_sum + Float::ln(dist / self.params.delta_0);
            let k = self.params.delta_0 / dist;
            for i in 0..3 {
                for j in 0..2 {
                    self.shadow.r[i][j] = k.fma(d.r[i][j], end.r[i][j]);
                    self.shadow.p[i][j] = k.fma(d.p[i][j], end.p[i][j]);
                }
            }
            self.geom = Geom::new(&self.shadow.m, &self.shadow.r);
        }
    }
}

/// The reference march of `ic` under `key`: its `λ_T`, and the sample's and shadow's recorded `R_com`s (the shadow's
/// empty where it inherits).
struct Marched<R> {
    lambda: R,
    base_coms: Vec<[R; 2]>,
    shadow_coms: Vec<[R; 2]>,
}

fn reference<R: P>(ic: &Ic<R>, key: &WrapperUniforms<R>, inherit: bool) -> Marched<R>
where
    f64: AsR<R>,
{
    let params = proposed::<R>();
    let x = State {
        m: ic.m,
        r: ic.r,
        p: ic.p,
    };
    let start = offset(&x, params.delta_0);
    let all = RefCell::new(Vec::new());
    let log = RefCell::new(Vec::new());
    let projection = if inherit {
        ShadowProjection::Inherited(ComProjection::new(&ic.m), Vec::new(), 0)
    } else {
        ShadowProjection::Own(
            WrapperCadence::new(&start.m, &start.r, &start.p),
            Vec::new(),
        )
    };
    let mut co = Reference {
        shadow: start,
        geom: Geom::new(&start.m, &start.r),
        projection,
        base_log: &log,
        params,
        s_sum: R::default(),
        since: 0,
    };
    // The sample's cadence records into `log` per macro-step (cleared by the co-march's read) and into `all`.
    struct Both<'a, R> {
        rec: Recording<'a, R>,
        all: &'a RefCell<Vec<[R; 2]>>,
    }
    impl<R: WrapperReal> Cadence<R> for Both<'_, R> {
        fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
            self.all
                .borrow_mut()
                .push(self.rec.inner.projection().weighted_mean(&state.r));
            self.rec.after_step(state, geom);
        }
        fn done(&self) -> bool {
            self.rec.done()
        }
    }
    struct Clearing<'a, 'b, R> {
        co: &'a mut Reference<'b, R>,
    }
    impl<R: WrapperReal> CoMarch<R> for Clearing<'_, '_, R> {
        fn after_block<A: Advance>(
            &mut self,
            start: &State<R>,
            end: &State<R>,
            t_now: u32,
            params: &AdvanceParams<R>,
            taken: u32,
        ) {
            self.co.after_block::<A>(start, end, t_now, params, taken);
            if let ShadowProjection::Inherited(_, _, at) = &mut self.co.projection {
                *at = 0;
            }
            self.co.base_log.borrow_mut().clear();
        }

        fn on_landing(&mut self, end: &State<R>) {
            self.co.on_landing(end);
        }
    }
    let mut cadence = Both {
        rec: Recording {
            inner: WrapperCadence::new(&ic.m, &ic.r, &ic.p),
            log: &log,
        },
        all: &all,
    };
    let out = crate::march_support::with_co_loop::<Yoshida4, R, _, _>(
        ic,
        key,
        &mut cadence,
        &mut Clearing { co: &mut co },
    );
    let n = tm_t_end_step(out.times);
    let dist = delta(&out.r, &out.p, &co.shadow.r, &co.shadow.p);
    let shadow_coms = match &co.projection {
        ShadowProjection::Own(_, coms) => coms.clone(),
        ShadowProjection::Inherited(..) => Vec::new(),
    };
    Marched {
        lambda: ftle(co.s_sum, dist, params.delta_0, n, key.dt_macro),
        base_coms: all.into_inner(),
        shadow_coms,
    }
}

/// The own-projection check on `orbit` at `R`: the kernel's shadow against `reference`'s.
fn check_own_projection<R: P>(orbit: &Orbit, reference: &Marched<R>)
where
    f64: AsR<R>,
{
    let (ic, key) = setup::<R>(orbit, 5.0);
    let (out, shadow) = crate::march_support::ftle_with::<Yoshida4, R, Absolute>(
        &ic,
        &key,
        CollisionRadius::none(),
        proposed(),
        false,
    );
    let x = State {
        m: ic.m,
        r: out.r,
        p: out.p,
    };
    let lambda = shadow.ftle(&x, tm_t_end_step(out.times), key.dt_macro);
    assert_eq!(
        lambda.bits(),
        reference.lambda.bits(),
        "{}: the shadow's FTLE {lambda:?} differs from the reference that projects independently ({:?})",
        orbit.name,
        reference.lambda
    );
    assert_eq!(
        shadow.cadence().invocations(),
        out.total_substeps,
        "{}: the shadow's own cadence did not run once per substep",
        orbit.name
    );
    let e0 = |c: &WrapperCadence<R>| c.monitor_state().e_0().bits();
    let base = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    assert_ne!(
        e0(shadow.cadence()),
        e0(&base),
        "{}: the shadow's monitor is not its own",
        orbit.name
    );
    let tiny: f64 = 1e-3 * PROPOSED_DELTA_0;
    let com = ComProjection::new(&ic.m).weighted_mean(&shadow.shadow(&x).r);
    assert!(
        com.iter().all(|&c| Into::<f64>::into(c).abs() < tiny),
        "{}: the shadow's CoM {com:?} was not projected out",
        orbit.name
    );
}

#[test]
fn shadow_own_projection() {
    let orbit = burrau();
    fn both<R: P>(orbit: &Orbit)
    where
        f64: AsR<R>,
    {
        let (ic, key) = setup::<R>(orbit, 5.0);
        let own = reference::<R>(&ic, &key, false);
        check_own_projection::<R>(orbit, &own);
        // Each computes its own `R_com`: the sample's and the shadow's differ at their substeps.
        assert_eq!(own.base_coms.len(), own.shadow_coms.len());
        assert!(
            own.base_coms
                .iter()
                .zip(&own.shadow_coms)
                .any(|(a, b)| a.map(P::bits) != b.map(P::bits)),
            "the shadow's R_com is the sample's at every substep"
        );
        // The inheriting march reads another FTLE.
        let inherited = reference::<R>(&ic, &key, true);
        assert_ne!(inherited.lambda.bits(), own.lambda.bits());
    }
    both::<f64>(&orbit);
    both::<f32>(&orbit);
}

negative_control!(
    shadow_own_projection,
    "a shadow that inherits the sample's projection must fail",
    expected = "differs from the reference that projects independently",
    {
        let orbit = burrau();
        let (ic, key) = setup::<f64>(&orbit, 5.0);
        check_own_projection::<f64>(&orbit, &reference::<f64>(&ic, &key, true));
    }
);

// ── benettin_ftle (dd test 10) ──────────────────────────────────────────────────────────────────────────────────

/// A read of the FTLE from a finished run: its `S`, `δ`, `δ₀`, completed macro-steps and `dt_macro`.
type Read = fn(f64, f64, f64, u32, f64) -> f64;

/// The read §3.8 gives: the partial interval finalised ([`ftle`]).
fn finalised(s: f64, d: f64, d0: f64, n: u32, dt: f64) -> f64 {
    ftle(s, d, d0, n, dt)
}

/// `λ_T` of `orbit` at f64, `‖δ₀‖ = d0`, `n_renorm`, horizon `t`, by `read`.
fn read_at(orbit: &Orbit, d0: f64, n_renorm: u32, t: f64, read: Read) -> f64 {
    let (ic, key) = setup::<f64>(orbit, t);
    let params = BenettinParams {
        delta_0: d0,
        n_renorm,
    };
    let (out, shadow) = crate::march_support::ftle_with::<Yoshida4, f64, Absolute>(
        &ic,
        &key,
        CollisionRadius::none(),
        params,
        false,
    );
    let x = State {
        m: ic.m,
        r: out.r,
        p: out.p,
    };
    let n = tm_t_end_step(out.times);
    read(shadow.s_sum(), shadow.separation(&x), d0, n, key.dt_macro)
}

/// A read between renormalisation boundaries, by `read`, against one with every macro-step a boundary: on Lagrange's
/// equal-mass orbit to `T = 15`, `n_renorm = 7600`, so one renormalisation is complete and nearly half the run is the
/// partial interval; `‖δ₀‖ = 10⁻⁶`, deep in the linear regime.
fn check_between_boundaries(read: Read) {
    let orbit = lagrange("Lagrange, equal masses", [1.0 / 3.0; 3], 15.0);
    let every = read_at(&orbit, 1e-6, 1, 15.0, finalised);
    let between = read_at(&orbit, 1e-6, 7600, 15.0, read);
    let scale = every.abs().max(1.0 / 15.0);
    assert!(
        (between - every).abs() <= PROPOSED_TOLERANCE * scale,
        "a read between boundaries, {between}, is biased against the read at every boundary, {every}"
    );
}

/// The plain `S / t` read, the partial interval left out.
#[cfg(feature = "controls")]
fn plain(s: f64, _d: f64, _d0: f64, n: u32, dt: f64) -> f64 {
    s / (f64::from(n) * dt)
}

/// dd test 10's invariance at the proposed values on `orbit` at `p`.
fn check_invariance(orbit: &Orbit, p: Precision) {
    let t = Test10::run(orbit, p, PROPOSED_DELTA_0, PROPOSED_N_RENORM);
    assert!(
        t.change() <= PROPOSED_TOLERANCE,
        "{} at {}: halving δ₀ and doubling n_renorm changed λ_T by {} (λ_T {:?}), above the tolerance {}",
        orbit.name,
        p.word(),
        t.change(),
        t.lambdas,
        PROPOSED_TOLERANCE
    );
}

#[test]
fn benettin_ftle() {
    let kepler = kepler_embedded();
    let chaotic = burrau();
    for p in [Precision::F32, Precision::F64] {
        check_invariance(&kepler, p);
        check_invariance(&chaotic, p);
        // λ_T ≈ 0 on the Kepler-embedded orbit, read as an integrable orbit's signature: its separation grows as a power
        // of t, so λ_T ~ ln(1 + cT)/T falls as T doubles, where a chaotic orbit's stays at its exponent; large on
        // Burrau, at least five times the Kepler-embedded orbit's.
        let at = |o: &Orbit, t: f64| {
            let mut o = *o;
            o.horizon = t;
            validation::measure::benettin::lambda(&o, p, PROPOSED_DELTA_0, PROPOSED_N_RENORM)
        };
        let (k, k2, b) = (at(&kepler, 50.0), at(&kepler, 100.0), at(&chaotic, 50.0));
        assert!(
            k2 < k,
            "{}: the Kepler-embedded λ_T does not fall with T: {k} at T = 50, {k2} at T = 100",
            p.word()
        );
        assert!(
            b >= 5.0 * k,
            "{}: Burrau's λ_T {b} is not large against the Kepler-embedded {k}",
            p.word()
        );
    }
    check_between_boundaries(finalised);
    // The read: NaN with no step, no completed renormalisation, or n_renorm = 0; otherwise the generated read side's
    // at f32, bit for bit.
    let orbit = burrau();
    let (ic, key) = setup::<f32>(&orbit, 0.25);
    let dt = key.dt_macro;
    // `n_renorm` in landings: 250 macro-steps are 2.
    for (horizon, n_renorm, valid) in [
        (0, 1, false),
        (250, 3, false),
        (250, 0, false),
        (250, 2, true),
        (250, 1, true),
    ] {
        let key = WrapperUniforms {
            horizon_steps: horizon,
            ..key
        };
        let params = BenettinParams {
            delta_0: PROPOSED_DELTA_0 as f32,
            n_renorm,
        };
        let s = crate::march_support::ftle::<Yoshida4, f32>(
            &ic,
            &key,
            CollisionRadius::none(),
            params,
            false,
        );
        let mine = ftle_read(&s, &params, dt);
        let read = sim_state_from_ftle(
            &s,
            [0; 4],
            false,
            0.0,
            false,
            ic.m,
            &ReadParams {
                dt_macro: dt,
                delta_0: params.delta_0,
                n_renorm,
                horizon_steps: horizon,
                delta_sync: 0.125,
            },
        );
        assert_eq!(
            mine.is_nan(),
            !valid,
            "horizon {horizon}, n_renorm {n_renorm}: {mine}"
        );
        assert_eq!(mine.to_bits(), read.ftle.to_bits());
        assert_eq!(
            completed_renorms(horizon / macros_per_landing(1e-3), n_renorm) > 0,
            valid
        );
        // A failed sample reads NaN whatever its renormalisations.
        let failed = SimStateFTLEOf {
            packed_a: set_state(s.packed_a, STATE_SIM_FAILED),
            ..s
        };
        assert!(ftle_read(&failed, &params, dt).is_nan());
    }
}

negative_control!(
    benettin_ftle,
    "a read that leaves the partial interval out must fail as biased low",
    expected = "is biased against the read at every boundary",
    check_between_boundaries(plain)
);

// ── shadow_lockstep ─────────────────────────────────────────────────────────────────────────────────────────────

/// The sample's cadence, done after `left` substeps.
struct StopAfter<R> {
    inner: WrapperCadence<R>,
    left: u32,
}

impl<R: WrapperReal> Cadence<R> for StopAfter<R> {
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.inner.after_step(state, geom);
        self.left -= 1;
    }

    fn done(&self) -> bool {
        self.left == 0
    }
}

/// A co-march that hands the shadow the macro-step's full `N_sub`, whatever the sample took.
struct FullMacro<F: ShadowForm>(Benettin<f64, F>);

impl<F: ShadowForm> CoMarch<f64> for FullMacro<F> {
    fn after_block<A: Advance>(
        &mut self,
        start: &State<f64>,
        end: &State<f64>,
        t_now: u32,
        params: &AdvanceParams<f64>,
        _taken: u32,
    ) {
        self.0
            .after_block::<A>(start, end, t_now, params, params.n_sub);
    }

    fn on_landing(&mut self, end: &State<f64>) {
        self.0.on_landing(end);
    }
}

/// A close circular pair, so the substep law takes `N_sub = 3` throughout (`d = 0.03`, `(0.05/0.03)^1.5 ≈ 2.15`), and
/// a third body far off: masses 1/3, the pair's relative speed `√(2/3 / 0.03)`.
fn close_pair() -> Ic<f64> {
    let p = (2.0f64 / 3.0 / 0.03).sqrt() / 2.0 / 3.0;
    Ic {
        m: [1.0 / 3.0; 3],
        r: [[-0.015, 0.0], [0.015, 0.0], [0.0, 1.0]],
        p: [[0.0, -p], [0.0, p], [0.0, 0.0]],
    }
}

/// The run of the close pair with the sample stopped after `stop` substeps (`N_sub = 3`, so 4 stops part-way through the
/// second macro-step and 6 at its end), `n_renorm = 2`, its shadow in the form `F`: the substeps the sample took, the
/// shadow's, and `S`; `full` hands the shadow the whole macro-step ([`FullMacro`]).
fn lockstep<F: ShadowForm>(stop: u32, full: bool, horizon_steps: u32) -> (u32, u32, f64) {
    let ic = close_pair();
    let mut key = sim_key::<f64>(1.0);
    key.horizon_steps = horizon_steps;
    let params = BenettinParams {
        delta_0: 1e-6,
        n_renorm: 1,
    };
    let mut base = StopAfter {
        inner: WrapperCadence::new(&ic.m, &ic.r, &ic.p),
        left: stop,
    };
    let b = Benettin::<f64, F>::new(&ic, CollisionRadius::none(), params);
    let mut shadow = if full {
        FullMacroOr::Full(FullMacro(b))
    } else {
        FullMacroOr::Kernel(b)
    };
    let out = crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(
        &ic,
        &key,
        &mut base,
        &mut shadow,
    );
    let b = shadow.inner();
    (out.total_substeps, b.cadence().invocations(), b.s_sum())
}

/// The shadow as the kernel marches it, or with [`FullMacro`].
enum FullMacroOr<F: ShadowForm> {
    Kernel(Benettin<f64, F>),
    Full(FullMacro<F>),
}

impl<F: ShadowForm> FullMacroOr<F> {
    fn inner(&self) -> &Benettin<f64, F> {
        match self {
            Self::Kernel(b) | Self::Full(FullMacro(b)) => b,
        }
    }
}

impl<F: ShadowForm> CoMarch<f64> for FullMacroOr<F> {
    fn after_block<A: Advance>(
        &mut self,
        start: &State<f64>,
        end: &State<f64>,
        t_now: u32,
        params: &AdvanceParams<f64>,
        taken: u32,
    ) {
        match self {
            Self::Kernel(b) => b.after_block::<A>(start, end, t_now, params, taken),
            Self::Full(f) => f.after_block::<A>(start, end, t_now, params, taken),
        }
    }

    fn on_landing(&mut self, end: &State<f64>) {
        match self {
            Self::Kernel(b) => b.on_landing(end),
            Self::Full(f) => f.on_landing(end),
        }
    }
}

/// The renormalisation is at the first landing (`n_renorm = 1`), the end of the macro-step that completes it: one
/// substep short of it, `done` cuts that macro-step and no renormalisation is counted; one past it, the landing
/// renormalised.
fn check_lockstep_in<F: ShadowForm>(form: &str, full: bool) {
    let horizon = sim_key::<f64>(1.0).horizon_steps;
    let (landing, _, _) = lockstep::<F>(u32::MAX, full, macros_per_landing(1e-3));
    let (taken, shadow, s) = lockstep::<F>(landing - 1, full, horizon);
    assert_eq!(taken, landing - 1, "{form}");
    assert_eq!(
        shadow, taken,
        "the shadow ran past the substeps the sample took ({form})"
    );
    assert_eq!(
        s, 0.0,
        "the landing `done` cut short was counted towards a renormalisation ({form})"
    );
    let (taken, shadow, s) = lockstep::<F>(landing + 1, full, horizon);
    assert_eq!((taken, shadow), (landing + 1, landing + 1), "{form}");
    assert_ne!(s, 0.0, "the first landing did not renormalise ({form})");
}

/// The macro-steps of `dt_macro` in one landing interval `Δ_sync`.
fn macros_per_landing(dt_macro: f64) -> u32 {
    (kernel::generated::constants::DELTA_SYNC / dt_macro).round() as u32
}

/// Each form in turn: the displacement forms march by the joint step, stopped by their own count as the
/// absolute form is.
fn check_lockstep(full: bool) {
    check_lockstep_in::<Displacement<Plain>>("(a1)", full);
    check_lockstep_in::<Displacement<CancellationFree>>("(a2)", full);
    check_lockstep_in::<Absolute>("absolute", full);
}

#[test]
fn shadow_lockstep() {
    check_lockstep(false);
}

negative_control!(
    shadow_lockstep,
    "a shadow marched through the whole of a macro-step the sample cut short must fail",
    expected = "the shadow ran past the substeps the sample took",
    check_lockstep(true)
);

// ── shadow_forms_agree ──────────────────────────────────────────────────────────────────────────────────────────

/// Each displacement form's `λ_T` at `scale·‖δ₀‖` against the absolute form's at `‖δ₀‖`, at f64, on `orbit`.
fn check_forms(orbit: &Orbit, scale: f64) {
    let abs = measure::<Yoshida4, f64, Absolute>(orbit, PROPOSED_DELTA_0, PROPOSED_N_RENORM).lambda;
    let d = scale * PROPOSED_DELTA_0;
    for (form, disp) in [
        (
            "(a1)",
            measure::<Yoshida4, f64, Displacement<Plain>>(orbit, d, PROPOSED_N_RENORM).lambda,
        ),
        (
            "(a2)",
            measure::<Yoshida4, f64, Displacement<CancellationFree>>(orbit, d, PROPOSED_N_RENORM)
                .lambda,
        ),
    ] {
        assert!(
            (disp - abs).abs() <= 1e-8 * abs.abs(),
            "{}: the displacement form {form} reads {disp}, the absolute form {abs}",
            orbit.name
        );
    }
}

#[test]
fn shadow_forms_agree() {
    let mut chaotic = burrau();
    chaotic.horizon = 5.0;
    check_forms(&chaotic, 1.0);
    check_forms(
        &lagrange("Lagrange, equal masses", [1.0 / 3.0; 3], 30.0),
        1.0,
    );
}

negative_control!(
    shadow_forms_agree,
    "a displacement form started at another ‖δ₀‖ must fail",
    expected = "the displacement form",
    check_forms(
        &lagrange("Lagrange, equal masses", [1.0 / 3.0; 3], 30.0),
        2.0
    )
);

// ── shadow_terminal_only_watches ───────────────────────────────────────────────────────────────────────────────────

/// An FTLE-tier run of the shadow at f64: the sample's `SimState` and the shadow.
type Run = fn(
    &Ic<f64>,
    &WrapperUniforms<f64>,
    CollisionRadius,
    BenettinParams<f64>,
) -> (SimStateFTLEOf<f64>, Benettin<f64, Absolute>);

/// The kernel's run, [`crate::march_support::ftle_with`].
fn kernel_run(
    ic: &Ic<f64>,
    key: &WrapperUniforms<f64>,
    radius: CollisionRadius,
    params: BenettinParams<f64>,
) -> (SimStateFTLEOf<f64>, Benettin<f64, Absolute>) {
    crate::march_support::ftle_with::<Yoshida4, f64, Absolute>(ic, key, radius, params, false)
}

/// The close pair's Benettin values for the shadow-terminal tests: `‖δ₀‖ = 10⁻³`, which brings the shadow's pair about
/// `‖δ₀‖` closer than the sample's (`u` moves body 0 by `+½` and body 1 by `−½` along the pair's axis), renormalised
/// every 10 macro-steps.
fn pair_params() -> BenettinParams<f64> {
    BenettinParams {
        delta_0: 1e-3,
        n_renorm: 1,
    }
}

/// The close pair's least `d²` over a run at `r_coll = 0`, the sample's and the shadow's, each as its own detector
/// latched it.
fn least_d2(ic: &Ic<f64>, key: &WrapperUniforms<f64>) -> (f32, f32) {
    let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
    let mut shadow = Benettin::<f64, Absolute>::new(ic, CollisionRadius::none(), pair_params());
    crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(ic, key, &mut cadence, &mut shadow);
    (
        cadence.detector().latch().d2(),
        shadow.cadence().detector().latch().d2(),
    )
}

/// At a nonzero `r_coll²` between the shadow's least `d²` and the sample's, only the shadow comes inside: its
/// detector fires, and under `run` it marches on through, its `S`, `r_sh` and `p_sh` bit for bit those at
/// `r_coll = 0`; the sample's fields are the base tier's at that `r_coll`, not a collision, and its FTLE valid and
/// finite.
fn check_only_watches(run: Run) {
    let ic = close_pair();
    let key = sim_key::<f64>(1.0);
    let (sample_d2, shadow_d2) = least_d2(&ic, &key);
    assert!(
        shadow_d2 < sample_d2,
        "the shadow's least d² {shadow_d2} is not below the sample's {sample_d2}: no shadow-only collision"
    );
    let radius = CollisionRadius::from_squared(0.5 * (shadow_d2 + sample_d2));
    assert!(radius.squared() > 0.0, "r_coll is zero");
    let (free, _) = kernel_run(&ic, &key, CollisionRadius::none(), pair_params());
    let (s, shadow) = run(&ic, &key, radius, pair_params());
    assert!(
        shadow.cadence().detector().fired(),
        "the shadow's own detector did not fire: no shadow-only terminal"
    );
    assert!(
        bits6(&s.r_sh) == bits6(&free.r_sh)
            && bits6(&s.p_sh) == bits6(&free.p_sh)
            && s.S.bits() == free.S.bits(),
        "the shadow stopped at its own terminal: its state or S differs from the run at r_coll = 0"
    );
    let base = march_detecting::<Yoshida4, f64>(
        &ic,
        &kernel::driver::march::LoopUniforms::defaults(&key),
        radius,
        false,
        u32::MAX,
    );
    assert!(
        ftle_members(&s) == members(&base) && sd_state(s.packed_a) != STATE_COLLISION,
        "the shadow's terminal reached the sample"
    );
    let lambda = ftle_read(&s, &pair_params(), key.dt_macro);
    assert!(
        lambda.is_finite() && !sum_failed(s.S),
        "the FTLE beside a shadow-only collision reads {lambda}, not a valid finite value"
    );
}

#[test]
fn shadow_terminal_only_watches() {
    check_only_watches(kernel_run);
}

/// A co-march that stops the shadow at its own terminal (the wrong behaviour this guards against): once its detector
/// has fired, the shadow takes no more macro-steps.
#[cfg(feature = "controls")]
struct Frozen(Benettin<f64, Absolute>);

#[cfg(feature = "controls")]
impl CoMarch<f64> for Frozen {
    fn after_block<A: Advance>(
        &mut self,
        start: &State<f64>,
        end: &State<f64>,
        t_now: u32,
        params: &AdvanceParams<f64>,
        taken: u32,
    ) {
        if !self.0.cadence().done() {
            self.0.after_block::<A>(start, end, t_now, params, taken);
        }
    }

    fn on_landing(&mut self, end: &State<f64>) {
        if !self.0.cadence().done() {
            self.0.on_landing(end);
        }
    }
}

negative_control!(
    shadow_terminal_only_watches,
    "a shadow frozen at its own terminal must fail",
    expected = "the shadow stopped at its own terminal",
    check_only_watches(|ic, key, radius, params| {
        let mut cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius);
        let mut shadow = Frozen(Benettin::new(ic, radius, params));
        let out = crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(
            ic,
            key,
            &mut cadence,
            &mut shadow,
        );
        let out = monitored(out, &cadence);
        (shadow.0.write(out), shadow.0)
    })
);

// ── shadow_failed_sum ──────────────────────────────────────────────────────────────────────────────────────────────

/// The close pair at a nonzero `r_coll` that neither the sample nor the shadow comes inside (`r_coll = 0.01`, the pair
/// at 0.03), its shadow at `‖δ₀‖ = 0`, so `δ = 0` and the sum goes non-finite (`ln(0/0)`): at the first
/// renormalisation (`n_renorm = 1`, the first landing), or only in the finalised sum at write (`n_renorm` beyond the run). Each run
/// through `write`, beside the base tier's at that `r_coll`.
fn failed_runs(write: Writer) -> Vec<(u32, SimStateFTLEOf<f64>, SimStateBaseOf<f64>)> {
    let ic = close_pair();
    let key = sim_key::<f64>(1.0);
    let radius = CollisionRadius::from_squared(1e-4);
    [1, 100_000]
        .into_iter()
        .map(|n_renorm| {
            let params = BenettinParams {
                delta_0: 0.0,
                n_renorm,
            };
            let mut cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius);
            let mut shadow = Benettin::<f64, Absolute>::new(&ic, radius, params);
            let out = crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(&ic, &key, &mut cadence, &mut shadow);
            let out = monitored(out, &cadence);
            let x = State {
                m: ic.m,
                r: out.r,
                p: out.p,
            };
            assert!(
                !shadow.sum_finite(&x) && !cadence.detector().fired(),
                "n_renorm {n_renorm}: the shadow's sum did not go non-finite, or the sample collided"
            );
            let base = march_detecting::<Yoshida4, f64>(&ic, &kernel::driver::march::LoopUniforms::defaults(&key), radius, false, u32::MAX);
            (n_renorm, write(&shadow, out), base)
        })
        .collect()
}

/// A shadow whose sum went non-finite stores the failed-state values: `S` the mark [`s_failed`] and
/// `r_sh`, `p_sh` the sample's own `r`, `p`, so no stored field is NaN; the sample's fields are the base tier's; and
/// the kernel's read is NaN, `ftle_valid` false.
fn check_failed_sum(write: Writer) {
    for (n_renorm, s, base) in failed_runs(write) {
        let stored: Vec<f64> = [s.r, s.p, s.r_sh, s.p_sh]
            .iter()
            .flatten()
            .flatten()
            .copied()
            .chain([s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min])
            .collect();
        assert!(
            stored.iter().all(|v| !v.is_nan()),
            "n_renorm {n_renorm}: storage holds NaN (R-79)"
        );
        assert!(
            s.S.bits() == s_failed::<f64>().bits()
                && bits6(&s.r_sh) == bits6(&s.r)
                && bits6(&s.p_sh) == bits6(&s.p),
            "n_renorm {n_renorm}: the failed sum's stored values are not the mark and the sample's state"
        );
        assert_eq!(
            ftle_members(&s),
            members(&base),
            "n_renorm {n_renorm}: the shadow's failed sum reached the sample"
        );
        // Read at a nonzero `‖δ₀‖`, so only the mark makes the read NaN: without its clause, `S_FAILED + ln(0)`
        // reads −∞.
        let params = BenettinParams {
            delta_0: 1e-3,
            n_renorm,
        };
        assert!(
            ftle_read(&s, &params, 1e-3).is_nan(),
            "n_renorm {n_renorm}: a failed sum reads a value, not NaN"
        );
    }
}

#[test]
fn shadow_failed_sum() {
    check_failed_sum(|b, out| b.write(out));
    // At f32, the payload's precision: the mark is `S_FAILED_BITS`, and the generated read side reads `ftle_valid`
    // false and `ftle` NaN, as the kernel's read does; the largest value below the mark stays valid.
    let ic = close_pair();
    let ic32 = Ic {
        m: ic.m.map(|m| m as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    };
    let key = sim_key::<f32>(1.0);
    let params = BenettinParams {
        delta_0: 0.0f32,
        n_renorm: 1,
    };
    let s = crate::march_support::ftle::<Yoshida4, f32>(
        &ic32,
        &key,
        CollisionRadius::from_squared(1e-4),
        params,
        false,
    );
    assert_eq!(
        s.S.to_bits(),
        S_FAILED_BITS,
        "the f32 mark is not S_FAILED_BITS"
    );
    let rp = ReadParams {
        dt_macro: key.dt_macro,
        delta_0: 1e-3,
        n_renorm: 1,
        horizon_steps: key.horizon_steps,
        delta_sync: 0.125,
    };
    let read = sim_state_from_ftle(&s, [0; 4], false, 0.0, false, ic32.m, &rp);
    let at = BenettinParams {
        delta_0: 1e-3f32,
        ..params
    };
    assert!(
        !read.ftle_valid && read.ftle.is_nan() && ftle_read(&s, &at, key.dt_macro).is_nan(),
        "the generated read side or the kernel's reads the f32 mark as valid"
    );
    let below = SimStateFTLEOf {
        S: f32::from_bits(S_FAILED_BITS - 1),
        r_sh: [[0.5; 2]; 3],
        ..s
    };
    let read = sim_state_from_ftle(&below, [0; 4], false, 0.0, false, ic32.m, &rp);
    assert!(
        read.ftle_valid && !sum_failed(below.S),
        "S one below the mark reads invalid"
    );
}

negative_control!(
    shadow_failed_sum,
    "a writer that stores the shadow's raw sum and state must fail",
    expected = "storage holds NaN",
    check_failed_sum(|b, out| {
        let s = b.write(out);
        let x = State {
            m: [1.0 / 3.0; 3],
            r: out.r,
            p: out.p,
        };
        let sh = b.shadow(&x);
        SimStateFTLEOf {
            S: b.s_sum(),
            r_sh: sh.r,
            p_sh: sh.p,
            ..s
        }
    })
);

// ── shadow_tiny_delta0_finite (the mark's boundary) ───────────────────────────────────────────────────────────────

/// Whether a shadow's finalised sum is finite beside the state `x`.
type SumFinite = fn(&Benettin<f64, Absolute>, &State<f64>) -> bool;

/// A fresh shadow at `‖δ₀‖ = 10⁻²⁵⁰` about the zero state, read beside a state `10⁻¹⁰⁰` from it: `δ/δ₀ = 10¹⁵⁰`, so
/// its finalised sum, `0 + ln(δ/δ₀)`, is finite and the mark is not set, though `δ·δ₀` underflows to zero. At
/// `‖δ₀‖ = 0`, `ln(δ/0)` is not finite.
fn check_tiny_delta0(finite: SumFinite) {
    let zero = [[0.0; 2]; 3];
    let ic = Ic {
        m: [1.0 / 3.0; 3],
        r: zero,
        p: zero,
    };
    let mut x = State {
        m: ic.m,
        r: zero,
        p: zero,
    };
    x.r[0][0] = 1e-100;
    let at = |delta_0: f64| {
        let params = BenettinParams {
            delta_0,
            n_renorm: 1,
        };
        Benettin::<f64, Absolute>::new(&ic, CollisionRadius::none(), params)
    };
    let tiny = at(1e-250);
    assert!(
        tiny.separation(&x) > 0.0 && finite(&tiny, &x),
        "a shadow at ‖δ₀‖ = 1e-250, δ = 1e-100, reads a non-finite sum: the mark would be set on a finite S"
    );
    assert!(
        !finite(&at(0.0), &x),
        "a shadow at ‖δ₀‖ = 0 reads a finite sum"
    );
}

#[test]
fn shadow_tiny_delta0_finite() {
    check_tiny_delta0(|b, x| b.sum_finite(x));
}

negative_control!(
    shadow_tiny_delta0_finite,
    "a finalised sum formed with δ·δ₀ in place of δ/δ₀ must fail",
    expected = "the mark would be set on a finite S",
    check_tiny_delta0(|b, x| (b.s_sum() + (b.separation(x) * 1e-250).ln()).is_finite())
);

/// The Benettin FTLE shadow, written from the spec, not from the implementation: dd_integrator §2,
/// §3.4, §3.8, §5 tests 10 and 11; payload §5, §8.
///
/// - `sample_untouched`: for every shadow configuration (‖δ₀‖ small, large; `n_renorm` 0, 1, the
///   proposal; both forms), the FTLE tier's sample is the base tier's, bit for bit: the shadow never reaches the
///   sample's state or its stored fields, and every sample carries a shadow of its own (`r_sh ≠ r`).
/// - `pool_reads_sample` (dd test 11): the colour/spread pool's member is the sample's own `(r, p)`,
///   whatever the shadow fields hold (NaN included), and the read side's `SimState` gives the same.
/// - `shadow_own_com_burrau_both_forms` (§3.4): on unequal masses, where §3.8's offset puts the shadow's CoM off the
///   origin by `‖δ₀‖·|Σmᵢuᵢ|/M`, the shadow's CoM is at rounding level after every macro-step: it is projected with its
///   own `R_com`, not the sample's (inheriting the sample's would keep the offset's CoM). Its cadence runs once per
///   substep the sample took, every macro-step.
/// - `shadow_own_monitor`: the shadow's monitor holds the shadow's own `E₀`, the energy of
///   `x₀ + δ₀`, not the sample's.
/// - `renormalise` (§3.8): one renormalisation at a sample state `x`, of a shadow at `x'`, adds
///   `ln(δ/δ₀)` to `S` and leaves the shadow at `x + δ₀·δ⃗/δ`, `δ⃗ = x' − x`, computed here in f64: in both forms after a
///   5000-step march with no renormalisation, and in the absolute form at a sample state moved off `x₀`.
/// - `renorm_cadence`: over a march, `S` changes exactly at the end of every `n_renorm`-th
///   macro-step and nowhere else, the separation is reset to `δ₀` there, and the number of changes is
///   `step_count / n_renorm`.
/// - `completed_renorms`: `completed_renorms = step_count / n_renorm`, none at `n_renorm = 0`.
/// - `ftle_read_known`: on hand-filled samples the read is
///   `(S + ln(δ/δ₀))/(n·dt)`, and NaN with `step_count = 0`, with no completed renormalisation, at `n_renorm = 0` and on
///   a failed sample; the generated read side agrees at f32.
/// - `not_biased_low` (dd test 10): at a renormalisation boundary the finalised read equals plain
///   `S/T` (the separation is `δ₀` there); one landing before a boundary, the finalised read is closer to the boundary's
///   than plain `S/T` is (summed over several boundaries), so it does not under-read between boundaries.
/// - `dd10_invariance` (dd test 10): at the proposed `(‖δ₀‖, n_renorm)`, halving
///   `‖δ₀‖`, doubling `n_renorm` and both leave `λ_T`, read from the stored sample, within the proposed tolerance on the
///   Kepler-embedded orbit and Burrau, at f32 and f64.
/// - `kepler_vs_burrau` (dd test 10): `λ_T ≈ 0` on the Kepler-embedded orbit (it falls as `T`
///   doubles, as `ln(ct)/t` does for a separation growing polynomially), and Burrau's `λ_T` is positive and above it.
/// - `delta0_direction` (§3.8): `x'₀ = x₀ + ‖δ₀‖·u` with `u = (+½,0 | −½,+½ | 0,−½)` on the
///   positions and no momentum, each component one rounding, bit for bit at f32 and f64 for any state and masses;
///   `‖u‖ = 1` and `Σu = 0`; the shadow a sample starts with is that offset.
/// - `lagrange_exponent` (the validation's ground truth): the known exponent of Lagrange's equilateral orbit is
///   the largest real part of the roots of `s⁴ + s² + (27/4)β = 0` (Routh), computed here from the roots, and 0 in
///   the stable case `27β < 1`.
/// - `forms_one_map`: the payload's form stays the absolute one (`ftle` is
///   `crate::march_support::ftle_with::<Absolute>`, bit for bit, at f32) until payload §8's criterion says otherwise; both forms'
///   start and reset are checked by `delta0_direction` and `renormalise`.
///
/// **Tolerances.** Rounding bounds are `RND = 64` eps relative (as `ternary_and_mixed`), widened where a difference of two
/// nearby states loses digits: a state component `x` carrying an offset of size `δ₀` keeps `δ₀`'s relative precision
/// only to `ε·|x|/δ₀`. The dd test 10 tolerance is the proposed one (`PROPOSED_TOLERANCE`, set by the validation's
/// calibration sweep, to be confirmed at the M3 gate), applied to its own measure of change.
///
/// **Domain** (pitfalls §10): Yoshida-4, `r_coll = 0` (no terminal fires), the orbits `validation::measure::benettin`
/// defines; each test bounds its march by the sim key's `horizon_steps`.
///
/// Each test has a registered negative control naming the panic it expects.
mod shadow_spec {

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::advance::{Advance, AdvanceParams};
    use kernel::driver::benettin::{
        completed_renorms, ftle_read, offset, pool_member, Absolute, Benettin, BenettinParams,
        Displacement, ShadowForm,
    };
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::march_detecting;
    use kernel::driver::march::{CoMarch, WrapperReal, WrapperUniforms};
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::State;
    use kernel::payload::{
        set_state, set_t_end_step, sim_state_from_ftle, ReadParams, SimStateBaseOf, SimStateFTLEOf,
        STATE_DECODE_FAILED, STATE_RUNNING, STATE_SIM_FAILED,
    };
    use validation::drift::{ic_at, sim_key, AsR};
    use validation::measure::benettin::{
        burrau, kepler_embedded, lagrange, lagrange_exponent, routh_beta, Orbit, PROPOSED_DELTA_0,
        PROPOSED_N_RENORM, PROPOSED_TOLERANCE,
    };
    use validation::negative_control;

    /// Rounding bound, in eps (the module's note).
    const RND: f64 = 64.0;

    // ── Precisions ──────────────────────────────────────────────────────────────────────────────────────────────────

    trait P: WrapperReal + Into<f64> + std::fmt::Debug {
        const EPS: f64;
        fn bits(self) -> u64;
    }

    impl P for f32 {
        const EPS: f64 = f32::EPSILON as f64;
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
    }

    impl P for f64 {
        const EPS: f64 = f64::EPSILON;
        fn bits(self) -> u64 {
            self.to_bits()
        }
    }

    fn params<R: P>(delta_0: f64, n_renorm: u32) -> BenettinParams<R>
    where
        f64: AsR<R>,
    {
        BenettinParams {
            delta_0: delta_0.to_r(),
            n_renorm,
        }
    }

    /// The sim key of `orbit` at horizon `t`, marched for `steps` macro-steps (`None`: the horizon's own count).
    fn key<R: P>(t: f64, steps: Option<u32>) -> WrapperUniforms<R>
    where
        f64: AsR<R>,
    {
        let mut k = sim_key::<R>(t);
        if let Some(n) = steps {
            assert!(
                n <= k.horizon_steps,
                "a march past the horizon's step count"
            );
            k.horizon_steps = n;
        }
        k
    }

    fn bits6<R: P>(x: &[[R; 2]; 3]) -> Vec<u64> {
        x.iter().flatten().map(|v| v.bits()).collect()
    }

    /// `‖a − b‖` over the twelve components, in f64.
    fn dist12(r: &[[f64; 2]; 3], p: &[[f64; 2]; 3], r2: &[[f64; 2]; 3], p2: &[[f64; 2]; 3]) -> f64 {
        let mut s = 0.0;
        for i in 0..3 {
            for k in 0..2 {
                s += (r2[i][k] - r[i][k]).powi(2) + (p2[i][k] - p[i][k]).powi(2);
            }
        }
        s.sqrt()
    }

    /// `Σmᵢrᵢ / M`, in f64.
    fn com(m: &[f64; 3], r: &[[f64; 2]; 3]) -> [f64; 2] {
        let mt: f64 = m.iter().sum();
        [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>() / mt)
    }

    /// `E = Σ pᵢ²/2mᵢ − Σ mᵢmⱼ/rᵢⱼ` (G = 1), in f64.
    fn energy(m: &[f64; 3], r: &[[f64; 2]; 3], p: &[[f64; 2]; 3]) -> f64 {
        let kin: f64 = (0..3)
            .map(|i| (p[i][0] * p[i][0] + p[i][1] * p[i][1]) / (2.0 * m[i]))
            .sum();
        let pot: f64 = [(0, 1), (0, 2), (1, 2)]
            .iter()
            .map(|&(i, j)| {
                let d = ((r[i][0] - r[j][0]).powi(2) + (r[i][1] - r[j][1]).powi(2)).sqrt();
                m[i] * m[j] / d
            })
            .sum();
        kin - pot
    }

    /// The unit direction of §3.8, over `(r, p)`.
    const U_R: [[f64; 2]; 3] = [[0.5, 0.0], [-0.5, 0.5], [0.0, -0.5]];

    // ── The shadow never reaches the sample, the pool reads the sample ──────────────────────────────────────────────

    /// The sample's stored fields as bits, the base tier's set.
    fn base_fields<R: P>(b: &SimStateBaseOf<R>) -> Vec<u64> {
        let mut v = bits6(&b.r);
        v.extend(bits6(&b.p));
        v.extend(
            [b.theta, b.mean_y, b.C_ty, b.E_0, b.Lz_0, b.closure_min]
                .iter()
                .map(|x| x.bits()),
        );
        v.extend(
            [b.packed_a, b.packed_b, b.times, b.total_substeps]
                .iter()
                .map(|&w| u64::from(w)),
        );
        v.push(u64::from(b.closure_step));
        v
    }

    fn ftle_fields<R: P>(s: &SimStateFTLEOf<R>) -> Vec<u64> {
        let mut v = bits6(&s.r);
        v.extend(bits6(&s.p));
        v.extend(
            [s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min]
                .iter()
                .map(|x| x.bits()),
        );
        v.extend(
            [s.packed_a, s.packed_b, s.times, s.total_substeps]
                .iter()
                .map(|&w| u64::from(w)),
        );
        v.push(u64::from(s.closure_step));
        v
    }

    /// The FTLE tier's run of `ic` under `prm` in the form `F`.
    fn ftle_run<R: P, F: ShadowForm>(
        ic: &Ic<R>,
        k: &WrapperUniforms<R>,
        prm: BenettinParams<R>,
    ) -> SimStateFTLEOf<R>
    where
        f64: AsR<R>,
    {
        crate::march_support::ftle_with::<Yoshida4, R, F>(
            ic,
            k,
            CollisionRadius::none(),
            prm,
            false,
        )
        .0
    }

    /// The sample from the FTLE tier, `tier`, is the base tier's `base`, bit for bit, and carries a shadow of its own.
    fn check_untouched<R: P>(name: &str, tier: &SimStateFTLEOf<R>, base: &SimStateBaseOf<R>)
    where
        f64: AsR<R>,
    {
        assert_eq!(
        ftle_fields(tier),
        base_fields(base),
        "{name}: the FTLE tier's sample differs from the base tier's: the shadow reached the sample"
    );
        assert_ne!(
            bits6(&tier.r_sh),
            bits6(&tier.r),
            "{name}: the sample carries no shadow of its own"
        );
    }

    fn untouched_at<R: P>()
    where
        f64: AsR<R>,
    {
        for orbit in [burrau(), kepler_embedded()] {
            let ic = ic_at::<R>(&orbit.ic);
            let k = key::<R>(orbit.horizon, Some(2000));
            let base = march_detecting::<Yoshida4, R>(
                &ic,
                &kernel::driver::march::LoopUniforms::defaults(&k),
                CollisionRadius::none(),
                false,
                u32::MAX,
            );
            for (d0, n) in [
                (PROPOSED_DELTA_0, PROPOSED_N_RENORM),
                (1e-6, 1),
                (0.1, 0),
                (1e-3, 7),
            ] {
                let name = format!("{} ‖δ₀‖ = {d0}, n_renorm = {n}", orbit.name);
                let a = ftle_run::<R, Absolute>(&ic, &k, params(d0, n));
                check_untouched(&format!("{name}, absolute"), &a, &base);
                let d = ftle_run::<R, Displacement>(&ic, &k, params(d0, n));
                check_untouched(&format!("{name}, displacement"), &d, &base);
            }
        }
    }

    #[test]
    fn sample_untouched() {
        untouched_at::<f64>();
        untouched_at::<f32>();
    }

    negative_control!(
        sample_untouched,
        "a sample marched from its shadow's state (the shadow leaking into the sample) must fail",
        expected = "the shadow reached the sample",
        {
            let orbit = burrau();
            let ic = ic_at::<f64>(&orbit.ic);
            let k = key::<f64>(orbit.horizon, Some(2000));
            let base = march_detecting::<Yoshida4, f64>(
                &ic,
                &kernel::driver::march::LoopUniforms::defaults(&k),
                CollisionRadius::none(),
                false,
                u32::MAX,
            );
            let x = State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            };
            let sh = offset(&x, PROPOSED_DELTA_0);
            let leaked = Ic {
                m: sh.m,
                r: sh.r,
                p: sh.p,
            };
            let tier = ftle_run::<f64, Absolute>(&leaked, &k, params(PROPOSED_DELTA_0, 300));
            check_untouched("leaked", &tier, &base);
        }
    );

    /// The pool's member, by `member`, is the sample's own `(r, p)` whatever the shadow's fields hold.
    /// The pool's member a sample gives, by some rule.
    type Member = fn(&SimStateFTLEOf<f64>) -> ([[f64; 2]; 3], [[f64; 2]; 3]);

    fn check_pool(member: Member) {
        let orbit = burrau();
        let ic = ic_at::<f64>(&orbit.ic);
        let k = key::<f64>(orbit.horizon, Some(1500));
        let s = ftle_run::<f64, Absolute>(&ic, &k, params(PROPOSED_DELTA_0, PROPOSED_N_RENORM));
        let nan = SimStateFTLEOf {
            r_sh: [[f64::NAN; 2]; 3],
            p_sh: [[f64::NAN; 2]; 3],
            S: f64::NAN,
            ..s
        };
        let swapped = SimStateFTLEOf {
            r_sh: s.r,
            p_sh: s.p,
            r: s.r,
            p: s.p,
            ..s
        };
        for t in [s, nan, swapped] {
            let (r, p) = member(&t);
            assert!(
                bits6(&r) == bits6(&s.r) && bits6(&p) == bits6(&s.p),
                "the pool's member is not the sample's own (r, p): a shadow entered the pool"
            );
        }
    }

    #[test]
    fn pool_reads_sample() {
        check_pool(pool_member::<f64>);
        // The read side (f32): its `(r, p)`, the pool's, is the sample's; the shadow is a separate field.
        let orbit = burrau();
        let ic = ic_at::<f32>(&orbit.ic);
        let k = key::<f32>(orbit.horizon, Some(1500));
        let s = ftle_run::<f32, Absolute>(&ic, &k, params(PROPOSED_DELTA_0, PROPOSED_N_RENORM));
        let read = sim_state_from_ftle(&s, [0; 4], false, 0.0, false, ic.m, &ReadParams::default());
        assert_eq!((bits6(&read.r), bits6(&read.p)), (bits6(&s.r), bits6(&s.p)));
        assert_eq!(
            (bits6(&read.r_sh), bits6(&read.p_sh)),
            (bits6(&s.r_sh), bits6(&s.p_sh))
        );
    }

    negative_control!(
        pool_reads_sample,
        "a pool that takes the shadow's state must fail",
        expected = "a shadow entered the pool",
        check_pool(|s| (s.r_sh, s.p_sh))
    );

    // ── The shadow's own projection and monitor ─────────────────────────────────────────────────────────────────────

    /// A recorder around a shadow: after each of the sample's macro-steps it lets the shadow march, then records the
    /// shadow's state through `view`, the sample's end state, the shadow's `S`, its separation, and the substeps its
    /// cadence ran against the sample's.
    struct Rec<F: ShadowForm> {
        b: Benettin<f64, F>,
        view: fn(&Benettin<f64, F>, &State<f64>) -> State<f64>,
        log: Vec<Step>,
        sample_substeps: u32,
    }

    #[derive(Clone, Copy, Debug)]
    struct Step {
        shadow: State<f64>,
        end: State<f64>,
        s_sum: f64,
        sep: f64,
        shadow_calls: u32,
        sample_calls: u32,
    }

    impl<F: ShadowForm> CoMarch<f64> for Rec<F> {
        fn after_block<A: Advance>(
            &mut self,
            start: &State<f64>,
            end: &State<f64>,
            t_now: u32,
            params: &AdvanceParams<f64>,
            taken: u32,
        ) {
            self.b.after_block::<A>(start, end, t_now, params, taken);
            self.sample_substeps += taken;
            self.log.push(Step {
                shadow: (self.view)(&self.b, end),
                end: *end,
                s_sum: self.b.s_sum(),
                sep: self.b.separation(end),
                shadow_calls: self.b.cadence().invocations(),
                sample_calls: self.sample_substeps,
            });
        }

        /// The renormalisation at a landing, after the macro-step's entry: the entry rewritten to the state it left.
        fn on_landing(&mut self, end: &State<f64>) {
            self.b.on_landing(end);
            if let Some(last) = self.log.last_mut() {
                last.shadow = (self.view)(&self.b, end);
                last.s_sum = self.b.s_sum();
                last.sep = self.b.separation(end);
            }
        }
    }

    /// Marches `orbit` for `steps` macro-steps at f64 with a recorded shadow.
    fn record<F: ShadowForm>(
        orbit: &Orbit,
        steps: u32,
        prm: BenettinParams<f64>,
        view: fn(&Benettin<f64, F>, &State<f64>) -> State<f64>,
    ) -> (Rec<F>, Ic<f64>) {
        let ic = ic_at::<f64>(&orbit.ic);
        let k = key::<f64>(orbit.horizon, Some(steps));
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        let mut rec = Rec {
            b: Benettin::<f64, F>::new(&ic, CollisionRadius::none(), prm),
            view,
            log: Vec::new(),
            sample_substeps: 0,
        };
        crate::march_support::with_co_loop::<Yoshida4, f64, _, _>(&ic, &k, &mut cadence, &mut rec);
        assert_eq!(
            rec.log.len(),
            steps as usize,
            "the march took {steps} macro-steps"
        );
        (rec, ic)
    }

    /// The shadow's CoM is at rounding level after every macro-step, far below the offset's own CoM, and its cadence ran
    /// once per substep the sample took.
    fn check_own_com<F: ShadowForm>(rec: &Rec<F>, ic: &Ic<f64>, delta_0: f64) {
        let off_com = {
            let x = State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            };
            let o = offset(&x, delta_0);
            let c1 = com(&ic.m, &o.r);
            let c0 = com(&ic.m, &ic.r);
            ((c1[0] - c0[0]).powi(2) + (c1[1] - c0[1]).powi(2)).sqrt()
        };
        // The test can fire only on unequal masses: §3.8's offset then moves the CoM by ‖δ₀‖·|Σmᵢuᵢ|/M.
        assert!(
            off_com > 1e3 * RND * f64::EPSILON,
            "the fixture's offset does not move the CoM ({off_com:e}): unequal masses are needed"
        );
        for (n, s) in rec.log.iter().enumerate() {
            let scale = s
                .shadow
                .r
                .iter()
                .flatten()
                .fold(1.0f64, |a, &x| a.max(x.abs()));
            let c = com(&s.shadow.m, &s.shadow.r);
            let res = (c[0] * c[0] + c[1] * c[1]).sqrt();
            assert!(
            res <= RND * f64::EPSILON * scale,
            "step {}: the shadow's CoM is {res:e} (the offset's own is {off_com:e}): the shadow's CoM not removed by \
             its own projection",
            n + 1
        );
            let pc = [0, 1].map(|k| (0..3).map(|i| s.shadow.p[i][k]).sum::<f64>());
            let pscale = s
                .shadow
                .p
                .iter()
                .flatten()
                .fold(1.0f64, |a, &x| a.max(x.abs()));
            assert!(
                pc[0].abs().max(pc[1].abs()) <= RND * f64::EPSILON * pscale,
                "step {}: the shadow's total momentum {pc:?} is not removed by its own projection",
                n + 1
            );
            assert_eq!(
                s.shadow_calls,
                s.sample_calls,
                "step {}: the shadow's cadence ran {} times against the sample's {} substeps",
                n + 1,
                s.shadow_calls,
                s.sample_calls
            );
        }
    }

    #[test]
    fn shadow_own_com_burrau_both_forms() {
        let orbit = burrau();
        // Burrau's masses are (3, 4, 5)/12, unequal: the roundoff and the offset's CoM differ from the sample's.
        for n_renorm in [PROPOSED_N_RENORM, 7, 0] {
            let prm = params::<f64>(PROPOSED_DELTA_0, n_renorm);
            let (rec, ic) = record::<Absolute>(&orbit, 1500, prm, |b, x| b.shadow(x));
            check_own_com(&rec, &ic, PROPOSED_DELTA_0);
            let (rec, ic) = record::<Displacement>(&orbit, 1500, prm, |b, x| b.shadow(x));
            check_own_com(&rec, &ic, PROPOSED_DELTA_0);
        }
    }

    negative_control!(
    shadow_own_com_burrau_both_forms,
    "a shadow that inherits the sample's projection (the sample's projected state plus the offset) must fail",
    expected = "the shadow's CoM not removed",
    {
        let prm = params::<f64>(PROPOSED_DELTA_0, 0);
        let (rec, ic) = record::<Absolute>(&burrau(), 250, prm, |_, x| offset(x, PROPOSED_DELTA_0));
        check_own_com(&rec, &ic, PROPOSED_DELTA_0);
    }
);

    /// The shadow's monitor `E₀` is the energy of `x₀ + δ₀`, by `expected` (the shadow's state from the IC).
    fn check_own_monitor(expected: fn(&Ic<f64>) -> State<f64>) {
        let orbit = burrau();
        let ic = ic_at::<f64>(&orbit.ic);
        let b = Benettin::<f64, Absolute>::new(
            &ic,
            CollisionRadius::none(),
            params(PROPOSED_DELTA_0, PROPOSED_N_RENORM),
        );
        let x = expected(&ic);
        let e_ref = energy(&x.m, &x.r, &x.p);
        let e_sample = energy(&ic.m, &ic.r, &ic.p);
        let sh = offset(
            &State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            },
            PROPOSED_DELTA_0,
        );
        // The shadow's and the sample's energies differ by far more than rounding, so the check tells them apart.
        assert!(
            (energy(&sh.m, &sh.r, &sh.p) - e_sample).abs() > 1e6 * f64::EPSILON * e_sample.abs()
        );
        let e0 = b.cadence().monitor_state().e_0();
        assert!(
        (e0 - e_ref).abs() <= RND * f64::EPSILON * e_ref.abs(),
        "the shadow's E₀ {e0} is not the energy of its own state {e_ref} (the sample's is {e_sample}): the monitor \
         is not the shadow's own"
    );
    }

    #[test]
    fn shadow_own_monitor() {
        check_own_monitor(|ic| {
            offset(
                &State {
                    m: ic.m,
                    r: ic.r,
                    p: ic.p,
                },
                PROPOSED_DELTA_0,
            )
        });
    }

    negative_control!(
        shadow_own_monitor,
        "a shadow monitored against the sample's E₀ must fail",
        expected = "the monitor is not the shadow's own",
        check_own_monitor(|ic| State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        })
    );

    // ── Renormalisation, cadence, the finalised read ────────────────────────────────────────────────────────────────

    /// After one renormalisation at the sample's `x` of a shadow that stood at `pre` with sum `s_before`, `b` has
    /// `S = s_before + ln(‖δ⃗‖/δ₀)` and its shadow at `x + δ₀·δ⃗/‖δ⃗‖`, `δ⃗ = pre − x`, computed here in f64.
    fn check_renorm<F: ShadowForm>(
        b: &Benettin<f64, F>,
        pre: &State<f64>,
        s_before: f64,
        x: &State<f64>,
        delta_0: f64,
    ) {
        let mut dr = [[0.0; 2]; 3];
        let mut dp = [[0.0; 2]; 3];
        for i in 0..3 {
            for k in 0..2 {
                dr[i][k] = pre.r[i][k] - x.r[i][k];
                dp[i][k] = pre.p[i][k] - x.p[i][k];
            }
        }
        let z = [[0.0; 2]; 3];
        let d = dist12(&z, &z, &dr, &dp);
        let s_expected = s_before + (d / delta_0).ln();
        // Each component of δ⃗ is a difference of states of size `scale`, so it is known to ε·scale absolute.
        let scale =
            x.r.iter()
                .chain(x.p.iter())
                .flatten()
                .fold(1.0f64, |a, &v| a.max(v.abs()));
        let tol_s =
            RND * f64::EPSILON * scale / d.min(delta_0) + RND * f64::EPSILON * s_expected.abs();
        assert!(
        (b.s_sum() - s_expected).abs() <= tol_s,
        "S = {} after one renormalisation, expected S + ln(δ/δ₀) = {s_expected}: the renormalisation's log is wrong",
        b.s_sum()
    );
        let sh = b.shadow(x);
        for i in 0..3 {
            for k in 0..2 {
                let want_r = x.r[i][k] + delta_0 * dr[i][k] / d;
                let want_p = x.p[i][k] + delta_0 * dp[i][k] / d;
                assert!(
                    (sh.r[i][k] - want_r).abs() <= RND * f64::EPSILON * scale
                        && (sh.p[i][k] - want_p).abs() <= RND * f64::EPSILON * scale,
                    "body {i} axis {k}: the shadow is not reset to x + δ₀·δ⃗/δ"
                );
            }
        }
        let sep = b.separation(x);
        assert!(
        (sep / delta_0 - 1.0).abs() <= RND * f64::EPSILON * scale / delta_0,
        "the separation after the reset is {sep}, not δ₀ = {delta_0}: the shadow is not reset to x + δ₀·δ⃗/δ"
    );
    }

    /// A sample state away from `x₀`: each component moved by its own amount, so `δ⃗` has a new direction.
    fn moved(x0: &State<f64>) -> State<f64> {
        let mut x = *x0;
        for i in 0..3 {
            for k in 0..2 {
                x.r[i][k] += 0.01 * (1.0 + i as f64) * if k == 0 { 1.0 } else { -0.7 };
                x.p[i][k] += 0.003 * (2.0 - i as f64) * if k == 0 { -1.3 } else { 0.4 };
            }
        }
        x
    }

    fn renorm_form<F: ShadowForm>() {
        for d0 in [PROPOSED_DELTA_0, 1e-5, 1e-2] {
            // A shadow marched 5000 steps on Burrau, never renormalised, so δ⃗ has grown and turned; then one
            // renormalisation at the sample's state.
            let (rec, _) = record::<F>(&burrau(), 5000, params(d0, 0), |b, x| b.shadow(x));
            let mut b = rec.b;
            let x = rec.log.last().expect("5000 steps").end;
            let pre = b.shadow(&x);
            let s_before = b.s_sum();
            let grown = b.separation(&x) / d0;
            assert!(
                grown.ln().abs() > 0.1,
                "the fixture's separation did not grow ({grown})"
            );
            b.renormalise(&x);
            check_renorm(&b, &pre, s_before, &x, d0);
            // A second renormalisation at the same `x` finds δ = δ₀: S unchanged to rounding.
            let s1 = b.s_sum();
            b.renormalise(&x);
            assert!(
                (b.s_sum() - s1).abs() <= 1e3 * RND * f64::EPSILON / d0,
                "a renormalisation at δ = δ₀ changed S by {}",
                b.s_sum() - s1
            );
        }
    }

    /// The absolute form, its shadow `x'₀` fixed, renormalised at a sample state `x` away from `x₀`.
    fn renorm_moved() {
        let ic = ic_at::<f64>(&burrau().ic);
        let x0 = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        for d0 in [PROPOSED_DELTA_0, 1e-5, 1e-2] {
            let mut b = Benettin::<f64, Absolute>::new(&ic, CollisionRadius::none(), params(d0, 1));
            let x = moved(&x0);
            let pre = b.shadow(&x);
            b.renormalise(&x);
            check_renorm(&b, &pre, 0.0, &x, d0);
        }
    }

    #[test]
    fn renormalise_test() {
        renorm_moved();
        renorm_form::<Absolute>();
        renorm_form::<Displacement>();
    }

    negative_control!(
        renormalise_test,
        "a shadow that was never renormalised must fail",
        expected = "the renormalisation's log is wrong",
        {
            let ic = ic_at::<f64>(&burrau().ic);
            let x0 = State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            };
            let b = Benettin::<f64, Absolute>::new(&ic, CollisionRadius::none(), params(1e-3, 1));
            let x = moved(&x0);
            check_renorm(&b, &b.shadow(&x), 0.0, &x, 1e-3);
        }
    );

    /// `S` changes exactly at the end of the macro-step that completes each `k`-th landing, where the separation is
    /// reset to `δ₀`; elsewhere it is unchanged, bit for bit; the changes number `landings / k`.
    fn check_cadence(log: &[Step], k: u32, delta_0: f64) {
        let m = super::macros_per_landing(1e-3);
        let mut prev = 0.0f64;
        let mut changes = 0u32;
        for (i, s) in log.iter().enumerate() {
            let n = i as u32 + 1;
            let boundary = k != 0 && n.is_multiple_of(m) && (n / m).is_multiple_of(k);
            let changed = s.s_sum.to_bits() != prev.to_bits();
            assert_eq!(
            changed, boundary,
            "step {n}: S changed = {changed} where a renormalisation is due = {boundary} (n_renorm = {k}): not \
             renormalised every n_renorm steps"
        );
            if boundary {
                let scale = s
                    .end
                    .r
                    .iter()
                    .chain(s.end.p.iter())
                    .flatten()
                    .fold(1.0f64, |a, &x| a.max(x.abs()));
                assert!(
                    (s.sep / delta_0 - 1.0).abs() <= RND * f64::EPSILON * scale / delta_0,
                    "step {n}: the separation after the renormalisation is {}, not δ₀",
                    s.sep
                );
                changes += 1;
            }
            prev = s.s_sum;
        }
        let landings = log.len() as u32 / m;
        assert_eq!(changes, completed_renorms(landings, k));
        assert_eq!(changes, landings.checked_div(k).unwrap_or(0));
    }

    #[test]
    fn renorm_cadence() {
        for k in [1, 3, 7, 0] {
            let (rec, _) =
                record::<Absolute>(&burrau(), 3000, params(PROPOSED_DELTA_0, k), |b, x| {
                    b.shadow(x)
                });
            check_cadence(&rec.log, k, PROPOSED_DELTA_0);
            let (rec, _) =
                record::<Displacement>(&burrau(), 3000, params(PROPOSED_DELTA_0, k), |b, x| {
                    b.shadow(x)
                });
            check_cadence(&rec.log, k, PROPOSED_DELTA_0);
        }
    }

    negative_control!(
        renorm_cadence,
        "a shadow renormalised every 7 landings read as if every 8 must fail",
        expected = "not renormalised every n_renorm steps",
        {
            let (rec, _) =
                record::<Absolute>(&burrau(), 1000, params(PROPOSED_DELTA_0, 7), |b, x| {
                    b.shadow(x)
                });
            check_cadence(&rec.log, 8, PROPOSED_DELTA_0);
        }
    );

    /// `completed_renorms` by `f` is `n / k`, 0 at `k = 0`.
    fn check_completed(f: fn(u32, u32) -> u32) {
        for (n, k, want) in [
            (0, 300, 0),
            (299, 300, 0),
            (300, 300, 1),
            (599, 300, 1),
            (600, 300, 2),
            (50000, 300, 166),
            (65535, 1, 65535),
            (65535, 65535, 1),
            (65534, 65535, 0),
            (1000, 0, 0),
            (0, 0, 0),
        ] {
            assert_eq!(
                f(n, k),
                want,
                "completed_renorms({n}, {k}) is not step_count / n_renorm"
            );
        }
    }

    #[test]
    fn completed_renorms_test() {
        check_completed(completed_renorms);
        check_completed(kernel::payload::completed_renorms);
    }

    negative_control!(
        completed_renorms_test,
        "a count that rounds up must fail",
        expected = "is not step_count / n_renorm",
        check_completed(|n, k| if k == 0 { 0 } else { n.div_ceil(k) })
    );

    /// A hand-filled FTLE sample: the sample at the origin, the shadow's body 0 at `(0.6, 0.8)·sep`, so `δ = sep`; `S`,
    /// `step_count` and `state` as given.
    fn hand<R: P>(sep: f64, s: f64, n: u32, state: u32) -> SimStateFTLEOf<R>
    where
        f64: AsR<R>,
    {
        let mut x = SimStateFTLEOf::<R>::default();
        x.r_sh[0] = [(0.6 * sep).to_r(), (0.8 * sep).to_r()];
        x.S = s.to_r();
        x.times = set_t_end_step(0, n);
        x.packed_a = set_state(0, state);
        x
    }

    type Reader<R> = fn(&SimStateFTLEOf<R>, &BenettinParams<R>, R) -> R;

    fn check_read_known<R: P>(read: Reader<R>)
    where
        f64: AsR<R>,
    {
        // `k` in landings: 2 landings are 250 ticks of `dt`.
        let (d0, k, dt) = (0.25f64, 2u32, 1e-3f64);
        let prm = params::<R>(d0, k);
        let dtr: R = dt.to_r();
        // Valid: (S + ln(δ/δ₀)) / (n·dt), δ = 4δ₀ = 1, S = 2.
        for (n, state) in [(600u32, 0u32), (300, STATE_RUNNING), (451, 1)] {
            let s = hand::<R>(1.0, 2.0, n, state);
            let want = (2.0 + 4f64.ln()) / (f64::from(n) * dt);
            let got: f64 = read(&s, &prm, dtr).into();
            assert!(
                (got - want).abs() <= RND * R::EPS * want.abs(),
                "n = {n}: the read {got} is not (S + ln(δ/δ₀))/(n·dt) = {want}"
            );
        }
        // Invalid: NaN, no sentinel.
        let cases = [
            ("step_count = 0", hand::<R>(1.0, 0.0, 0, 0), k),
            (
                "no completed renormalisation",
                hand::<R>(1.0, 2.0, 249, 0),
                k,
            ),
            ("n_renorm = 0", hand::<R>(1.0, 2.0, 600, 0), 0),
            ("sim_failed", hand::<R>(1.0, 2.0, 600, STATE_SIM_FAILED), k),
            (
                "decode_failed",
                hand::<R>(1.0, 2.0, 600, STATE_DECODE_FAILED),
                k,
            ),
        ];
        for (what, s, kk) in cases {
            let got: f64 = read(&s, &params::<R>(d0, kk), dtr).into();
            assert!(
                got.is_nan(),
                "{what}: the read is {got}, not NaN: ftle_valid ignored"
            );
        }
    }

    #[test]
    fn ftle_read_known() {
        check_read_known::<f64>(ftle_read::<f64>);
        check_read_known::<f32>(ftle_read::<f32>);
        // The generated read side agrees with the kernel's read, NaN included.
        for (n, state, sep, s) in [
            (600u32, 0u32, 1.0f64, 2.0f64),
            (249, 0, 1.0, 2.0),
            (0, 0, 1.0, 0.0),
            (600, STATE_SIM_FAILED, 1.0, 2.0),
            (1234, 1, 0.01, -3.0),
        ] {
            let x = hand::<f32>(sep, s, n, state);
            let rp = ReadParams {
                dt_macro: 1e-3,
                delta_0: 0.25,
                n_renorm: 2,
                horizon_steps: 65535,
                delta_sync: 0.125,
            };
            let read = sim_state_from_ftle(&x, [0; 4], false, 0.0, false, [1.0 / 3.0; 3], &rp);
            let kernel_read = ftle_read::<f32>(&x, &params(0.25, 2), 1e-3);
            assert!(
                read.ftle.to_bits() == kernel_read.to_bits()
                    || (read.ftle.is_nan() && kernel_read.is_nan()),
                "n = {n}, state {state}: the read side gives {} and the kernel {kernel_read}",
                read.ftle
            );
            assert_eq!(read.ftle_valid, !kernel_read.is_nan());
        }
    }

    negative_control!(
        ftle_read_known,
        "a read that ignores ftle_valid must fail",
        expected = "ftle_valid ignored",
        check_read_known::<f64>(|s, p, dt| {
            let d = dist12(&s.r, &s.p, &s.r_sh, &s.p_sh);
            let n = kernel::payload::tm_t_end_step(s.times);
            (s.S + (d / p.delta_0).ln()) / (f64::from(n) * dt)
        })
    );

    /// The read at `n` macro-steps of `orbit` by `read`, and plain `S/(n·dt)` there.
    fn reads_at(orbit: &Orbit, n: u32, prm: BenettinParams<f64>, read: Reader<f64>) -> (f64, f64) {
        let ic = ic_at::<f64>(&orbit.ic);
        let k = key::<f64>(orbit.horizon, Some(n));
        let s = ftle_run::<f64, Absolute>(&ic, &k, prm);
        assert_eq!(kernel::payload::tm_t_end_step(s.times), n);
        (
            read(&s, &prm, k.dt_macro),
            s.S / (f64::from(n) * k.dt_macro),
        )
    }

    fn check_not_biased_low(orbit: &Orbit, read: Reader<f64>) {
        // A renormalisation every `EVERY` landings; the loop ends a run only at a landing, so the read before a
        // boundary is one landing short of it, `k = Δ_sync/dt` macro-steps, inside the boundary's interval.
        const EVERY: u32 = 4;
        let prm = params::<f64>(PROPOSED_DELTA_0, EVERY);
        let k = super::macros_per_landing(1e-3);
        let (mut finalised_gap, mut plain_gap) = (0.0, 0.0);
        for m in 2..=5u32 {
            let at = m * EVERY * k;
            let (at_boundary, plain_boundary) = reads_at(orbit, at, prm, read);
            // At a boundary the separation is δ₀: the finalised read is plain S/T.
            assert!(
                (at_boundary - plain_boundary).abs() <= 1e-9 * plain_boundary.abs().max(1.0),
                "{}: at the boundary {}, the read {at_boundary} is not S/T = {plain_boundary}",
                orbit.name,
                at
            );
            let (before, plain_before) = reads_at(orbit, at - k, prm, read);
            finalised_gap += (before - at_boundary).abs();
            plain_gap += (plain_before - at_boundary).abs();
        }
        assert!(
        finalised_gap < plain_gap,
        "{}: one landing before the boundaries the read is {finalised_gap:e} from the boundaries' reads, plain S/T is \
         {plain_gap:e}: the partial interval is not finalised",
        orbit.name
    );
    }

    #[test]
    fn not_biased_low() {
        check_not_biased_low(&burrau(), ftle_read::<f64>);
        check_not_biased_low(
            &lagrange("Lagrange, equal masses", [1.0 / 3.0; 3], 30.0),
            ftle_read::<f64>,
        );
    }

    negative_control!(
        not_biased_low,
        "plain S/T as the read must fail",
        expected = "the partial interval is not finalised",
        check_not_biased_low(&burrau(), |s, _, dt| s.S
            / (f64::from(kernel::payload::tm_t_end_step(s.times)) * dt))
    );

    // ── dd test 10 at the proposal ──────────────────────────────────────────────────────────────────────────────────

    /// `λ_T` from the stored sample of `orbit`'s full-horizon run at `(δ₀, k)`.
    fn lambda_t<R: P>(orbit: &Orbit, t: f64, d0: f64, k: u32) -> f64
    where
        f64: AsR<R>,
    {
        let ic = ic_at::<R>(&orbit.ic);
        let key = key::<R>(t, None);
        let prm = params::<R>(d0, k);
        let s = ftle_run::<R, Absolute>(&ic, &key, prm);
        ftle_read(&s, &prm, key.dt_macro).into()
    }

    /// dd test 10's change, the proposal's measure: the largest `|λ' − λ|` over the variants relative to
    /// `max(|λ|, 1/T)`.
    fn check_invariance<R: P>(orbit: &Orbit, d0: f64, k: u32, word: &str)
    where
        f64: AsR<R>,
    {
        let t = orbit.horizon;
        let l = [
            lambda_t::<R>(orbit, t, d0, k),
            lambda_t::<R>(orbit, t, d0 / 2.0, k),
            lambda_t::<R>(orbit, t, d0, 2 * k),
            lambda_t::<R>(orbit, t, d0 / 2.0, 2 * k),
        ];
        // A λ_T that is not finite is an infinite change (the proposal's measure).
        let scale = l[0].abs().max(1.0 / t);
        let change = if l.iter().all(|x| x.is_finite()) {
            l[1..].iter().map(|x| (x - l[0]).abs()).fold(0.0, f64::max) / scale
        } else {
            f64::INFINITY
        };
        println!(
            "{} {word} (‖δ₀‖ = {d0}, n_renorm = {k}): λ_T {l:?}, change {change:.3}",
            orbit.name
        );
        assert!(
        change <= PROPOSED_TOLERANCE,
        "{} {word}: halving δ₀ / doubling n_renorm changed λ_T by {change:.3} > {PROPOSED_TOLERANCE}: λ_T not \
         invariant",
        orbit.name
    );
    }

    #[test]
    fn dd10_invariance() {
        for orbit in [kepler_embedded(), burrau()] {
            check_invariance::<f64>(&orbit, PROPOSED_DELTA_0, PROPOSED_N_RENORM, "f64");
            check_invariance::<f32>(&orbit, PROPOSED_DELTA_0, PROPOSED_N_RENORM, "f32");
        }
    }

    negative_control!(
    dd10_invariance,
    "a δ₀ outside the linear regime (the separation the size of the system) must break the invariance",
    expected = "λ_T not invariant",
    check_invariance::<f64>(&burrau(), 2.0, PROPOSED_N_RENORM, "f64, nonlinear δ₀")
);

    /// Kepler's `λ_T` falls as `T` doubles; Burrau's is positive and above Kepler's.
    fn check_kepler_vs_burrau(kepler: &Orbit, chaotic: &Orbit) {
        let (d0, k) = (PROPOSED_DELTA_0, PROPOSED_N_RENORM);
        for (word, kh, kf, b) in [
            (
                "f64",
                lambda_t::<f64>(kepler, 25.0, d0, k),
                lambda_t::<f64>(kepler, 50.0, d0, k),
                lambda_t::<f64>(chaotic, 50.0, d0, k),
            ),
            (
                "f32",
                lambda_t::<f32>(kepler, 25.0, d0, k),
                lambda_t::<f32>(kepler, 50.0, d0, k),
                lambda_t::<f32>(chaotic, 50.0, d0, k),
            ),
        ] {
            println!(
                "{word}: Kepler λ_T(25) = {kh}, λ_T(50) = {kf}; {} λ_T(50) = {b}",
                chaotic.name
            );
            assert!(
                kf < kh,
                "{word}: Kepler's λ_T does not fall as T doubles ({kh} → {kf}): not ≈ 0"
            );
            assert!(
                b > 0.0 && b > kf,
                "{word}: {}'s λ_T {b} is not positive and above Kepler's {kf}: not large on Burrau",
                chaotic.name
            );
        }
    }

    #[test]
    fn kepler_vs_burrau() {
        check_kepler_vs_burrau(&kepler_embedded(), &burrau());
    }

    negative_control!(
        kepler_vs_burrau,
        "the regular orbit in Burrau's place must fail",
        expected = "not large on Burrau",
        check_kepler_vs_burrau(&kepler_embedded(), &kepler_embedded())
    );

    // ── δ₀'s direction ─────────────────────────────────────────────────────────────────────────────────────────────

    /// A small deterministic generator of states (no external RNG).
    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64) / ((1u64 << 53) as f64) * 2.0 - 1.0
    }

    fn check_direction<R: P>(off: fn(&State<R>, R) -> State<R>)
    where
        f64: AsR<R>,
    {
        let mut seed = 0x5eed_u64;
        for case in 0..500 {
            let m0 = 0.05 + 0.9 * (lcg(&mut seed) * 0.5 + 0.5);
            let m1 = (1.0 - m0) * (lcg(&mut seed) * 0.45 + 0.5);
            let m = [m0, m1, 1.0 - m0 - m1].map(AsR::to_r);
            let r = [[0; 2]; 3].map(|v: [i32; 2]| v.map(|_| (lcg(&mut seed) * 3.0).to_r()));
            let p = [[0; 2]; 3].map(|v: [i32; 2]| v.map(|_| lcg(&mut seed).to_r()));
            let x = State { m, r, p };
            let d0: R = [PROPOSED_DELTA_0, 1e-6, 0.1, 1e-3][case % 4].to_r();
            let o = off(&x, d0);
            for (i, ui) in U_R.iter().enumerate() {
                for (k, &uk) in ui.iter().enumerate() {
                    let u: R = uk.to_r();
                    // d0·u is exact (u is ±½ or 0), so the sum is one rounding: the plain sum here.
                    let want = x.r[i][k] + d0 * u;
                    assert!(
                    o.r[i][k].bits() == want.bits(),
                    "case {case}, body {i} axis {k}: r' = {:?}, x + ‖δ₀‖·u = {want:?}: not §3.8's direction",
                    o.r[i][k]
                );
                    assert!(
                        o.p[i][k].bits() == x.p[i][k].bits(),
                        "case {case}, body {i} axis {k}: a momentum moved: not §3.8's direction"
                    );
                }
                assert_eq!(o.m[i].bits(), x.m[i].bits(), "the masses changed");
            }
        }
    }

    #[test]
    fn delta0_direction() {
        check_direction::<f64>(offset::<f64>);
        check_direction::<f32>(offset::<f32>);
        // ‖u‖ = 1 and Σu = 0: the offset of the zero state has norm exactly ‖δ₀‖ and sums to zero per component.
        let zero = State {
            m: [1.0 / 3.0; 3],
            r: [[0.0f64; 2]; 3],
            p: [[0.0; 2]; 3],
        };
        for d0 in [PROPOSED_DELTA_0, 1e-6, 0.5] {
            let o = offset(&zero, d0);
            let z = [[0.0; 2]; 3];
            let n = dist12(&z, &z, &o.r, &o.p);
            assert!(
                (n / d0 - 1.0).abs() <= 4.0 * f64::EPSILON,
                "‖δ₀·u‖ = {n} ≠ δ₀ = {d0}"
            );
            for k in 0..2 {
                assert_eq!(o.r[0][k] + o.r[1][k] + o.r[2][k], 0.0, "Σu ≠ 0 on axis {k}");
            }
        }
        // The shadow a sample starts with is the offset of its IC, in either form, independent of the sample's masses.
        for orbit in [burrau(), kepler_embedded()] {
            let ic = ic_at::<f64>(&orbit.ic);
            let x = State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            };
            let want = offset(&x, PROPOSED_DELTA_0);
            let prm = params::<f64>(PROPOSED_DELTA_0, PROPOSED_N_RENORM);
            let a = Benettin::<f64, Absolute>::new(&ic, CollisionRadius::none(), prm).shadow(&x);
            assert_eq!((bits6(&a.r), bits6(&a.p)), (bits6(&want.r), bits6(&want.p)));
            let d =
                Benettin::<f64, Displacement>::new(&ic, CollisionRadius::none(), prm).shadow(&x);
            for i in 0..3 {
                for k in 0..2 {
                    assert!(
                        (d.r[i][k] - want.r[i][k]).abs()
                            <= 2.0 * f64::EPSILON * want.r[i][k].abs().max(1.0)
                    );
                    assert_eq!(d.p[i][k], want.p[i][k]);
                }
            }
        }
    }

    negative_control!(
        delta0_direction,
        "a direction that also moves a momentum must fail",
        expected = "not §3.8's direction",
        check_direction::<f64>(|x, d0| {
            let mut o = offset(x, d0);
            o.p[2][0] += d0 * 0.5;
            o
        })
    );

    // ── The known exponent and the forms ────────────────────────────────────────────────────────────────────────────

    /// The largest real part of the roots of `s⁴ + s² + c = 0`, `c = (27/4)β`, from the roots: `s² = (−1 ± √(1 − 4c))/2`,
    /// then `s = ±√(s²)`, by complex square roots.
    fn largest_real_root(beta: f64) -> f64 {
        let c = 27.0 / 4.0 * beta;
        let disc = 1.0 - 4.0 * c;
        // s² as complex numbers (re, im).
        let s2: [(f64, f64); 2] = if disc >= 0.0 {
            [
                ((-1.0 + disc.sqrt()) / 2.0, 0.0),
                ((-1.0 - disc.sqrt()) / 2.0, 0.0),
            ]
        } else {
            [(-0.5, (-disc).sqrt() / 2.0), (-0.5, -(-disc).sqrt() / 2.0)]
        };
        // Re √z = √((|z| + Re z)/2); the roots come in ± pairs, so the largest real part is the non-negative one.
        s2.iter()
            .map(|&(a, b)| {
                let modulus = (a * a + b * b).sqrt();
                ((modulus + a) / 2.0).max(0.0).sqrt()
            })
            .fold(0.0, f64::max)
    }

    fn check_exponent(exponent: fn([f64; 3]) -> f64) {
        let masses = [
            [1.0 / 3.0; 3],
            [0.5, 0.3, 0.2],
            [0.98, 0.01, 0.01],
            [0.9, 0.05, 0.05],
            [0.6, 0.39, 0.01],
            [0.999, 0.0005, 0.0005],
        ];
        for m in masses {
            let mt: f64 = m.iter().sum();
            let beta = (m[0] * m[1] + m[0] * m[2] + m[1] * m[2]) / (mt * mt);
            assert!(
                (routh_beta(m) - beta).abs() <= 4.0 * f64::EPSILON,
                "β({m:?})"
            );
            let want = largest_real_root(beta);
            let got = exponent(m);
            assert!(
                (got - want).abs() <= 1e3 * f64::EPSILON,
                "masses {m:?} (27β = {}): the known exponent {got} is not Routh's {want}",
                27.0 * beta
            );
            if 27.0 * beta < 1.0 {
                assert_eq!(
                    got, 0.0,
                    "masses {m:?}: a linearly stable Lagrange orbit has exponent 0"
                );
            }
        }
        // Equal masses: 27β = 9, so s² = (−1 ± i√8)/2 and the largest real part is 1/√2.
        assert!((exponent([1.0 / 3.0; 3]) - 0.5f64.sqrt()).abs() <= 1e3 * f64::EPSILON);
    }

    #[test]
    fn lagrange_exponent_test() {
        check_exponent(lagrange_exponent);
    }

    negative_control!(
        lagrange_exponent_test,
        "the exponent without the inner root, ½√(27β − 1), must fail",
        expected = "is not Routh's",
        check_exponent(|m| {
            let x = 27.0 * routh_beta(m);
            if x > 1.0 {
                0.5 * (x - 1.0).sqrt()
            } else {
                0.0
            }
        })
    );

    /// How the payload's FTLE sample is integrated.
    type Payload = fn(&Ic<f32>, &WrapperUniforms<f32>, BenettinParams<f32>) -> SimStateFTLEOf<f32>;

    /// The payload's form, by `payload`, is the absolute one, bit for bit (the forms' shared start is
    /// `delta0_direction`'s, their shared reset `renormalise`'s).
    fn check_forms(payload: Payload) {
        // The payload stays in the absolute form until payload §8's criterion is met.
        for orbit in [
            burrau(),
            lagrange("Lagrange, (0.5, 0.3, 0.2)", [0.5, 0.3, 0.2], 30.0),
        ] {
            let icf = ic_at::<f32>(&orbit.ic);
            let k = key::<f32>(orbit.horizon, Some(3000));
            let prm = params::<f32>(PROPOSED_DELTA_0, PROPOSED_N_RENORM);
            let stored = payload(&icf, &k, prm);
            let abs = ftle_run::<f32, Absolute>(&icf, &k, prm);
            assert!(
            bits6(&stored.r_sh) == bits6(&abs.r_sh)
                && bits6(&stored.p_sh) == bits6(&abs.p_sh)
                && stored.S.to_bits() == abs.S.to_bits(),
            "{}: the payload's shadow is not the absolute form's: switched without the criterion",
            orbit.name
        );
        }
    }

    #[test]
    fn forms_one_map() {
        check_forms(|ic, k, prm| {
            crate::march_support::ftle::<Yoshida4, f32>(ic, k, CollisionRadius::none(), prm, false)
        });
    }

    negative_control!(
        forms_one_map,
        "a payload holding the displacement form's shadow must fail",
        expected = "switched without the criterion",
        check_forms(ftle_run::<f32, Displacement>)
    );
}

/// The shadow's own projection: a collision only the shadow sees, and a shadow that starts on its sample,
/// whose failed sum marks `ftle` invalid. At f32, the payload's precision, read through the generated read side
/// (`sim_state_from_ftle`) as the fragment's twin. Each name carries `shadow_own_projection`, so
/// `cargo test -p kernel shadow_own_projection` runs them.
///
/// - `shadow_own_projection_shadow_only_collision`: at a nonzero `r_coll` that only the
///   shadow comes inside, the shadow's detector fires, and every stored field (the sample's and the shadow's `r_sh`,
///   `p_sh`, `S`) is bit for bit that of the same run with the shadow's collision test removed; the sample is no
///   collision; the shadow renormalised; `ftle_valid` stays true and `ftle` finite. Control: a shadow whose collision
///   ends its march.
/// - `shadow_own_projection_coincident_shadow`: a shadow whose
///   `‖δ₀‖` is below f32's resolution at the sample's state starts on the sample, so `δ = 0` and its sum is `−∞`, at the
///   first renormalisation or only in the finalised sum: a healthy sample (bitwise the base tier's) stores no NaN or
///   infinity, its `S` is `S_FAILED_BITS`; `ftle_valid` is false and `ftle` NaN. Control: the mark read as valid
///   (`ftle_valid` without its clause on `S`).
/// - `shadow_own_projection_aggregate_drops`: a mean over `ftle` taken by
///   `ftle_valid` over healthy samples and the failed-sum one equals the healthy samples' mean and counts them only.
///   Control: the same mean where the mark is read as valid.
///
/// **Domain** (pitfalls §10): Yoshida-4 at f32, the close pair at separation 0.03 over the sim key at `t = 1`, `r_coll`
/// a nonzero radius placed between the sample's and the shadow's least separations, or below both.
///
/// Each test has a registered negative control naming the panic it expects.
mod shadow_projection {

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    #[cfg(feature = "controls")]
    use kernel::driver::advance::{Advance, AdvanceParams};
    use kernel::driver::benettin::{offset, Absolute, Benettin, BenettinParams};
    use kernel::driver::cadence::monitored;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::march::march_detecting;
    #[cfg(feature = "controls")]
    use kernel::driver::march::CoMarch;
    use kernel::driver::march::WrapperUniforms;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::State;
    #[cfg(feature = "controls")]
    use kernel::payload::{benettin_delta, ftle};
    use kernel::payload::{
        completed_renorms, sd_is_failed, sd_state, sim_state_from_ftle, tm_t_end_step, ReadParams,
        SimStateBaseOf, SimStateFTLE, STATE_COLLISION, S_FAILED_BITS,
    };
    use validation::drift::sim_key;
    use validation::negative_control;

    /// The close pair (separation 0.03, on a circular mutual orbit) with a third body far off, the centre of mass at the
    /// origin and every position component a shadow offset touches nonzero, so an offset below f32's resolution there
    /// leaves the state unchanged.
    fn pair() -> Ic<f32> {
        let p = ((2.0f64 / 3.0 / 0.03).sqrt() / 2.0 / 3.0) as f32;
        let third = 1.0f32 / 3.0;
        Ic {
            m: [third; 3],
            r: [[-0.015, -third], [0.015, -third], [0.0, 2.0 * third]],
            p: [[0.0, -p], [0.0, p], [0.0, 0.0]],
        }
    }

    fn key() -> WrapperUniforms<f32> {
        sim_key::<f32>(1.0)
    }

    /// The generated read side's parameters for `params`.
    fn read_params(params: &BenettinParams<f32>) -> ReadParams {
        let k = key();
        ReadParams {
            dt_macro: k.dt_macro,
            delta_0: params.delta_0,
            n_renorm: params.n_renorm,
            horizon_steps: k.horizon_steps,
            delta_sync: 0.125,
        }
    }

    /// A read of `(ftle, ftle_valid)` from a stored FTLE-tier sample.
    type Reader = fn(&SimStateFTLE, &ReadParams) -> (f32, bool);

    /// The generated read side's (`sim_state_from_ftle`, the fragment's Rust twin).
    fn generated(s: &SimStateFTLE, rp: &ReadParams) -> (f32, bool) {
        let read = sim_state_from_ftle(s, [0; 4], false, 0.0, false, pair().m, rp);
        (read.ftle, read.ftle_valid)
    }

    /// `ftle_valid` with its clause on `S` dropped (the control's reader): the mark read as a sum.
    #[cfg(feature = "controls")]
    fn without_clause(s: &SimStateFTLE, rp: &ReadParams) -> (f32, bool) {
        let n = tm_t_end_step(s.times);
        let valid = !sd_is_failed(s.packed_a) && n > 0 && completed_renorms(n, rp.n_renorm) > 0;
        let d = benettin_delta(s.r, s.p, s.r_sh, s.p_sh);
        (ftle(s.S, d, rp.delta_0, n, rp.dt_macro, valid), valid)
    }

    /// Every stored member's bits, in declaration order.
    fn bits(s: &SimStateFTLE) -> Vec<u32> {
        let reals = [s.r, s.p, s.r_sh, s.p_sh]
            .into_iter()
            .flatten()
            .flatten()
            .chain([s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min])
            .map(f32::to_bits);
        reals
            .chain([s.packed_a, s.packed_b, s.times, s.total_substeps])
            .chain([u32::from(s.closure_step), u32::from(s._reserved)])
            .collect()
    }

    /// The sample's own stored members' bits (every member but the shadow's `r_sh`, `p_sh`, `S`).
    fn sample_bits(s: &SimStateFTLE) -> Vec<u32> {
        let reals = [s.r, s.p]
            .into_iter()
            .flatten()
            .flatten()
            .chain([s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min])
            .map(f32::to_bits);
        reals
            .chain([s.packed_a, s.packed_b, s.times, s.total_substeps])
            .chain([u32::from(s.closure_step), u32::from(s._reserved)])
            .collect()
    }

    /// The base tier's members' bits, in [`sample_bits`]' order.
    fn base_bits(s: &SimStateBaseOf<f32>) -> Vec<u32> {
        let reals = [s.r, s.p]
            .into_iter()
            .flatten()
            .flatten()
            .chain([s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min])
            .map(f32::to_bits);
        reals
            .chain([s.packed_a, s.packed_b, s.times, s.total_substeps])
            .chain([u32::from(s.closure_step), u32::from(s._reserved)])
            .collect()
    }

    /// An FTLE-tier run: the sample's cadence at `sample_radius`, its shadow's at `shadow_radius`; the stored sample and
    /// whether the shadow's own detector fired.
    type Run =
        fn(&Ic<f32>, CollisionRadius, CollisionRadius, BenettinParams<f32>) -> (SimStateFTLE, bool);

    /// The kernel's co-march with each trajectory's own threshold.
    fn run(
        ic: &Ic<f32>,
        sample_radius: CollisionRadius,
        shadow_radius: CollisionRadius,
        params: BenettinParams<f32>,
    ) -> (SimStateFTLE, bool) {
        let mut cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, sample_radius);
        let mut shadow = Benettin::<f32, Absolute>::new(ic, shadow_radius, params);
        let out = crate::march_support::with_co_loop::<Yoshida4, f32, _, _>(
            ic,
            &key(),
            &mut cadence,
            &mut shadow,
        );
        let out = monitored(out, &cadence);
        (shadow.write(out), shadow.cadence().detector().fired())
    }

    // ── shadow_own_projection_shadow_only_collision ──────────────────────────────────────────────────────────

    fn pair_params() -> BenettinParams<f32> {
        BenettinParams {
            delta_0: 1e-3,
            n_renorm: 1,
        }
    }

    /// The sample's and the shadow's least `d²` at `r_coll = 0`, each from its own detector's latch.
    fn least_d2(ic: &Ic<f32>) -> (f32, f32) {
        let mut cadence = WrapperCadence::new(&ic.m, &ic.r, &ic.p);
        let mut shadow = Benettin::<f32, Absolute>::new(ic, CollisionRadius::none(), pair_params());
        crate::march_support::with_co_loop::<Yoshida4, f32, _, _>(
            ic,
            &key(),
            &mut cadence,
            &mut shadow,
        );
        (
            cadence.detector().latch().d2(),
            shadow.cadence().detector().latch().d2(),
        )
    }

    fn check_shadow_only_collision(under_test: Run) {
        let ic = pair();
        let (sample_d2, shadow_d2) = least_d2(&ic);
        assert!(
            shadow_d2 < sample_d2,
            "fixture: the shadow's least d² {shadow_d2} is not below the sample's {sample_d2}"
        );
        let radius = CollisionRadius::from_squared(0.5 * (shadow_d2 + sample_d2));
        assert!(radius.squared() > 0.0, "fixture: r_coll is zero");

        let (s, fired) = under_test(&ic, radius, radius, pair_params());
        assert!(
            fired,
            "the shadow's own detector did not fire: no shadow-only collision"
        );
        let (removed, removed_fired) = run(&ic, radius, CollisionRadius::none(), pair_params());
        assert!(
            !removed_fired,
            "fixture: the shadow without a collision test fired"
        );
        assert_eq!(
            bits(&s),
            bits(&removed),
            "the run differs from the same run with the shadow's collision test removed"
        );
        let base = march_detecting::<Yoshida4, f32>(
            &ic,
            &kernel::driver::march::LoopUniforms::defaults(&key()),
            radius,
            false,
            u32::MAX,
        );
        assert_eq!(
            sample_bits(&s),
            base_bits(&base),
            "the sample is not the base tier's"
        );
        assert_ne!(sd_state(s.packed_a), STATE_COLLISION, "the sample collided");
        let n = tm_t_end_step(s.times);
        assert!(
            completed_renorms(n, pair_params().n_renorm) > 0 && s.S != 0.0 && s.S.is_finite(),
            "the shadow did not renormalise as a moving neighbour: n = {n}, S = {}",
            s.S
        );
        let (lambda, valid) = generated(&s, &read_params(&pair_params()));
        assert!(
            valid && lambda.is_finite(),
            "beside a shadow-only collision ftle_valid is {valid} and ftle {lambda}"
        );
    }

    #[test]
    fn shadow_own_projection_shadow_only_collision() {
        check_shadow_only_collision(run);
    }

    /// A co-march whose shadow stops once its own detector has fired, as a shadow terminal would stop it.
    #[cfg(feature = "controls")]
    struct StopsAtTerminal(Benettin<f32, Absolute>);

    #[cfg(feature = "controls")]
    impl CoMarch<f32> for StopsAtTerminal {
        fn after_block<A: Advance>(
            &mut self,
            start: &State<f32>,
            end: &State<f32>,
            t_now: u32,
            params: &AdvanceParams<f32>,
            taken: u32,
        ) {
            if !self.0.cadence().detector().fired() {
                self.0.after_block::<A>(start, end, t_now, params, taken);
            }
        }

        fn on_landing(&mut self, end: &State<f32>) {
            if !self.0.cadence().detector().fired() {
                self.0.on_landing(end);
            }
        }
    }

    negative_control!(
        shadow_own_projection_shadow_only_collision,
        "a shadow whose collision ends its march must fail",
        expected = "the run differs from the same run with the shadow's collision test removed",
        check_shadow_only_collision(|ic, sample_radius, shadow_radius, params| {
            let mut cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, sample_radius);
            let mut shadow = StopsAtTerminal(Benettin::new(ic, shadow_radius, params));
            let out = crate::march_support::with_co_loop::<Yoshida4, f32, _, _>(
                ic,
                &key(),
                &mut cadence,
                &mut shadow,
            );
            let out = monitored(out, &cadence);
            (shadow.0.write(out), shadow.0.cadence().detector().fired())
        })
    );

    // ── shadow_own_projection_coincident_shadow ──────────────────────────────────────────────────────────────

    /// `‖δ₀‖ = 10⁻¹²`: each offset component, `±5·10⁻¹³`, is far below half an ulp of the pair's positions (`ulp(0.015) ≈
    /// 9.3·10⁻¹⁰`), so the shadow starts on the sample.
    const UNRESOLVED_DELTA_0: f32 = 1e-12;

    /// A nonzero `r_coll` below the pair's separation, which no trajectory comes inside.
    fn small_radius() -> CollisionRadius {
        CollisionRadius::from_squared(1e-4)
    }

    /// The coincident shadow's runs: renormalised every 10 macro-steps (the sum goes `−∞` at the first), or never within
    /// the run (only the finalised sum at write is `−∞`).
    fn coincident_runs() -> Vec<(BenettinParams<f32>, SimStateFTLE)> {
        let ic = pair();
        let x = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let start = offset(&x, UNRESOLVED_DELTA_0);
        assert!(
            start.r == x.r && start.p == x.p,
            "fixture: the offset at ‖δ₀‖ = 1e-12 moved the state"
        );
        [10, 100_000]
            .into_iter()
            .map(|n_renorm| {
                let params = BenettinParams {
                    delta_0: UNRESOLVED_DELTA_0,
                    n_renorm,
                };
                let (s, _) = crate::march_support::ftle_with::<Yoshida4, f32, Absolute>(
                    &ic,
                    &key(),
                    small_radius(),
                    params,
                    false,
                );
                (params, s)
            })
            .collect()
    }

    fn check_coincident_shadow(read: Reader) {
        let base = march_detecting::<Yoshida4, f32>(
            &pair(),
            &kernel::driver::march::LoopUniforms::defaults(&key()),
            small_radius(),
            false,
            u32::MAX,
        );
        for (params, s) in coincident_runs() {
            let at = params.n_renorm;
            assert!(
                !sd_is_failed(s.packed_a) && sd_state(s.packed_a) != STATE_COLLISION,
                "fixture (n_renorm {at}): the sample is not healthy"
            );
            assert_eq!(
                sample_bits(&s),
                base_bits(&base),
                "n_renorm {at}: the shadow's failed sum reached the sample"
            );
            let shadow_fields: Vec<f32> = [s.r_sh, s.p_sh]
                .into_iter()
                .flatten()
                .flatten()
                .chain([s.S])
                .collect();
            assert!(
            shadow_fields.iter().all(|v| v.is_finite()),
            "n_renorm {at}: the shadow's stored fields hold a non-finite value: {shadow_fields:?}"
        );
            assert_eq!(
                s.S.to_bits(),
                S_FAILED_BITS,
                "n_renorm {at}: a −∞ sum did not store the mark"
            );
            let (lambda, valid) = read(&s, &read_params(&params));
            assert!(
                !valid && lambda.is_nan(),
                "n_renorm {at}: a non-finite shadow sum reads ftle_valid {valid}, ftle {lambda}"
            );
        }
    }

    #[test]
    fn shadow_own_projection_coincident_shadow() {
        check_coincident_shadow(generated);
    }

    negative_control!(
        shadow_own_projection_coincident_shadow,
        "a non-finite shadow S read as valid must fail",
        expected = "a non-finite shadow sum reads ftle_valid true",
        check_coincident_shadow(without_clause)
    );

    // ── shadow_own_projection_aggregate_drops ────────────────────────────────────────────────────────────────

    /// The mean of `ftle` over the samples whose `ftle_valid` holds, and how many there are.
    fn mean_by_validity(samples: &[(SimStateFTLE, ReadParams)], read: Reader) -> (f64, usize) {
        let valid: Vec<f64> = samples
            .iter()
            .map(|(s, rp)| read(s, rp))
            .filter(|&(_, v)| v)
            .map(|(l, _)| f64::from(l))
            .collect();
        (valid.iter().sum::<f64>() / valid.len() as f64, valid.len())
    }

    fn check_aggregate_drops(read: Reader) {
        let ic = pair();
        let healthy: Vec<(SimStateFTLE, ReadParams)> = [(1e-3, 1), (2e-3, 1), (1e-3, 2)]
            .into_iter()
            .map(|(delta_0, n_renorm)| {
                let params = BenettinParams { delta_0, n_renorm };
                let (s, _) = crate::march_support::ftle_with::<Yoshida4, f32, Absolute>(
                    &ic,
                    &key(),
                    small_radius(),
                    params,
                    false,
                );
                (s, read_params(&params))
            })
            .collect();
        let (want, count) = mean_by_validity(&healthy, generated);
        assert!(
            count == healthy.len() && want.is_finite(),
            "fixture: the healthy samples are not all valid and finite"
        );
        let mut all = healthy.clone();
        all.extend(
            coincident_runs()
                .into_iter()
                .map(|(params, s)| (s, read_params(&params))),
        );
        let (got, got_count) = mean_by_validity(&all, read);
        assert!(
        got_count == healthy.len() && got.to_bits() == want.to_bits(),
        "the aggregate over ftle did not drop the failed-sum samples: mean {got} over {got_count}, want {want} over {}",
        healthy.len()
    );
    }

    #[test]
    fn shadow_own_projection_aggregate_drops() {
        check_aggregate_drops(generated);
    }

    negative_control!(
        shadow_own_projection_aggregate_drops,
        "an aggregate whose read takes the mark as valid must fail",
        expected = "the aggregate over ftle did not drop the failed-sum samples",
        check_aggregate_drops(without_clause)
    );
}

mod ftle_loop {
    //! The FTLE shadow as the one loop's co-march (`kernel::driver::benettin::march_ftle_with`), held to the pins of the
    //! wrapper's shadow.
    //!
    //! **The criterion.** Under `none` at the defaults (`Δ_sync = 1/8`, `dt_step = 0.001`, `T ≤ 65.535`), with the stop
    //! option off, the loop's blocks were the wrapper's macro-steps and its landings the wrapper's landing macro-steps, and
    //! its co-march hook was called with the same start state, `N_sub`, substeps taken and landing state. The pins
    //! (`fixtures/ftle_pins/wrapper_pins.txt`) are the wrapper's values at every case below; nothing re-blesses them. For every fixture, `none` stepper, precision and shadow form:
    //! - `S`, `r_sh` and `p_sh` are the pins', bit for bit;
    //! - the FTLE read (`ftle_read`) is the pins', bit for bit (a NaN read pinned as one word);
    //! - the sample's own `r`, `p` and `t_end_step` are the pins';
    //! - the renormalisations the shadow actually took (counted where its count of landings since the last one returns to
    //!   0) are the pins', and equal `completed_renorms` of the stored `t_end_step`.
    //!
    //! Any differing bit fails.
    //!
    //! **The stop option on**: the loop tests escape at landings, so its march stops at the landing after the escape fires.
    //! The stopped shadow is the live march's (stop off) ended at that landing, bit for bit: `S` freezes at the label.

    use kernel::decode::Ic;
    use kernel::detect::collision::CollisionRadius;
    use kernel::driver::advance::{Advance, AdvanceParams};
    use kernel::driver::benettin::{
        completed_renorms, ftle_read, march_ftle_with, Absolute, Benettin, BenettinParams,
        CancellationFree, Displacement, Plain, ShadowForm,
    };
    use kernel::driver::cadence::monitored;
    use kernel::driver::cadence::WrapperCadence;
    use kernel::driver::carried::Carried;
    use kernel::driver::march::{march, LoopUniforms, Pair};
    use kernel::driver::march::{CoMarch, WrapperReal, WrapperUniforms};
    use kernel::occupant::kdk::Kdk;
    use kernel::occupant::rk4::Rk4;
    use kernel::occupant::yoshida4::Yoshida4;
    use kernel::occupant::yoshida6::Yoshida6;
    use kernel::occupant::{State, Stepper};
    use kernel::payload::{landings, tm_t_end_step, SimStateFTLEOf};
    use kernel::regularisation::NoRegularisation;
    use validation::drift::{ic_at, sim_key, AsR};
    use validation::measure::benettin::{
        burrau, figure_eight, kepler_embedded, lagrange, Orbit, PROPOSED_DELTA_0, PROPOSED_N_RENORM,
    };
    use validation::negative_control;

    const FILE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/ftle_pins/wrapper_pins.txt"
    );

    /// A precision the cases run at.
    trait P: WrapperReal + std::fmt::Debug {
        const PRECISION: &'static str;
        fn bits(self) -> u64;
    }

    impl P for f32 {
        const PRECISION: &'static str = "f32";
        fn bits(self) -> u64 {
            u64::from(self.to_bits())
        }
    }

    impl P for f64 {
        const PRECISION: &'static str = "f64";
        fn bits(self) -> u64 {
            self.to_bits()
        }
    }

    /// The fixtures: the calibration orbits and the figure-eight.
    fn orbits() -> Vec<Orbit> {
        vec![
            kepler_embedded(),
            burrau(),
            lagrange("Lagrange", [1.0 / 3.0; 3], 30.0),
            figure_eight(10.0),
        ]
    }

    /// The horizons each fixture runs to, all at or under `T = 65.535`.
    const HORIZONS: [f64; 2] = [1.0, 10.0];

    /// The shadow's renormalisation intervals: the proposed one, and one that does not divide the landings evenly.
    const N_RENORMS: [u32; 2] = [PROPOSED_N_RENORM, 3];

    /// What a case left: the stored sample and the renormalisations the shadow took.
    struct Out<R: WrapperReal> {
        s: SimStateFTLEOf<R>,
        renorms: u32,
    }

    /// A shadow beside the sample, counting the renormalisations it takes; `skew` adds to the `N_sub` it is replayed at,
    /// the controls' broken shadow.
    struct Counting<R, F: ShadowForm> {
        inner: Benettin<R, F>,
        renorms: u32,
        skew: u32,
    }

    impl<R: WrapperReal, F: ShadowForm> CoMarch<R> for Counting<R, F> {
        fn after_block<A: Advance>(
            &mut self,
            start: &State<R>,
            end: &State<R>,
            t_now: u32,
            params: &AdvanceParams<R>,
            taken: u32,
        ) {
            let params = AdvanceParams {
                n_sub: params.n_sub + self.skew,
                ..*params
            };
            let taken = taken + self.skew;
            self.inner
                .after_block::<A>(start, end, t_now, &params, taken);
        }

        fn on_landing(&mut self, end: &State<R>) {
            self.inner.on_landing(end);
            if self.inner.since() == 0 {
                self.renorms += 1;
            }
        }
    }

    fn params<R: P>(n_renorm: u32) -> BenettinParams<R>
    where
        f64: AsR<R>,
    {
        BenettinParams {
            delta_0: PROPOSED_DELTA_0.to_r(),
            n_renorm,
        }
    }

    /// The loop's march of the case, its shadow counted and replayed `skew` substeps off the sample's `N_sub`.
    fn on_loop<S: Stepper, R: P, F: ShadowForm>(
        ic: &Ic<R>,
        u: &LoopUniforms<R>,
        n_renorm: u32,
        stop: bool,
        skew: u32,
    ) -> Out<R>
    where
        f64: AsR<R>,
    {
        let radius = CollisionRadius::none();
        let cadence =
            WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius).stopping_on_escape(stop);
        let mut co = Counting {
            inner: Benettin::<R, F>::new(ic, radius, params(n_renorm)),
            renorms: 0,
            skew,
        };
        let mut carried = Carried::unregistered();
        let (out, cadence) = march::<NoRegularisation, S, R, _, _>(
            ic,
            u,
            cadence,
            &mut co,
            &mut carried,
            u.landings,
            u32::MAX,
        );
        let s = co.inner.write(monitored(out, &cadence));
        if skew == 0 {
            let entry =
                march_ftle_with::<S, R, F>(ic, u, radius, params(n_renorm), stop, u.landings).0;
            assert_eq!(s, entry, "the counted loop march is not march_ftle_with's");
        }
        Out {
            s,
            renorms: co.renorms,
        }
    }

    /// The words a case is held to: `S`, `r_sh`, `p_sh`, the read, the sample's `r`, `p`, `t_end_step`, the
    /// renormalisations taken and `completed_renorms`.
    fn words<R: P>(o: &Out<R>, w: &WrapperUniforms<R>, n_renorm: u32) -> Vec<u64>
    where
        f64: AsR<R>,
    {
        let s = &o.s;
        let read = ftle_read(s, &params::<R>(n_renorm), w.dt_macro);
        let n = tm_t_end_step(s.times);
        let n_land = landings(
            n,
            kernel::regularisation::sync::delta_sync::<f32>(),
            kernel::driver::substep::Quantise::quantise(w.dt_macro),
        );
        let mut v = vec![s.S.bits()];
        for x in [s.r_sh, s.p_sh, s.r, s.p] {
            for b in x {
                v.extend(b.map(P::bits));
            }
        }
        // A NaN read is pinned as one word, whatever its payload.
        v.push(if read.is_nan() { u64::MAX } else { read.bits() });
        v.extend([
            u64::from(n),
            u64::from(o.renorms),
            u64::from(completed_renorms(n_land, n_renorm)),
        ]);
        v
    }

    /// One case's name.
    fn name<R: P>(orbit: &str, stepper: &str, form: &str, t: f64, n_renorm: u32) -> String {
        format!(
            "{orbit}|{stepper}|{}|{form}|T={t}|n_renorm={n_renorm}",
            R::PRECISION
        )
    }

    /// Every case of one stepper, precision and form: its name and its words from the loop (replayed `skew` off).
    fn cases_in<S: Stepper, R: P, F: ShadowForm>(
        stepper: &str,
        form: &str,
        skew: u32,
        out: &mut Vec<(String, Vec<u64>)>,
    ) where
        f64: AsR<R>,
    {
        for orbit in orbits() {
            let ic = ic_at::<R>(&orbit.ic);
            for t in HORIZONS {
                let w = sim_key::<R>(t);
                let u = LoopUniforms::defaults(&w);
                for n_renorm in N_RENORMS {
                    let looped = on_loop::<S, R, F>(&ic, &u, n_renorm, false, skew);
                    out.push((
                        name::<R>(orbit.name, stepper, form, t, n_renorm),
                        words(&looped, &w, n_renorm),
                    ));
                }
            }
        }
    }

    fn cases_at<R: P>(skew: u32, out: &mut Vec<(String, Vec<u64>)>)
    where
        f64: AsR<R>,
    {
        macro_rules! each_form {
            ($s:ty, $name:literal) => {
                cases_in::<$s, R, Absolute>($name, "absolute", skew, out);
                cases_in::<$s, R, Displacement<Plain>>($name, "a1", skew, out);
                cases_in::<$s, R, Displacement<CancellationFree>>($name, "a2", skew, out);
            };
        }
        each_form!(Kdk, "kdk");
        each_form!(Yoshida4, "yoshida4");
        each_form!(Yoshida6, "yoshida6");
        each_form!(Rk4, "rk4");
    }

    fn all_cases(skew: u32) -> Vec<(String, Vec<u64>)> {
        let mut out = Vec::new();
        cases_at::<f32>(skew, &mut out);
        cases_at::<f64>(skew, &mut out);
        out
    }

    fn line(name: &str, words: &[u64]) -> String {
        let w: Vec<String> = words.iter().map(|x| format!("{x:016x}")).collect();
        format!("{name} {}", w.join(" "))
    }

    fn check(skew: u32) {
        let cases = all_cases(skew);
        let pins = std::fs::read_to_string(FILE).expect("the pin file");
        let pinned: Vec<&str> = pins.lines().collect();
        assert_eq!(
            pinned.len(),
            cases.len(),
            "the pin file holds another set of cases"
        );
        let mut bad = Vec::new();
        let mut renormalised = 0;
        for ((n, ours), want) in cases.iter().zip(&pinned) {
            if line(n, ours) != *want {
                bad.push(format!("  loop: {}\n  want: {want}", line(n, ours)));
            }
            let k = ours.len();
            assert_eq!(
                ours[k - 2],
                ours[k - 1],
                "{n}: renormalisations taken against completed_renorms"
            );
            renormalised += usize::from(ours[k - 2] > 0);
        }
        // Every case renormalised at least once, so the shadow's sum is read, not only its start.
        assert_eq!(renormalised, cases.len(), "a case took no renormalisation");
        println!("{} cases, {} differing", cases.len(), bad.len());
        assert!(
            bad.is_empty(),
            "the loop's shadow differs from the pins in {} of {} cases:\n{}",
            bad.len(),
            cases.len(),
            bad.join("\n")
        );
    }

    #[test]
    fn ftle_loop_pins() {
        check(0);
    }

    negative_control!(
        ftle_loop_pins,
        "The shadow replayed at one more substep than the sample's N_sub misses the pins.",
        expected = "the loop's shadow differs from the pins",
        check(1)
    );

    /// Three equal bodies on an equilateral triangle of circumradius 1, each moving straight out at `speed`: an escape.
    fn spreading(speed: f64) -> Ic<f64> {
        let dirs = [0.0f64, 2.0, 4.0].map(|k| {
            let a = k * std::f64::consts::FRAC_PI_3;
            [a.cos(), a.sin()]
        });
        let m = 1.0 / 3.0;
        Ic {
            m: [m; 3],
            r: dirs,
            p: dirs.map(|[x, y]| [m * speed * x, m * speed * y]),
        }
    }

    /// The stop option on, on fixtures that escape before `T`: the loop stops at the landing after the escape fires. The
    /// stopped shadow is the live march's (stop off) ended `early` landings before that landing, bit for bit; returns each
    /// case and the tick it stopped at.
    fn stop_cases(early: u32) -> Vec<(String, u32)> {
        let t = 4.0;
        let mut out = Vec::new();
        for speed in [3.0, 10.0] {
            let ic = spreading(speed);
            let w = sim_key::<f64>(t);
            let u = LoopUniforms::defaults(&w);
            let stopped = on_loop::<Yoshida4, f64, Absolute>(&ic, &u, 1, true, 0);
            let n = tm_t_end_step(stopped.s.times);
            if n >= w.horizon_steps {
                continue;
            }
            let k = n / 125;
            let live = LoopUniforms {
                landings: k - early,
                ..u
            };
            let through = on_loop::<Yoshida4, f64, Absolute>(&ic, &live, 1, false, 0);
            assert_eq!(
                (
                    stopped.s.S.to_bits(),
                    stopped.s.r_sh,
                    stopped.s.p_sh,
                    stopped.renorms
                ),
                (
                    through.s.S.to_bits(),
                    through.s.r_sh,
                    through.s.p_sh,
                    through.renorms
                ),
                "speed {speed}: the stopped shadow is not the live march's ended at its landing"
            );
            out.push((format!("speed {speed}"), n));
        }
        out
    }

    #[test]
    fn stop_on_escape_is_the_landing() {
        let cases = stop_cases(0);
        for (n, tick) in &cases {
            println!("{n}: stopped at tick {tick}");
            // A stop under `none` is at a landing.
            assert_eq!(tick % 125, 0, "{n}: stopped off a landing");
        }
        assert!(
            !cases.is_empty(),
            "no fixture escaped before T, so nothing was measured"
        );
    }

    negative_control!(
        stop_on_escape_is_the_landing,
        "The live march ended one landing short of the stop is not the stopped shadow.",
        expected = "the stopped shadow is not the live march's",
        drop(stop_cases(1))
    );

    /// A regularised pair has no joint shadow march: its FTLE entry stores the failed shadow, so the read is NaN, and the
    /// sample is the march without a shadow.
    fn regularised_reads_invalid(force: bool) {
        type Hg = kernel::stage::survey::SurveyOccupant;
        let orbit = burrau();
        let ic = ic_at::<f64>(&orbit.ic);
        let w = sim_key::<f64>(10.0);
        let u = LoopUniforms::defaults(&w);
        let p = params::<f64>(1);
        let (s, _) = march_ftle_with::<Hg, f64, Absolute>(
            &ic,
            &u,
            CollisionRadius::none(),
            p,
            false,
            u.landings,
        );
        let s = if force {
            // The shadow handed to the regulariser anyway: renormalised at landings, never stepped.
            let cadence = WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, CollisionRadius::none());
            let mut shadow = Benettin::<f64, Absolute>::new(&ic, CollisionRadius::none(), p);
            let mut carried = Carried::unregistered();
            let (out, cadence) = march::<<Hg as Pair>::Reg, <Hg as Pair>::Step, f64, _, _>(
                &ic,
                &u,
                cadence,
                &mut shadow,
                &mut carried,
                u.landings,
                u32::MAX,
            );
            shadow.write(monitored(out, &cadence))
        } else {
            s
        };
        let read = ftle_read(&s, &p, w.dt_macro);
        assert!(
            read.is_nan(),
            "a regularised pair's FTLE read {read}, not NaN"
        );
        let plain = kernel::driver::march::march_detecting::<Hg, f64>(
            &ic,
            &u,
            CollisionRadius::none(),
            false,
            u.landings,
        );
        assert_eq!(
            (s.r, s.p, s.times),
            (plain.r, plain.p, plain.times),
            "the sample moved with the shadow"
        );
    }

    #[test]
    fn regularised_pair_reads_no_ftle() {
        regularised_reads_invalid(false);
    }

    negative_control!(
        regularised_pair_reads_no_ftle,
        "A shadow handed to a regularised pair anyway is renormalised, never stepped, and reads a valid FTLE.",
        expected = "a regularised pair's FTLE read",
        regularised_reads_invalid(true)
    );
}
