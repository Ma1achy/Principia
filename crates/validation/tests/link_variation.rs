//! The link-variation diagnostic (REQ-VAL-024; validation ground-truth note § "Link variation as a conditioning
//! diagnostic (not a default change)"; inverse-encode contract Part 7): one row per selection of the registry's entries
//! across the blocks, each reporting `residual_L` and `κ_L` with the selection's links as its provenance, the default
//! link untouched.
//!
//! - `link_variation_covers_the_registry`: the rows are exactly the product, over the blocks, of the registry entries
//!   onto each block's slot codomain (`ledger::links`), mass outermost, each block's entries in registry order.
//! - `link_variation_rows_name_their_selection`: the first row is the default selection's, bit for bit against
//!   `ingest` under `Defaults`; two rows that name one link on a block place the IC at the same controls of that block
//!   (each block's controls are its own link's inverse alone); every row's links pass the registry's check; and the
//!   defaults are the same after the diagnosis.
//! - `link_variation_reports_residual_and_kappa`: at an IC near the simplex's edge, in a foreign frame, the default mass
//!   link clamps and misses `ε_phys`, while the edge-reaching `stick_breaking` reaches it unclamped: the conditioning
//!   difficulty the diagnostic exists to tell from a fundamental one. Its `κ` there is about 4·10⁴, so its residual is
//!   held to `κ·ε_phys` and to a millionth of the default row's (the test's choice, applied per R-369: the corpus gives
//!   `ε_phys` for an interior point and no threshold on `κ`).
//! - `link_variation_reaches_a_two_block_ic`: at an IC near the simplex's edge whose first momentum control sits past
//!   `sigmoid_q`'s clamp, every selection off the default in at most one block clamps and misses `ε_phys`, and a
//!   selection off it in both the mass and the momenta reaches it unclamped within `κ·ε_phys`: the case a diagnostic
//!   varying one block at a time would read as fundamental.
//!
//! The ICs are test data, not register constants (REQ-SYS-082).

use engine::contract::sim_config::Links;
use kernel::decode::{decode, Ic, Latent};
use kernel::encode::encode;
use kernel::encode::ingest::ingest;
use kernel::generated::links::{
    Defaults, PeriodicBeta, Select, SigmoidAlpha, StickBreaking, TanhQ,
};
use ledger::links::{registered, slots};
use validation::link_variation::{diagnose, Row};
use validation::negative_control;
use validation::roundtrip::{eps_phys, phys};

/// Each block of `Links` and the registry slot whose codomain it takes.
const BLOCKS: [(&str, &str); 4] = [
    ("mass", "mass"),
    ("alpha", "alpha"),
    ("beta", "beta"),
    ("momenta", "q0"),
];

/// A scalene triangle at rest with masses `m`, turned by 0.4 rad and offset, so `C` meets a foreign frame.
fn at_rest(m: [f64; 3]) -> Ic<f64> {
    let (c, s) = (0.4f64.cos(), 0.4f64.sin());
    let place = |x: f64, y: f64| [c * x - s * y + 3.0, s * x + c * y - 1.0];
    Ic {
        m,
        r: [place(1.0, 3.0), place(-2.0, -1.0), place(1.0, -1.0)],
        p: [[0.0; 2]; 3],
    }
}

/// The Burrau masses, `(3, 4, 5)/12`.
fn burrau() -> Ic<f64> {
    at_rest([3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0])
}

/// A moving scalene triangle, so every momentum link's inverse is exercised (at rest each gives 0).
fn moving() -> Ic<f64> {
    Ic {
        m: [0.3, 0.25, 0.45],
        r: [[1.7, -0.2], [-0.9, 1.1], [0.6, -1.4]],
        p: [[0.22, -0.31], [-0.17, 0.09], [0.04, 0.26]],
    }
}

/// The registry entries onto `slot`'s codomain, in registry order.
fn entries(slot: &str) -> Vec<String> {
    let codomain = slots()
        .into_iter()
        .find(|s| s.name == slot)
        .expect("a slot")
        .codomain;
    registered()
        .iter()
        .filter(|(_, c)| *c == codomain)
        .map(|(link, _)| link.name.to_owned())
        .collect()
}

/// The selections the registry offers: the product of each block's entries, mass outermost, in registry order.
fn offered() -> Vec<[String; 4]> {
    let mut want = vec![Vec::new()];
    for (_, slot) in BLOCKS {
        want = want
            .into_iter()
            .flat_map(|head: Vec<String>| {
                entries(slot).into_iter().map(move |e| {
                    let mut next = head.clone();
                    next.push(e);
                    next
                })
            })
            .collect();
    }
    want.into_iter()
        .map(|v| v.try_into().expect("four blocks"))
        .collect()
}

/// A row's link ids, per block.
fn ids(r: &Row) -> [String; 4] {
    r.links.blocks().map(|(_, c)| c.id.clone())
}

/// The rows are exactly the selections the registry offers.
fn check_covers(rows: &[Row]) {
    let got: Vec<[String; 4]> = rows.iter().map(ids).collect();
    assert_eq!(got, offered(), "the rows are not the registry's selections");
}

#[test]
fn link_variation_covers_the_registry() {
    let rows = diagnose(&burrau());
    check_covers(&rows);
    assert_eq!(
        rows.len(),
        18,
        "two mass links times three each for α and the momenta, and β's one (R-919 Q1 (c))"
    );
}

negative_control!(
    link_variation_covers_the_registry,
    "a diagnosis missing a selection does not cover the registry",
    expected = "the rows are not the registry's selections",
    {
        let mut rows = diagnose(&burrau());
        rows.remove(1);
        check_covers(&rows)
    }
);

/// The latent controls each block sets: mass `z[6:8]`, `α` `z[0]`, `β` `z[1]`, momenta `z[2:6]`.
fn controls(block: &str) -> &'static [usize] {
    match block {
        "mass" => &[6, 7],
        "alpha" => &[0],
        "beta" => &[1],
        "momenta" => &[2, 3, 4, 5],
        other => panic!("no block `{other}`"),
    }
}

/// Each row names its own selection: the first is the default selection's, bit for bit against `ingest` under
/// `Defaults` at `ic`; every row's links pass the registry's check; and two rows naming one link on a block place the
/// IC at the same controls of that block, bit for bit.
fn check_named(rows: &[Row], ic: &Ic<f64>) {
    let want = ingest::<Defaults, f64, _>(ic, phys);
    let first = &rows[0];
    assert!(
        first.links == Links::defaults()
            && first.z.map(f64::to_bits) == want.encoded.z.z.map(f64::to_bits)
            && first.residual.to_bits() == want.residual.to_bits()
            && first.kappa.to_bits() == want.kappa.to_bits(),
        "the first row is not the default selection's"
    );
    for r in rows {
        r.links
            .check()
            .unwrap_or_else(|e| panic!("a row records links the registry refuses: {e}"));
    }
    for (b, (block, _)) in BLOCKS.iter().enumerate() {
        for x in rows {
            for y in rows.iter().filter(|y| ids(y)[b] == ids(x)[b]) {
                assert!(
                    controls(block)
                        .iter()
                        .all(|&k| x.z[k].to_bits() == y.z[k].to_bits()),
                    "two rows naming {} on {block} place the IC at different controls",
                    ids(x)[b]
                );
            }
        }
    }
}

#[test]
fn link_variation_rows_name_their_selection() {
    let before = Links::defaults();
    let ic = moving();
    let rows = diagnose(&ic);
    check_named(&rows, &ic);
    assert_eq!(
        Links::defaults(),
        before,
        "the diagnosis changed the default links"
    );
}

negative_control!(
    link_variation_rows_name_their_selection,
    "two rows whose α links are swapped do not name their selections",
    expected = "place the IC at different controls",
    {
        let ic = moving();
        let mut rows = diagnose(&ic);
        let j = rows
            .iter()
            .position(|r| r.links.alpha.id == "tanh_alpha")
            .expect("a tanh_alpha row");
        let a = rows[1].links.alpha.clone();
        rows[1].links.alpha = rows[j].links.alpha.clone();
        rows[j].links.alpha = a;
        check_named(&rows, &ic)
    }
);

/// How many blocks `r`'s selection takes off the default.
fn off_default(r: &Row) -> usize {
    let base = Links::defaults();
    base.blocks()
        .into_iter()
        .zip(r.links.blocks())
        .filter(|((_, a), (_, b))| a != b)
        .count()
}

/// The row whose selection is the default with `block`'s link `link`.
fn single<'a>(rows: &'a [Row], block: &str, link: &str) -> &'a Row {
    rows.iter()
        .find(|r| {
            off_default(r) <= 1
                && r.links
                    .blocks()
                    .into_iter()
                    .any(|(name, c)| name == block && c.id == link)
        })
        .expect("a single-block row")
}

/// At masses near the simplex's edge the default mass link clamps and misses `ε_phys`, and `stick_breaking` reaches
/// the IC unclamped, its residual within its `κ` times `ε_phys` and a millionth of the default row's, its `κ` finite
/// and positive; every row reports a finite residual and `κ`.
fn check_edge(rows: &[Row]) {
    let eps = eps_phys::<f64>();
    let (soft, stick) = (
        single(rows, "mass", "softmax_tanh"),
        single(rows, "mass", "stick_breaking"),
    );
    assert!(
        soft.clamped && soft.residual > eps,
        "the default mass link reaches the edge IC: clamped {}, residual {:e}",
        soft.clamped,
        soft.residual
    );
    assert!(
        !stick.clamped
            && stick.residual <= stick.kappa * eps
            && stick.residual * 1e6 < soft.residual,
        "stick_breaking does not reach the edge IC: clamped {}, residual {:e}, κ {:e}",
        stick.clamped,
        stick.residual,
        stick.kappa
    );
    assert!(
        stick.kappa.is_finite() && stick.kappa > 0.0,
        "stick_breaking's κ is {}",
        stick.kappa
    );
    for r in rows {
        assert!(
            r.residual.is_finite() && r.kappa.is_finite(),
            "the row of {:?} reports residual {}, κ {}",
            ids(r),
            r.residual,
            r.kappa
        );
    }
}

/// The edge masses: `m₁/m₀ = m₂/m₀ ≈ 2.5·10⁴`, past softmax ∘ μ_max·tanh's reach, `e^{2μ_max} ≈ 2.2·10⁴` at
/// `μ_max = 5`.
fn edge_masses() -> [f64; 3] {
    let tiny = 2e-5;
    [tiny, (1.0 - tiny) / 2.0, (1.0 - tiny) / 2.0]
}

#[test]
fn link_variation_reports_residual_and_kappa() {
    check_edge(&diagnose(&at_rest(edge_masses())));
    // Inside the simplex every selection reaches the Burrau masses within ε_phys.
    for r in diagnose(&burrau()) {
        assert!(
            !r.clamped && r.residual <= eps_phys::<f64>(),
            "the row of {:?} misses the Burrau start: {:e}",
            ids(&r),
            r.residual
        );
    }
}

negative_control!(
    link_variation_reports_residual_and_kappa,
    "inside the simplex the default mass link reaches the IC, so it is no edge case",
    expected = "the default mass link reaches the edge IC",
    check_edge(&diagnose(&burrau()))
);

/// The selection off the default in the mass and the momenta that reaches the two-block IC.
type Both = Select<StickBreaking, SigmoidAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;

/// An IC hard in two blocks: the edge masses, and a first momentum control at `tanh_q`'s `z = 7`, where
/// `u = tanh 7 ≈ 1 − 1.7·10⁻⁶`, so `s = (1 + u)/2` lies past `sigmoid_q`'s clamp `1 − ε_q` and inside `tanh_q`'s
/// `|u| ≤ 1 − ε_q` (`ε_q = 10⁻⁶`). It is [`Both`]'s decode of the edge triangle's controls with `z[2]` set so.
fn two_block() -> Ic<f64> {
    let mut z = encode::<Both, f64>(&at_rest(edge_masses())).z.z;
    z[2] = 7.0;
    decode::<Both, f64>(&Latent::new(z)).ic
}

/// Every selection off the default in at most one block clamps and misses `ε_phys`, and some selection reaches the IC
/// unclamped within its `κ` times `ε_phys`.
fn check_two_block(rows: &[Row]) {
    let eps = eps_phys::<f64>();
    for r in rows.iter().filter(|r| off_default(r) <= 1) {
        assert!(
            r.clamped && r.residual > eps,
            "the single-block row {:?} reaches the IC: clamped {}, residual {:e}",
            ids(r),
            r.clamped,
            r.residual
        );
    }
    assert!(
        rows.iter()
            .any(|r| !r.clamped && r.residual <= r.kappa * eps && r.kappa.is_finite()),
        "no selection reaches the IC"
    );
}

#[test]
fn link_variation_reaches_a_two_block_ic() {
    let rows = diagnose(&two_block());
    check_two_block(&rows);
    let both = rows
        .iter()
        .find(|r| r.links == Links::of::<Both>().expect("one momenta link"))
        .expect("the stick-breaking, tanh_q row");
    assert!(
        !both.clamped && both.residual <= both.kappa * eps_phys::<f64>(),
        "the stick-breaking, tanh_q selection does not reach the IC: clamped {}, residual {:e}, κ {:e}",
        both.clamped,
        both.residual,
        both.kappa
    );
}

negative_control!(
    link_variation_reaches_a_two_block_ic,
    "at the edge triangle at rest, hard in the mass block alone, a single-block row reaches the IC",
    expected = "the single-block row",
    check_two_block(&diagnose(&at_rest(edge_masses())))
);

/// Link variation reports each registry selection's own residual and conditioning.
mod every_selection {
    use std::collections::BTreeMap;

    use engine::contract::sim_config::{
        Chart, Collision, Horizon, Integrator, KernelVariant, Links, Lock, Plane, Quality,
        SimConfig, Slice, Window,
    };
    use engine::contract::view_state::{export, restore};
    use kernel::decode::{decode, Ic};
    use kernel::encode::ingest::kappa;
    use kernel::encode::{encode, SimplexClamp};
    use kernel::generated::links::{
        Alpha, Beta, Defaults, Link, Mass, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ,
        SoftmaxTanh, SoftsignAlpha, SoftsignQ, StickBreaking, TanhAlpha, TanhQ,
    };
    use validation::link_variation::{diagnose, Row};
    use validation::negative_control;
    use validation::roundtrip::{eps_phys, phys};

    /// The blocks of `Links`, in `Links::blocks`' order, and the registry slot whose codomain each takes (the momenta the
    /// first momentum control's, which the four share, R-479 E1).
    const BLOCKS: [(&str, &str); 4] = [
        ("mass", "mass"),
        ("alpha", "alpha"),
        ("beta", "beta"),
        ("momenta", "q0"),
    ];

    /// The latent controls each block sets, in `BLOCKS`' order: mass `z[6:8]`, `α` `z[0]`, `β` `z[1]`, momenta `z[2:6]`.
    const CONTROLS: [&[usize]; 4] = [&[6, 7], &[0], &[1], &[2, 3, 4, 5]];

    /// A moving scalene triangle, masses `(0.2, 0.35, 0.45)`, rotated and offset, momenta not summing to zero (`C` removes
    /// the drift): a foreign frame, inside the simplex.
    fn moving() -> Ic<f64> {
        Ic {
            m: [0.2, 0.35, 0.45],
            r: [[2.1, -0.4], [-0.7, 1.3], [0.9, -1.6]],
            p: [[0.31, -0.12], [-0.08, 0.27], [0.15, 0.05]],
        }
    }

    /// A moving triangle with one mass `10⁻⁵`, near the simplex's edge (`m₂/m₀ ≈ 5.5·10⁴`, past `e^{2μ_max} ≈ 2.2·10⁴` at
    /// `μ_max = 5`), with large momenta: the test asserts some selection clamps here.
    fn edge() -> Ic<f64> {
        let tiny = 1e-5;
        Ic {
            m: [tiny, 0.45 - tiny / 2.0, 0.55 - tiny / 2.0],
            r: [[1.3, 0.8], [-0.6, -1.1], [0.4, 0.9]],
            p: [[-1.9, 1.4], [0.7, -2.3], [1.1, 0.6]],
        }
    }

    /// The registry entries onto `slot`'s codomain, as `ledger::links` lists them.
    fn entries(slot: &str) -> Vec<&'static str> {
        let codomain = ledger::links::slots()
            .into_iter()
            .find(|s| s.name == slot)
            .unwrap_or_else(|| panic!("the registry has no slot {slot}"))
            .codomain;
        ledger::links::registered()
            .iter()
            .filter(|(_, c)| *c == codomain)
            .map(|(l, _)| l.name)
            .collect()
    }

    /// A row's link ids, per block.
    fn ids(r: &Row) -> [String; 4] {
        r.links.blocks().map(|(_, c)| c.id.clone())
    }

    /// The rows are the product of the blocks' entries, each selection exactly once, the default selection among them.
    fn check_covers(rows: &[Row]) {
        let mut want: Vec<[String; 4]> = Vec::new();
        for m in entries(BLOCKS[0].1) {
            for a in entries(BLOCKS[1].1) {
                for b in entries(BLOCKS[2].1) {
                    for q in entries(BLOCKS[3].1) {
                        want.push([m, a, b, q].map(str::to_owned));
                    }
                }
            }
        }
        // The momentum controls q1..q3 take q0's codomain, so one momenta link serves all four (R-479 E1).
        for q in ["q1", "q2", "q3"] {
            assert_eq!(
                entries(q),
                entries("q0"),
                "the momentum slots differ in codomain"
            );
        }
        let mut got: Vec<[String; 4]> = rows.iter().map(ids).collect();
        got.sort();
        let n = got.len();
        got.dedup();
        assert_eq!(n, got.len(), "a selection has two rows");
        want.sort();
        assert_eq!(
            got, want,
            "the rows are not every selection of the registry's entries"
        );
        let default: [String; 4] = BLOCKS.map(|(_, s)| {
            ledger::links::slots()
                .into_iter()
                .find(|x| x.name == s)
                .expect("a slot")
                .default
                .to_owned()
        });
        assert_eq!(
            rows.iter().filter(|r| ids(r) == default).count(),
            1,
            "the default selection is not one row"
        );
    }

    #[test]
    fn qa_link_variation_covers_every_selection() {
        let rows = diagnose(&moving());
        check_covers(&rows);
        // Two mass entries, three each for α and the momenta, and β's one, the periodic link, in today's registry
        // (dd_generation_root §3.9). Was, before TASK-M2-57 retired the three bounded β links: 2·3·3·3 = 54.
        assert_eq!(rows.len(), 2 * 3 * 3, "the product is not 18 selections");
        for r in &rows {
            assert_eq!(
                r.links.beta.id,
                PeriodicBeta::NAME,
                "a row inverts under a β link that is not the periodic one"
            );
        }
    }

    negative_control!(
        qa_link_variation_covers_every_selection,
        "a diagnosis that repeats one selection in place of another does not cover every selection",
        expected = "a selection has two rows",
        {
            let mut rows = diagnose(&moving());
            let last = rows.len() - 1;
            rows[last] = rows[0].clone();
            check_covers(&rows)
        }
    );

    /// `(z, residual, κ, clamped)`, the first three as bits.
    type Own = ([u64; 8], u64, u64, bool);

    /// `ic` inverted under `S`, from encode, decode and `κ` directly.
    fn own<S>(ic: &Ic<f64>) -> Own
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let e = encode::<S, f64>(ic);
        let r = phys(&e.canonical.ic, &decode::<S, f64>(&e.z).ic);
        (
            e.z.z.map(f64::to_bits),
            r.to_bits(),
            kappa::<S, f64>(ic).to_bits(),
            e.report.lookup_clamped(),
        )
    }

    fn by_q<M, A, B>(q: &str, ic: &Ic<f64>) -> Own
    where
        M: Link<2, 3, Codomain = Mass> + SimplexClamp,
        A: Link<1, 1, Codomain = Alpha>,
        B: Link<1, 1, Codomain = Beta>,
    {
        match q {
            "sigmoid_q" => own::<Select<M, A, B, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>>(ic),
            "tanh_q" => own::<Select<M, A, B, TanhQ, TanhQ, TanhQ, TanhQ>>(ic),
            "softsign_q" => own::<Select<M, A, B, SoftsignQ, SoftsignQ, SoftsignQ, SoftsignQ>>(ic),
            other => panic!("a momenta link {other} no registry entry gives"),
        }
    }

    fn by_b<M, A>(b: &str, q: &str, ic: &Ic<f64>) -> Own
    where
        M: Link<2, 3, Codomain = Mass> + SimplexClamp,
        A: Link<1, 1, Codomain = Alpha>,
    {
        match b {
            // The one `β` link; a retired one (`sigmoid_beta`, `tanh_beta`, `softsign_beta`) is no registry entry.
            "periodic_beta" => by_q::<M, A, PeriodicBeta>(q, ic),
            other => panic!("a β link {other} no registry entry gives"),
        }
    }

    fn by_a<M>(a: &str, b: &str, q: &str, ic: &Ic<f64>) -> Own
    where
        M: Link<2, 3, Codomain = Mass> + SimplexClamp,
    {
        match a {
            "sigmoid_alpha" => by_b::<M, SigmoidAlpha>(b, q, ic),
            "tanh_alpha" => by_b::<M, TanhAlpha>(b, q, ic),
            "softsign_alpha" => by_b::<M, SoftsignAlpha>(b, q, ic),
            other => panic!("an α link {other} no registry entry gives"),
        }
    }

    /// The selection the links `[mass, α, β, momenta]` name, `ic` inverted under it.
    fn expected(l: &[String; 4], ic: &Ic<f64>) -> Own {
        match l[0].as_str() {
            "softmax_tanh" => by_a::<SoftmaxTanh>(&l[1], &l[2], &l[3], ic),
            "stick_breaking" => by_a::<StickBreaking>(&l[1], &l[2], &l[3], ic),
            other => panic!("a mass link {other} no registry entry gives"),
        }
    }

    /// Every row reports its own selection's `z`, residual, `κ` and clamp, bit for bit; rows one block apart place the IC
    /// at different controls of that block.
    fn check_own(rows: &[Row], ic: &Ic<f64>) {
        for r in rows {
            let want = expected(&ids(r), ic);
            assert_eq!(
                (
                    r.z.map(f64::to_bits),
                    r.residual.to_bits(),
                    r.kappa.to_bits(),
                    r.clamped
                ),
                want,
                "the row of {:?} does not report its own selection's z, residual, κ and clamp",
                ids(r)
            );
        }
        for (i, a) in rows.iter().enumerate() {
            for b in &rows[i + 1..] {
                let (x, y) = (ids(a), ids(b));
                let apart: Vec<usize> = (0..4).filter(|&k| x[k] != y[k]).collect();
                if let [k] = apart[..] {
                    assert!(
                        CONTROLS[k]
                            .iter()
                            .any(|&c| a.z[c].to_bits() != b.z[c].to_bits()),
                        "{x:?} and {y:?} place the IC at the same {} controls",
                        BLOCKS[k].0
                    );
                }
            }
        }
    }

    #[test]
    fn qa_link_variation_reports_each_selections_own() {
        let ic = moving();
        let rows = diagnose(&ic);
        check_own(&rows, &ic);
        for r in &rows {
            assert!(
                !r.clamped
                    && r.residual <= eps_phys::<f64>()
                    && r.kappa.is_finite()
                    && r.kappa > 0.0,
                "the row of {:?} misses the interior IC: clamped {}, residual {:e}, κ {:e}",
                ids(r),
                r.clamped,
                r.residual,
                r.kappa
            );
        }
        let ic = edge();
        let rows = diagnose(&ic);
        check_own(&rows, &ic);
        assert!(
            rows.iter().any(|r| r.clamped),
            "no selection clamps at the edge IC, so it tests no clamp"
        );
    }

    negative_control!(
        qa_link_variation_reports_each_selections_own,
        "rows whose results are swapped between two selections do not report their own",
        expected = "does not report its own selection's",
        {
            let ic = moving();
            let mut rows = diagnose(&ic);
            let i = rows
                .iter()
                .position(|r| r.links.momenta.id == "tanh_q" && r.links.mass.id == "stick_breaking")
                .unwrap();
            let j = rows
                .iter()
                .position(|r| {
                    r.links.momenta.id == "softsign_q" && r.links.alpha.id == "tanh_alpha"
                })
                .unwrap();
            let (zi, ri, ki) = (rows[i].z, rows[i].residual, rows[i].kappa);
            rows[i].z = rows[j].z;
            rows[i].residual = rows[j].residual;
            rows[i].kappa = rows[j].kappa;
            rows[j].z = zi;
            rows[j].residual = ri;
            rows[j].kappa = ki;
            check_own(&rows, &ic)
        }
    );

    fn view(links: Links) -> SimConfig {
        SimConfig {
            chart: Chart {
                window: Window::SQUARE,
                mapping: Default::default(),
            },
            plane: Plane {
                z0: [0.0; 8],
                q1: [0.0; 8],
                q2: [0.0; 8],
            },
            slice: Slice {
                // The slice frame (R-457 E3), at its defaults: the normal and both targets z_q3.
                frame: engine::contract::sim_config::SliceFrame::along(
                    engine::contract::sim_config::Z_Q3,
                ),
            },
            lock: Lock {
                locked: false,
                z_locked: [0.0; 8],
            },
            links,
            integrator: Integrator::default(),
            kernel_variant: KernelVariant::Physics,
            horizon: Horizon { t: 100.0 },
            collision: Collision::default(),
            escape: Default::default(),
            quality: Quality {},
        }
    }

    /// Each row's links are a registry selection the record holds: the check passes, each block carries its entry's
    /// tunable parameters at their defaults (the selection the row inverted under), and the ViewState record restores them.
    fn check_provenance(rows: &[Row]) {
        for r in rows {
            r.links.check().unwrap_or_else(|e| {
                panic!(
                    "the row of {:?} records links the registry refuses: {e}",
                    ids(r)
                )
            });
            for (block, choice) in r.links.blocks() {
                let want: BTreeMap<String, f64> = ledger::links::tunables()
                    .iter()
                    .filter(|t| t.entry == choice.id)
                    .map(|t| (t.param.to_owned(), t.default))
                    .collect();
                assert!(
                    choice.params == want,
                    "the row of {:?} records {block}'s parameters {:?}, not {want:?}",
                    ids(r),
                    choice.params
                );
            }
            let record = export(&view(r.links.clone())).expect("a record");
            let back = restore(&record).expect("the row's provenance restores");
            assert!(
                back.links == r.links,
                "the row of {:?} does not travel through the record",
                ids(r)
            );
        }
    }

    #[test]
    fn qa_link_variation_provenance_and_default() {
        let defaults = Links::defaults();
        let ids_before = Defaults::LINK_IDS;
        for (s, id) in ledger::links::slots().iter().zip(ids_before) {
            assert_eq!(
                s.default, id,
                "the default selection is not the registry's slot defaults"
            );
        }
        for ((_, c), (_, s)) in defaults.blocks().into_iter().zip(BLOCKS) {
            let slot = ledger::links::slots()
                .into_iter()
                .find(|x| x.name == s)
                .expect("a slot");
            assert_eq!(
                c.id, slot.default,
                "Links::defaults() is not the slots' defaults"
            );
        }
        let ic = moving();
        let rows = diagnose(&ic);
        check_provenance(&rows);
        let again = diagnose(&ic);
        assert!(rows == again, "the diagnostic is not pure: two runs differ");
        check_provenance(&diagnose(&edge()));
        assert_eq!(
            Links::defaults(),
            defaults,
            "the diagnostic changed the default links"
        );
        assert_eq!(
            Defaults::LINK_IDS,
            ids_before,
            "the diagnostic changed the default selection"
        );
    }

    negative_control!(
        qa_link_variation_provenance_and_default,
        "a row recording a β link on its α block records links the registry refuses",
        expected = "records links the registry refuses",
        {
            // The β link is the periodic one (was `tanh_beta`, now retired and no block's link).
            let mut rows = diagnose(&moving());
            rows[5].links.alpha.id = "periodic_beta".to_owned();
            check_provenance(&rows)
        }
    );
}

/// The generated links: defaults, admissible ranges, determinants, clamps.
mod generated_links {
    use kernel::decode::{decode, decode_at, Latent};
    use kernel::encode::blocks::clamps_at;
    use kernel::encode::{encode, encode_at, SimplexClamp};
    use kernel::generated::constants::ChartConstants;
    use kernel::generated::links::{
        Defaults, Link, LinkParams, LinkReal, PeriodicBeta, Select, SigmoidAlpha, SigmoidQ,
        SoftmaxTanh, SoftsignQ, TanhQ,
    };
    use ledger::constants::EPS_PHYS;
    use ledger::links::{eval, registered, tunables, Fl, Param, Values};
    use validation::negative_control;

    /// A float type both sides evaluate at.
    trait Both: LinkReal + Fl {}
    impl Both for f32 {}
    impl Both for f64 {}

    fn of<R: Both>(v: f64) -> R {
        <R as Fl>::of(v)
    }

    fn wide<R: Both>(v: R) -> f64 {
        <R as Fl>::f64(v)
    }

    /// The register's `ε_phys·ε_R` at `R`: the encode's tolerance in canonical units (REQ-ENC-024).
    fn eps_phys<R: Fl>() -> f64 {
        EPS_PHYS.number() * R::EPS
    }

    /// splitmix64 from a fixed seed: the fuzz.
    struct Seeded(u64);

    impl Seeded {
        fn unit(&mut self) -> f64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// Saturating controls: past where every bounded link rounds to its bound at f32 and f64, and far past it.
    const SATURATING: [f64; 10] = [20.0, -20.0, 40.0, -40.0, 1e3, -1e3, 1e8, -1e8, 1e30, -1e30];

    /// `n`-control samples: 48 seeded draws on `[−span, span]ⁿ`, 0, and with `saturating` each saturating control in
    /// each slot beside drawn ones.
    fn sample(n: usize, span: f64, saturating: bool, seed: u64) -> Vec<Vec<f64>> {
        let mut g = Seeded(seed);
        let mut out: Vec<Vec<f64>> = (0..48)
            .map(|_| (0..n).map(|_| span * (2.0 * g.unit() - 1.0)).collect())
            .collect();
        out.push(vec![0.0; n]);
        if saturating {
            for s in SATURATING {
                for k in 0..n {
                    let mut z: Vec<f64> = (0..n).map(|_| span * (2.0 * g.unit() - 1.0)).collect();
                    z[k] = s;
                    out.push(z);
                }
                out.push(vec![s; n]);
            }
        }
        out
    }

    /// A tunable parameter's declared range `(lo, hi)` on `entry`.
    fn range(entry: &str) -> (f64, f64) {
        let r = tunables()
            .iter()
            .find(|t| t.entry == entry)
            .unwrap_or_else(|| panic!("no tunable row on `{entry}`"));
        (r.lo, r.hi)
    }

    /// The tunable parameter of `entry`, by name.
    fn param_of(entry: &str) -> &'static str {
        tunables().iter().find(|t| t.entry == entry).unwrap().param
    }

    /// `LinkParams` at `R` with `name` set to `v` (rounded to nearest, as R-481 G7 has the f32 uniform), the other field
    /// its default.
    fn params<R: Both>(name: &str, v: f64) -> LinkParams<R> {
        let mut p = LinkParams::<R>::DEFAULT;
        match name {
            "mu_max" => p.mu_max = of(v),
            "q_max" => p.q_max = of(v),
            other => panic!("no field `{other}`"),
        }
        p
    }

    // ── REQ-GEN-040: the defaults bitwise today's ───────────────────────────────────────────────────────────────────

    /// The registry's trees of `L`, evaluated at `R` with the chart constants by name and `active` over them.
    fn trees<R: Both>(name: &str, which: usize, x: &[R], active: &[Param]) -> Vec<R> {
        let (l, _) = registered()
            .iter()
            .find(|(l, _)| l.name == name)
            .unwrap_or_else(|| panic!("no entry `{name}`"));
        let declared = [l.clamps, l.params].concat();
        let values = Values {
            declared: &declared,
            active,
        };
        match which {
            0 => l.forward.iter().map(|t| eval(t, x, &values)).collect(),
            1 => l.inverse.iter().map(|t| eval(t, x, &values)).collect(),
            _ => vec![eval(&l.log_det, x, &values)],
        }
    }

    fn bits<R: Both>(v: &[R]) -> Vec<u64> {
        v.iter().map(|x| wide(*x).to_bits()).collect()
    }

    /// Each of `L`'s three functions at `p` against the registry's trees at `active`, over the sample with saturating
    /// controls, the inverse fed the forward's outputs and values past the bound; a mismatch's message ends "(bitwise)".
    fn check_link<const C: usize, const P: usize, L: Link<C, P>, R: Both>(
        p: &LinkParams<R>,
        active: &[Param],
    ) {
        let mut inputs: Vec<[R; P]> = Vec::new();
        for z in sample(C, 8.0, true, 0x0A41_0001) {
            let x: [R; C] = core::array::from_fn(|k| of(z[k]));
            let y = L::forward_at(x, p);
            assert_eq!(
                bits(&y),
                bits(&trees::<R>(L::NAME, 0, &x, active)),
                "`{}` forward at {z:?} (bitwise)",
                L::NAME
            );
            assert_eq!(
                bits(&[L::log_det_at(x, p)]),
                bits(&trees::<R>(L::NAME, 2, &x, active)),
                "`{}` log-det at {z:?} (bitwise)",
                L::NAME
            );
            inputs.push(y);
            inputs.push(core::array::from_fn(|k| y[k] * of(1.25)));
        }
        for y in inputs {
            assert_eq!(
                bits(&L::inverse_at(y, p)),
                bits(&trees::<R>(L::NAME, 1, &y, active)),
                "`{}` inverse at {:?} (bitwise)",
                L::NAME,
                y.iter().map(|v| wide(*v)).collect::<Vec<_>>()
            );
        }
    }

    /// Every tunable entry at `p`, against the trees at `active`.
    fn check_all<R: Both>(p: &LinkParams<R>, active: &[Param]) {
        check_link::<2, 3, SoftmaxTanh, R>(p, active);
        check_link::<1, 1, SigmoidQ, R>(p, active);
        check_link::<1, 1, TanhQ, R>(p, active);
        check_link::<1, 1, SoftsignQ, R>(p, active);
    }

    /// `LinkParams::DEFAULT` is the chart constants (R-10's 5 and 2) by bits.
    fn check_default_fields<R: Both>() {
        let d = LinkParams::<R>::DEFAULT;
        assert_eq!(
            wide(d.mu_max).to_bits(),
            wide(R::MU_MAX).to_bits(),
            "DEFAULT.mu_max"
        );
        assert_eq!(
            wide(d.q_max).to_bits(),
            wide(R::Q_MAX).to_bits(),
            "DEFAULT.q_max"
        );
        assert_eq!((wide(d.mu_max), wide(d.q_max)), (5.0, 2.0), "R-10's values");
    }

    /// `name` one ulp above its default at `R` moves some output of `L`'s forward, inverse or log-det in the sample.
    fn moves<const C: usize, const P: usize, L: Link<C, P>, R: Both>(name: &str) -> bool {
        let d = LinkParams::<R>::DEFAULT;
        let mut p = d;
        match name {
            "mu_max" => p.mu_max = next_up(d.mu_max),
            _ => p.q_max = next_up(d.q_max),
        }
        sample(C, 8.0, true, 0x0A41_0002).iter().any(|z| {
            let x: [R; C] = core::array::from_fn(|k| of(z[k]));
            let y = L::forward_at(x, &d);
            bits(&L::forward_at(x, &p)) != bits(&y)
                || bits(&[L::log_det_at(x, &p)]) != bits(&[L::log_det_at(x, &d)])
                || bits(&L::inverse_at(y, &p)) != bits(&L::inverse_at(y, &d))
        })
    }

    /// The next representable value above `v` at its own width.
    fn next_up<R: Both>(v: R) -> R {
        if R::EPS == f64::EPSILON {
            of(f64::from_bits(wide(v).to_bits() + 1))
        } else {
            of(f64::from(f32::from_bits((wide(v) as f32).to_bits() + 1)))
        }
    }

    fn check_ulp<R: Both>() {
        assert!(
            moves::<2, 3, SoftmaxTanh, R>("mu_max"),
            "mu_max one ulp off moves nothing"
        );
        assert!(
            moves::<1, 1, SigmoidQ, R>("q_max"),
            "q_max one ulp off moves nothing in sigmoid_q"
        );
        assert!(
            moves::<1, 1, TanhQ, R>("q_max"),
            "q_max one ulp off moves nothing in tanh_q"
        );
        assert!(
            moves::<1, 1, SoftsignQ, R>("q_max"),
            "q_max one ulp off moves nothing in softsign_q"
        );
    }

    /// Non-default values: each range's ends and midpoint, both parameters set, at `R`.
    fn check_non_default<R: Both>() {
        let (mlo, mhi) = range("softmax_tanh");
        let (qlo, qhi) = range("tanh_q");
        for (mu, q) in [
            (mlo, qhi),
            (mhi, qlo),
            (0.5 * (mlo + mhi), 0.5 * (qlo + qhi)),
        ] {
            let p = LinkParams::<R> {
                mu_max: of(mu),
                q_max: of(q),
            };
            let active = [
                Param {
                    name: "mu_max",
                    value: mu,
                },
                Param {
                    name: "q_max",
                    value: q,
                },
            ];
            check_all::<R>(&p, &active);
        }
    }

    #[test]
    fn qa_m241_default_bitwise() {
        check_default_fields::<f32>();
        check_default_fields::<f64>();
        check_all::<f32>(&LinkParams::DEFAULT, &[]);
        check_all::<f64>(&LinkParams::DEFAULT, &[]);
        check_non_default::<f32>();
        check_non_default::<f64>();
        check_ulp::<f32>();
        check_ulp::<f64>();
        let text = include_str!("../../kernel/src/generated/links.rs");
        for name in ["R::MU_MAX", "R::Q_MAX"] {
            assert!(
                !text.contains(name),
                "the generated links read {name} by name"
            );
        }
    }

    negative_control!(
    qa_m241_default_bitwise,
    "the links at mu_max and q_max one ulp off their defaults are not the trees at the defaults",
    expected = "(bitwise)",
    {
        let p = LinkParams::<f64> {
            mu_max: next_up(5.0f64),
            q_max: next_up(2.0f64),
        };
        check_all::<f64>(&p, &[])
    }
);

    // ── REQ-GEN-041 on the generated code: the ranges admissible ───────────────────────────────────────────────────

    /// `[lo, hi]`'s ends and 16 interior values, evenly spaced strictly inside it.
    fn range_sample(lo: f64, hi: f64) -> Vec<f64> {
        let mut v = vec![lo, hi];
        v.extend((1..=16).map(|k| lo + (hi - lo) * k as f64 / 17.0));
        v
    }

    /// The three requirements for a momentum link `L` run at `q_max = q`, its codomain judged at `q_max = judge`, at `R`;
    /// a failure's message ends "(admissible)".
    fn check_momentum_judged<L: Link<1, 1>, R: Both>(q: f64, judge: f64) -> usize
    where
        L::Codomain: kernel::encode::blocks::Ends,
    {
        let p = params::<R>("q_max", q);
        let bound = wide(params::<R>("q_max", judge).q_max);
        let mut tripped = 0;
        for z in sample(1, 8.0, true, 0x0A41_0003) {
            let x = [of::<R>(z[0])];
            let [y] = L::forward_at(x, &p);
            assert!(
                wide(y).abs() <= bound,
                "`{}` at q_max = {q}, z = {z:?}: {} leaves [−q_max, q_max] (admissible)",
                L::NAME,
                wide(y)
            );
            assert!(
                wide(L::log_det_at(x, &p)).is_finite() || z[0].abs() >= 20.0,
                "`{}` at q_max = {q}, z = {z:?}: the log-det is not finite (admissible)",
                L::NAME
            );
            if !clamps_at::<L, R>(y, &p) {
                tripped += 1;
                let [back] = L::forward_at(L::inverse_at([y], &p), &p);
                let err = (wide(back) - wide(y)).abs();
                assert!(
                err <= eps_phys::<R>(),
                "`{}` at q_max = {q}, z = {z:?}: the round trip is {err:e} off, past ε_phys (admissible)",
                L::NAME
            );
            }
        }
        tripped
    }

    /// [`check_momentum_judged`] judged at the value it runs at.
    fn check_momentum<L: Link<1, 1>, R: Both>(q: f64) -> usize
    where
        L::Codomain: kernel::encode::blocks::Ends,
    {
        check_momentum_judged::<L, R>(q, q)
    }

    /// The three requirements for the mass link at `mu_max = mu`, at `R`.
    fn check_mass<R: Both>(mu: f64) -> usize {
        let p = params::<R>("mu_max", mu);
        let mut tripped = 0;
        for z in sample(2, 8.0, true, 0x0A41_0004) {
            let x = [of::<R>(z[0]), of::<R>(z[1])];
            let m = SoftmaxTanh::forward_at(x, &p);
            let sum: f64 = m.iter().map(|v| wide(*v)).sum();
            assert!(
                m.iter().all(|v| (0.0..=1.0).contains(&wide(*v)))
                    && (sum - 1.0).abs() <= eps_phys::<R>(),
                "softmax_tanh at mu_max = {mu}, z = {z:?}: {m:?} is no simplex point (admissible)"
            );
            if <SoftmaxTanh as SimplexClamp>::clamps_at(m, &p) == 0 {
                tripped += 1;
                let back = SoftmaxTanh::forward_at(SoftmaxTanh::inverse_at(m, &p), &p);
                let err = m
                    .iter()
                    .zip(&back)
                    .map(|(a, b)| (wide(*a) - wide(*b)).abs())
                    .fold(0.0, f64::max);
                assert!(
                err <= eps_phys::<R>(),
                "softmax_tanh at mu_max = {mu}, z = {z:?}: the round trip is {err:e} off (admissible)"
            );
            }
        }
        tripped
    }

    fn check_ranges<R: Both>() {
        let (mlo, mhi) = range("softmax_tanh");
        for mu in range_sample(mlo, mhi) {
            assert!(
                check_mass::<R>(mu) > 0,
                "no unclamped mass sample at mu_max = {mu}"
            );
        }
        for (entry, f) in [
            (
                "sigmoid_q",
                check_momentum::<SigmoidQ, R> as fn(f64) -> usize,
            ),
            ("tanh_q", check_momentum::<TanhQ, R>),
            ("softsign_q", check_momentum::<SoftsignQ, R>),
        ] {
            let (lo, hi) = range(entry);
            for q in range_sample(lo, hi) {
                assert!(f(q) > 0, "no unclamped `{entry}` sample at q_max = {q}");
            }
        }
    }

    #[test]
    fn qa_m241_range_admissible_generated() {
        check_ranges::<f32>();
        check_ranges::<f64>();
    }

    negative_control!(
        qa_m241_range_admissible_generated,
        "tanh_q's forward run at q_max = 3 and judged at the default's [−2, 2] leaves its codomain",
        expected = "(admissible)",
        {
            check_momentum_judged::<TanhQ, f64>(3.0, 2.0);
        }
    );

    // ── REQ-GEN-039 (C5): the log-det at the active value ───────────────────────────────────────────────────────────

    /// The forward's central difference along control `k` at `x`, step `m·h`, `h = ε^(1/3)·max(1, |x_k|)`: the column and
    /// its rounding bound, each forward value within `ε_phys·ε·max(1, |f|)`.
    fn column<const C: usize, const P: usize, L: Link<C, P>>(
        x: [f64; C],
        k: usize,
        m: f64,
        p: &LinkParams<f64>,
    ) -> ([f64; P], f64) {
        let h = m * f64::EPSILON.cbrt() * x[k].abs().max(1.0);
        let (mut up, mut down) = (x, x);
        up[k] += h;
        down[k] -= h;
        let step = up[k] - down[k];
        let (a, b) = (L::forward_at(up, p), L::forward_at(down, p));
        let col = core::array::from_fn(|i| (a[i] - b[i]) / step);
        let scale = a.iter().chain(&b).fold(1.0f64, |s, v| s.max(v.abs()));
        (col, 2.0 * eps_phys::<f64>() * scale / step)
    }

    /// `√det(JᵀJ)` of the differenced Jacobian at step multiple `m`, and its rounding bound.
    fn volume<const C: usize, const P: usize, L: Link<C, P>>(
        x: [f64; C],
        m: f64,
        p: &LinkParams<f64>,
    ) -> (f64, f64) {
        let norm = |c: &[f64]| c.iter().map(|v| v * v).sum::<f64>().sqrt();
        if C == 1 {
            let (c, r) = column::<C, P, L>(x, 0, m, p);
            (norm(&c), r)
        } else {
            let (a, ra) = column::<C, P, L>(x, 0, m, p);
            let (b, rb) = column::<C, P, L>(x, 1, m, p);
            let dot: f64 = a.iter().zip(&b).map(|(u, v)| u * v).sum();
            let (na, nb) = (norm(&a), norm(&b));
            let gram = (na * na * nb * nb - dot * dot).max(0.0);
            // Each column's error, ra or rb in each of its P components, bounds the area's by Cauchy–Schwarz.
            let (ea, eb) = (ra * (P as f64).sqrt(), rb * (P as f64).sqrt());
            (gram.sqrt(), ea * nb + na * eb + ea * eb)
        }
    }

    /// `L`'s log-det read at `ld_p` against the forward's differenced volume at `f_p`, at `x`: whether they agree within
    /// the difference's own error, Richardson's `|V(h) − V(2h)|` (three times the `O(h²)` error of `V(h)`) plus both
    /// steps' rounding and the log-det's own, `ε_phys·ε` relative.
    fn agrees<const C: usize, const P: usize, L: Link<C, P>>(
        x: [f64; C],
        ld_p: &LinkParams<f64>,
        f_p: &LinkParams<f64>,
    ) -> (bool, f64, f64) {
        let from_ld = L::log_det_at(x, ld_p).exp();
        let (v1, r1) = volume::<C, P, L>(x, 1.0, f_p);
        let (v2, r2) = volume::<C, P, L>(x, 2.0, f_p);
        let tol = (v1 - v2).abs() + r1 + r2 + eps_phys::<f64>() * from_ld;
        (
            from_ld.is_finite() && (from_ld - v1).abs() <= tol,
            from_ld,
            v1,
        )
    }

    /// Every sample point agrees at the parameter value `v` of `name`, the log-det read at `ld_v`; returns how many
    /// disagree, and with `strict` panics on the first.
    fn logdet_fails<const C: usize, const P: usize, L: Link<C, P>>(
        name: &str,
        v: f64,
        ld_v: f64,
        strict: bool,
    ) -> usize {
        let (f_p, ld_p) = (params::<f64>(name, v), params::<f64>(name, ld_v));
        let mut bad = 0;
        for z in sample(C, 6.0, false, 0x0A41_0005) {
            let x: [f64; C] = core::array::from_fn(|k| z[k]);
            let (ok, ld, fd) = agrees::<C, P, L>(x, &ld_p, &f_p);
            if !ok {
                bad += 1;
                assert!(
                !strict,
                "`{}` at {name} = {v}, z = {z:?}: exp(log-det) {ld:e} is not the differenced volume {fd:e} (logdet)",
                L::NAME
            );
            }
        }
        bad
    }

    /// The ends and quartiles of `entry`'s range.
    fn logdet_values(entry: &str) -> Vec<f64> {
        let (lo, hi) = range(entry);
        vec![
            lo,
            hi,
            lo + 0.25 * (hi - lo),
            lo + 0.5 * (hi - lo),
            lo + 0.75 * (hi - lo),
        ]
    }

    fn check_logdet() {
        for v in logdet_values("softmax_tanh") {
            logdet_fails::<2, 3, SoftmaxTanh>("mu_max", v, v, true);
        }
        for (entry, f) in [
            (
                "sigmoid_q",
                logdet_fails::<1, 1, SigmoidQ> as fn(&str, f64, f64, bool) -> usize,
            ),
            ("tanh_q", logdet_fails::<1, 1, TanhQ>),
            ("softsign_q", logdet_fails::<1, 1, SoftsignQ>),
        ] {
            assert_eq!(param_of(entry), "q_max");
            for v in logdet_values(entry) {
                f("q_max", v, v, true);
            }
        }
    }

    #[test]
    fn qa_m241_logdet_params() {
        check_logdet();
        // C5's mutation arm: the log-det left at the default while the forward runs elsewhere disagrees.
        assert!(
            logdet_fails::<2, 3, SoftmaxTanh>("mu_max", 4.0, 5.0, false) > 0,
            "a log-det at mu_max = 5 passes against the forward at 4"
        );
        for f in [
            logdet_fails::<1, 1, SigmoidQ> as fn(&str, f64, f64, bool) -> usize,
            logdet_fails::<1, 1, TanhQ>,
            logdet_fails::<1, 1, SoftsignQ>,
        ] {
            assert!(
                f("q_max", 1.5, 2.0, false) > 0,
                "a log-det at q_max = 2 passes against the forward at 1.5"
            );
        }
    }

    negative_control!(
        qa_m241_logdet_params,
        "the log-det at the default mu_max = 5 against the forward at 4 fails the strict check",
        expected = "(logdet)",
        {
            logdet_fails::<2, 3, SoftmaxTanh>("mu_max", 4.0, 5.0, true);
        }
    );

    // ── REQ-DEC-048: the active value everywhere ────────────────────────────────────────────────────────────────────

    type TanhMomenta = Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;
    type SoftsignMomenta =
        Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, SoftsignQ, SoftsignQ, SoftsignQ, SoftsignQ>;

    /// The largest `|q|` the decode under `S` gives at `p` over the 8-control sample with saturating controls.
    fn max_q<S: kernel::generated::links::Selection, R: Both + kernel::payload::PayloadReal>(
        p: &LinkParams<R>,
    ) -> f64 {
        sample(8, 8.0, true, 0x0A41_0006)
            .iter()
            .map(|z| {
                let lat = Latent::new(core::array::from_fn(|k| of::<R>(z[k])));
                let d = decode_at::<S, R>(&lat, p);
                d.momentum
                    .q
                    .iter()
                    .fold(0.0f64, |s, v| s.max(wide(*v).abs()))
            })
            .fold(0.0, f64::max)
    }

    /// `|q| ≤ q` under every momentum link at `R`, reached to within the sample's resolution.
    fn check_decode_q<R: Both + kernel::payload::PayloadReal>(q: f64) {
        let p = params::<R>("q_max", q);
        for (name, got) in [
            ("sigmoid_q", max_q::<Defaults, R>(&p)),
            ("tanh_q", max_q::<TanhMomenta, R>(&p)),
            ("softsign_q", max_q::<SoftsignMomenta, R>(&p)),
        ] {
            assert!(
                got <= 1.5,
                "`{name}` decodes |q| = {got} past q_max = 1.5 (active)"
            );
            assert!(
                got > 1.4,
                "`{name}`'s |q| reaches only {got} under saturating controls"
            );
        }
    }

    /// `z` whose sigmoid_q control gives `q₀ = 1.8` at the default `q_max = 2`: `2(2σ(z) − 1) = 1.8`, `σ = 0.95`.
    fn z_1_8() -> Latent<f64> {
        let mut z = [0.0; 8];
        z[2] = 19.0f64.ln();
        Latent::new(z)
    }

    /// Encode at `q_max = q` of a state with a momentum of 1.8: whether layer 1's momentum clamp bits fire, and the
    /// largest `|q|` the encoded `z` decodes to at the same `q`.
    fn encode_1_8(q: f64) -> (bool, f64) {
        let p = params::<f64>("q_max", q);
        let ic = decode::<Defaults, f64>(&z_1_8()).ic;
        let e = encode_at::<Defaults, f64>(&ic, &p);
        let momentum_bits = (e.report.clamped_controls >> 2) & 0b1111;
        let back = decode_at::<Defaults, f64>(&e.z, &p);
        let got = back.momentum.q.iter().fold(0.0f64, |s, v| s.max(v.abs()));
        (momentum_bits != 0, got)
    }

    fn check_encode_q(q: f64) {
        let q0 = decode::<Defaults, f64>(&z_1_8()).momentum.q[0];
        assert!(
            (q0 - 1.8).abs() <= eps_phys::<f64>(),
            "the fixture's momentum is {q0}, not 1.8"
        );
        let (clamped, got) = encode_1_8(q);
        assert!(
            clamped,
            "encode at q_max = {q} does not report the momentum 1.8 in layer 1 (active)"
        );
        // Clamped to the active bound: within the inverse's ε_q clamp of it, `q_max·2ε_q` for σ, from below.
        let floor = q * (1.0 - 2.0 * f64::EPS_Q) - eps_phys::<f64>();
        assert!(
            got <= q && got >= floor,
            "encode at q_max = {q} takes 1.8 to {got}, not to the active bound (active)"
        );
        let (clamped, got) = encode_1_8(2.0);
        assert!(
            !clamped,
            "encode at the default q_max = 2 reports the momentum 1.8 as clamped"
        );
        assert!(
            (got - 1.8).abs() <= 1e-9,
            "encode at the default does not keep 1.8: {got}"
        );
    }

    /// `ln(m₁/m₀) = μ₁`, `μ₂ = 0`: the simplex point.
    fn masses(mu1: f64) -> [f64; 3] {
        let e = mu1.exp();
        let m0 = 1.0 / (2.0 + e);
        [m0, e * m0, m0]
    }

    fn check_mass_cap(mu: f64) {
        let p = params::<f64>("mu_max", mu);
        let cap = (1.0 - f64::EPS_MU) * mu;
        // Encode's layer 1: a ratio between the cap and mu_max is flagged, one under the cap is not.
        let above = masses(mu * (1.0 - 0.5 * f64::EPS_MU));
        let below = masses(mu * (1.0 - 2.0 * f64::EPS_MU));
        assert_ne!(
            SoftmaxTanh::clamps_at(above, &p),
            0,
            "a ratio past (1 − ε_μ)·{mu} is not flagged (active)"
        );
        assert_eq!(
            SoftmaxTanh::clamps_at(below, &p),
            0,
            "a ratio under (1 − ε_μ)·{mu} is flagged (active)"
        );
        // Clamped to the cap: a ratio of e^(mu + 1) returns as e^cap.
        let back = SoftmaxTanh::forward_at(SoftmaxTanh::inverse_at(masses(mu + 1.0), &p), &p);
        let ratio = (back[1] / back[0]).ln();
        assert!(
            (ratio - cap).abs() <= eps_phys::<f64>() * cap,
            "the mass ratio clamps to {ratio}, not (1 − ε_μ)·{mu} = {cap} (active)"
        );
        // Decode: saturating controls reach mu_max and never pass it.
        let worst = sample(2, 8.0, true, 0x0A41_0007)
            .iter()
            .map(|z| {
                let m = SoftmaxTanh::forward_at([z[0], z[1]], &p);
                (m[1] / m[0]).ln().abs().max((m[2] / m[0]).ln().abs())
            })
            .fold(0.0, f64::max);
        assert!(
            worst <= mu * (1.0 + eps_phys::<f64>()) && worst >= mu * (1.0 - eps_phys::<f64>()),
            "the decode's largest mass ratio is e^{worst}, not e^{mu} (active)"
        );
    }

    /// At the defaults, decode and encode at `LinkParams::DEFAULT` are today's bit for bit.
    fn check_defaults_unchanged() {
        for z in sample(8, 8.0, true, 0x0A41_0008) {
            let lat = Latent::new(core::array::from_fn(|k| z[k]));
            let (a, b) = (
                decode::<Defaults, f64>(&lat),
                decode_at::<Defaults, f64>(&lat, &LinkParams::DEFAULT),
            );
            assert_eq!(
                format!("{a:?}"),
                format!("{b:?}"),
                "decode at the defaults moved at {z:?}"
            );
            if a.degenerate.is_none() {
                let (ea, eb) = (
                    encode::<Defaults, f64>(&a.ic),
                    encode_at::<Defaults, f64>(&a.ic, &LinkParams::DEFAULT),
                );
                assert_eq!(
                    format!("{ea:?}"),
                    format!("{eb:?}"),
                    "encode at the defaults moved at {z:?}"
                );
            }
        }
    }

    #[test]
    fn qa_m241_active() {
        check_decode_q::<f64>(1.5);
        check_decode_q::<f32>(1.5);
        check_encode_q(1.5);
        check_mass_cap(4.0);
        check_defaults_unchanged();
    }

    negative_control!(
        qa_m241_active,
        "at the default q_max = 2 the decode passes 1.5",
        expected = "(active)",
        check_decode_q::<f64>(2.0)
    );
}
