//! Link swap, the provenance as `SimConfig` records it (REQ-CHART-033; R-483: the provenance's links are `SimConfig`'s
//! `Links`, ids and parameter values): a swap of a block's link changes `Links` in that block and no other, each block
//! naming its selection's registry entry, and changes the canonical text every export carries. The kernel half, T2
//! through the registry inverses and the two directions swapped together, is `crates/kernel/tests/link_swap.rs`
//! (`cargo test -p kernel link_swap`); this half lives here because `kernel` takes no dependency on `engine`
//! (systems_architecture §7, R-185, R-187).

use engine::contract::canonical;
use engine::contract::sim_config::Links;
use kernel::generated::links::{
    Defaults, Link, PeriodicBeta, Select, Selection, SigmoidQ, SoftmaxTanh, SoftsignAlpha,
    StickBreaking, TanhAlpha, TanhQ,
};
use validation::negative_control;

/// The defaults with `α`'s link swapped for `tanh_alpha`.
type AlphaSwapped =
    Select<SoftmaxTanh, TanhAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;

/// Every block swapped but `β`, which takes one link (R-919 Q1 (c)).
type AllSwapped = Select<StickBreaking, SoftsignAlpha, PeriodicBeta, TanhQ, TanhQ, TanhQ, TanhQ>;

/// `S`'s links name, per block, its entries: mass, `α`, `β` and the momenta (the first momentum control's, which the
/// four share).
fn check_names<S: Selection>(links: &Links) {
    let want = [
        <S::MassLink as Link<2, 3>>::NAME,
        <S::AlphaLink as Link<1, 1>>::NAME,
        <S::BetaLink as Link<1, 1>>::NAME,
        <S::Q0Link as Link<1, 1>>::NAME,
    ];
    let got = links.blocks().map(|(_, c)| c.id.clone());
    assert_eq!(got, want, "the Links do not name the selection's entries");
}

/// The swap from `A` to `B` changes `Links` in exactly `blocks`, and its canonical text.
fn check_swap<A: Selection, B: Selection>(blocks: &[&str]) {
    let (a, b) = (
        Links::of::<A>().expect("one momenta link"),
        Links::of::<B>().expect("one momenta link"),
    );
    check_names::<A>(&a);
    check_names::<B>(&b);
    let changed: Vec<&str> = a
        .blocks()
        .into_iter()
        .zip(b.blocks())
        .filter(|((_, x), (_, y))| x != y)
        .map(|((name, _), _)| name)
        .collect();
    assert_eq!(
        changed, blocks,
        "the swap did not change the provenance in exactly its blocks"
    );
    assert_ne!(
        canonical::to_string(&a).expect("a text"),
        canonical::to_string(&b).expect("a text"),
        "the swap did not change the provenance's text"
    );
}

#[test]
fn link_swap_changes_the_links() {
    check_swap::<Defaults, AlphaSwapped>(&["alpha"]);
    check_swap::<AlphaSwapped, Defaults>(&["alpha"]);
    // `β` takes one link, `periodic_beta` (R-919 Q1 (c)), so no swap changes it. Was: every block, `β` included.
    check_swap::<Defaults, AllSwapped>(&["mass", "alpha", "momenta"]);
}

negative_control!(
    link_swap_changes_the_links,
    "a swap to the same links changes no provenance",
    expected = "the swap did not change the provenance",
    check_swap::<Defaults, Defaults>(&["alpha"])
);

/// A link swap swaps both directions and is recorded in provenance.
mod both_directions {
    use engine::contract::sim_config::Links;
    use kernel::decode::{decode, Latent};
    use kernel::encode::{encode, Encoded, SimplexClamp};
    use kernel::generated::links::{
        Defaults, Link, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ, SoftmaxTanh,
        SoftsignAlpha, SoftsignQ, StickBreaking, TanhAlpha, TanhQ,
    };
    use proptest::prelude::*;
    use validation::negative_control;
    use validation::prop::run;
    use validation::roundtrip::{eps_phys, phys};

    type WMass<M> = Select<M, SigmoidAlpha, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;
    type WAlpha<A> = Select<SoftmaxTanh, A, PeriodicBeta, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>;
    type WMom<Q> = Select<SoftmaxTanh, SigmoidAlpha, PeriodicBeta, Q, Q, Q, Q>;

    fn bits(v: [f64; 8]) -> [u64; 8] {
        v.map(f64::to_bits)
    }

    /// The registry inverses of the intermediates encode read, under `S`: `α`, `β`, the four Jacobi momenta, the masses.
    fn registry_inverses<S: Selection>(e: &Encoded<f64>) -> [f64; 8] {
        let b = &e.blocks;
        let [mu1, mu2] = <S::MassLink as Link<2, 3>>::inverse(e.canonical.ic.m);
        [
            <S::AlphaLink as Link<1, 1>>::inverse([b.alpha])[0],
            <S::BetaLink as Link<1, 1>>::inverse([b.beta])[0],
            <S::Q0Link as Link<1, 1>>::inverse([b.jacobi.p_rho[0]])[0],
            <S::Q1Link as Link<1, 1>>::inverse([b.jacobi.p_rho[1]])[0],
            <S::Q2Link as Link<1, 1>>::inverse([b.jacobi.p_lambda[0]])[0],
            <S::Q3Link as Link<1, 1>>::inverse([b.jacobi.p_lambda[1]])[0],
            mu1,
            mu2,
        ]
    }

    fn t2<S>(z: [f64; 8]) -> Result<(), TestCaseError>
    where
        S: Selection,
        S::MassLink: SimplexClamp,
    {
        let x = decode::<S, f64>(&Latent::new(z)).ic;
        let e = encode::<S, f64>(&x);
        prop_assert!(
            !e.report.lookup_clamped(),
            "clamped under {:?} at {z:?}",
            S::LINK_IDS
        );
        prop_assert_eq!(
            bits(e.z.z),
            bits(registry_inverses::<S>(&e)),
            "encode's controls are not the registry inverses under {:?}",
            S::LINK_IDS
        );
        let r = phys(&x, &decode::<S, f64>(&e.z).ic);
        prop_assert!(
            r <= eps_phys::<f64>(),
            "T2 misses under {:?}: {r:e} at {z:?}",
            S::LINK_IDS
        );
        Ok(())
    }

    #[test]
    fn qa_link_swap_t2_every_registry_link() {
        run(&prop::array::uniform8(-1.5f64..1.5), |z| {
            t2::<Defaults>(z)?;
            t2::<WMass<StickBreaking>>(z)?;
            t2::<WAlpha<TanhAlpha>>(z)?;
            t2::<WAlpha<SoftsignAlpha>>(z)?;
            t2::<WMom<TanhQ>>(z)?;
            t2::<WMom<SoftsignQ>>(z)
        });
    }

    negative_control!(
    qa_link_swap_t2_every_registry_link,
    "controls read through softsign while the selection's α link is tanh are not its registry inverses",
    expected = "encode's controls are not the registry inverses",
    {
        // On `α` since `β` has one link (was: `β`'s tanh against its softsign).
        let z = [0.3, -0.9, 0.4, -0.2, 0.6, -0.5, 0.2, 0.7];
        let x = decode::<WAlpha<TanhAlpha>, f64>(&Latent::new(z)).ic;
        let e = encode::<WAlpha<SoftsignAlpha>, f64>(&x);
        assert_eq!(
            bits(e.z.z),
            bits(registry_inverses::<WAlpha<TanhAlpha>>(&e)),
            "encode's controls are not the registry inverses"
        );
    }
);

    /// The swap from the defaults to `B`, which changes the block `block` (its latent controls `controls`).
    fn check_swap<B>(block: &str, controls: &[usize])
    where
        B: Selection,
        B::MassLink: SimplexClamp,
    {
        let (a, b) = (
            Links::of::<Defaults>().expect("links"),
            Links::of::<B>().expect("links"),
        );
        b.check().unwrap_or_else(|e| {
            panic!(
                "the provenance of {:?} is not the registry's: {e}",
                B::LINK_IDS
            )
        });
        let names = [
            <B::MassLink as Link<2, 3>>::NAME,
            <B::AlphaLink as Link<1, 1>>::NAME,
            <B::BetaLink as Link<1, 1>>::NAME,
            <B::Q0Link as Link<1, 1>>::NAME,
        ];
        let recorded = [&b.mass.id, &b.alpha.id, &b.beta.id, &b.momenta.id].map(|s| s.as_str());
        assert_eq!(
            recorded, names,
            "the provenance does not record the selection's links"
        );
        let changed: Vec<&str> = a
            .blocks()
            .into_iter()
            .zip(b.blocks())
            .filter(|((_, x), (_, y))| x != y)
            .map(|((n, _), _)| n)
            .collect();
        assert_eq!(
            changed,
            [block],
            "the swap's provenance changed {changed:?}"
        );
        let z = [0.45, -0.7, 0.9, -0.35, 0.55, -1.1, 0.25, -0.6];
        let x = decode::<B, f64>(&Latent::new(z)).ic;
        let (ea, eb) = (encode::<Defaults, f64>(&x), encode::<B, f64>(&x));
        let moved: Vec<usize> = (0..8)
            .filter(|&k| ea.z.z[k].to_bits() != eb.z.z[k].to_bits())
            .collect();
        assert_eq!(
            moved, controls,
            "the swap moved encode's controls {moved:?}"
        );
        let both = phys(&x, &decode::<B, f64>(&eb.z).ic);
        assert!(
            both <= eps_phys::<f64>(),
            "the swap of both directions misses T2: {both:e}"
        );
        let encode_only = phys(&x, &decode::<B, f64>(&ea.z).ic);
        assert!(
            encode_only > eps_phys::<f64>(),
            "a swap of the decode alone round-trips ({encode_only:e}): the directions are not tied"
        );
        let xa = decode::<Defaults, f64>(&Latent::new(z)).ic;
        let decode_only = phys(&xa, &decode::<Defaults, f64>(&encode::<B, f64>(&xa).z).ic);
        assert!(
            decode_only > eps_phys::<f64>(),
            "a swap of the encode alone round-trips ({decode_only:e}): the directions are not tied"
        );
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

    /// The swaps above are every one the registry offers: per block, `others` are its entries besides the default's, and
    /// `β`'s only entry is `beta`. No other `β` link is an entry onto any block's codomain, so none can be swapped in.
    fn check_registry_swaps(beta: &str) {
        let others = |slot: &str, default: &str| -> Vec<&str> {
            entries(slot)
                .into_iter()
                .filter(|n| *n != default)
                .collect()
        };
        assert_eq!(
            others("mass", SoftmaxTanh::NAME),
            [StickBreaking::NAME],
            "the mass swaps tested are not the registry's"
        );
        assert_eq!(
            others("alpha", SigmoidAlpha::NAME),
            [TanhAlpha::NAME, SoftsignAlpha::NAME],
            "the α swaps tested are not the registry's"
        );
        assert_eq!(
            others("q0", SigmoidQ::NAME),
            [TanhQ::NAME, SoftsignQ::NAME],
            "the momenta swaps tested are not the registry's"
        );
        assert_eq!(
            entries("beta"),
            [beta],
            "the registry's β entries are not the one periodic link"
        );
        for slot in ["mass", "alpha", "beta", "q0", "q1", "q2", "q3"] {
            for removed in ["sigmoid_beta", "tanh_beta", "softsign_beta"] {
                assert!(
                    !entries(slot).contains(&removed),
                    "the removed {removed} is an entry onto {slot}'s codomain"
                );
            }
        }
    }

    #[test]
    fn qa_link_swap_provenance_and_directions() {
        check_swap::<WMass<StickBreaking>>("mass", &[6, 7]);
        check_swap::<WAlpha<TanhAlpha>>("alpha", &[0]);
        check_swap::<WAlpha<SoftsignAlpha>>("alpha", &[0]);
        check_swap::<WMom<TanhQ>>("momenta", &[2, 3, 4, 5]);
        check_swap::<WMom<SoftsignQ>>("momenta", &[2, 3, 4, 5]);
    }

    negative_control!(
        qa_link_swap_provenance_and_directions,
        "a swap to the defaults' own links changes no provenance",
        expected = "the swap's provenance changed",
        check_swap::<WAlpha<SigmoidAlpha>>("alpha", &[0])
    );

    #[test]
    fn qa_link_swap_covers_the_registrys_swaps() {
        check_registry_swaps(PeriodicBeta::NAME);
    }

    negative_control!(
        qa_link_swap_covers_the_registrys_swaps,
        "sigmoid_beta is not the registry's β entry",
        expected = "the registry's β entries are not the one periodic link",
        check_registry_swaps("sigmoid_beta")
    );
}
