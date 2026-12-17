//! The sim key's links at run time: [`select`] matches each block's link id to its generated link type and runs a
//! [`WithLinks`] under the monomorphised selection, so the CPU decode reads the links the key names. The GPU survey takes
//! starts the CPU decoded, so this is every backend's link choice; the link parameters reach the decode as
//! [`Links::link_params`].

use kernel::generated::links::{
    Link, PeriodicBeta, Select, Selection, SigmoidAlpha, SigmoidQ, SoftmaxTanh, SoftsignAlpha,
    SoftsignQ, StickBreaking, TanhAlpha, TanhQ,
};

use crate::contract::sim_config::Links;

/// Work generic over a link selection, run by [`select`] under the selection the key names.
pub trait WithLinks {
    /// What the work gives.
    type Out;
    /// The work under the selection `S`.
    fn with<S: Selection>(self) -> Self::Out;
}

/// A block's link id that names no link of the block: the block and the id.
fn unknown(block: &str, id: &str) -> String {
    format!("links.{block}: `{id}` is no link this build decodes")
}

/// `work` under the selection `links` names, the four momentum controls sharing the Momenta row's link; `Err` for an id
/// that names no link onto its block's codomain.
pub fn select<V: WithLinks>(links: &Links, work: V) -> Result<V::Out, String> {
    let id = links.mass.id.as_str();
    if id == <SoftmaxTanh as Link<2, 3>>::NAME {
        alpha::<V, SoftmaxTanh>(links, work)
    } else if id == <StickBreaking as Link<2, 3>>::NAME {
        alpha::<V, StickBreaking>(links, work)
    } else {
        Err(unknown("mass", id))
    }
}

fn alpha<V: WithLinks, M>(links: &Links, work: V) -> Result<V::Out, String>
where
    M: Link<2, 3, Codomain = kernel::generated::links::Mass>,
{
    let id = links.alpha.id.as_str();
    if id == <SigmoidAlpha as Link<1, 1>>::NAME {
        beta::<V, M, SigmoidAlpha>(links, work)
    } else if id == <TanhAlpha as Link<1, 1>>::NAME {
        beta::<V, M, TanhAlpha>(links, work)
    } else if id == <SoftsignAlpha as Link<1, 1>>::NAME {
        beta::<V, M, SoftsignAlpha>(links, work)
    } else {
        Err(unknown("alpha", id))
    }
}

fn beta<V: WithLinks, M, A>(links: &Links, work: V) -> Result<V::Out, String>
where
    M: Link<2, 3, Codomain = kernel::generated::links::Mass>,
    A: Link<1, 1, Codomain = kernel::generated::links::Alpha>,
{
    let id = links.beta.id.as_str();
    if id == <PeriodicBeta as Link<1, 1>>::NAME {
        momenta::<V, M, A, PeriodicBeta>(links, work)
    } else {
        Err(unknown("beta", id))
    }
}

fn momenta<V: WithLinks, M, A, B>(links: &Links, work: V) -> Result<V::Out, String>
where
    M: Link<2, 3, Codomain = kernel::generated::links::Mass>,
    A: Link<1, 1, Codomain = kernel::generated::links::Alpha>,
    B: Link<1, 1, Codomain = kernel::generated::links::Beta>,
{
    let id = links.momenta.id.as_str();
    if id == <SigmoidQ as Link<1, 1>>::NAME {
        Ok(work.with::<Select<M, A, B, SigmoidQ, SigmoidQ, SigmoidQ, SigmoidQ>>())
    } else if id == <TanhQ as Link<1, 1>>::NAME {
        Ok(work.with::<Select<M, A, B, TanhQ, TanhQ, TanhQ, TanhQ>>())
    } else if id == <SoftsignQ as Link<1, 1>>::NAME {
        Ok(work.with::<Select<M, A, B, SoftsignQ, SoftsignQ, SoftsignQ, SoftsignQ>>())
    } else {
        Err(unknown("momenta", id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::links::{entries, switched, Block};

    /// The selection's link ids.
    struct Ids;

    impl WithLinks for Ids {
        type Out = [&'static str; 7];
        fn with<S: Selection>(self) -> Self::Out {
            S::LINK_IDS
        }
    }

    /// Every combination of each block's registry entries.
    fn every() -> Vec<Links> {
        let mut out = vec![Links::defaults()];
        for block in Block::ALL {
            out = out
                .into_iter()
                .flat_map(|l| {
                    entries(block).into_iter().map(move |e| {
                        let mut l = l.clone();
                        *block.of_mut(&mut l) = switched(block.of(&l), e.id);
                        l
                    })
                })
                .collect();
        }
        out
    }

    // Pass criterion, written before the run: every combination of the Decoder window's entries resolves, and the
    // selection it runs under names, control by control, the key's ids (the momenta's for all four momentum controls).
    // Control: a resolver with one arm mapped to another link fails.
    fn check(resolve: &dyn Fn(&Links) -> Result<[&'static str; 7], String>) {
        let all = every();
        assert!(all.len() >= 18, "only {} combinations", all.len());
        for links in &all {
            let ids = resolve(links).unwrap_or_else(|e| panic!("{e}"));
            let q = links.momenta.id.as_str();
            let want = [
                links.mass.id.as_str(),
                links.alpha.id.as_str(),
                links.beta.id.as_str(),
                q,
                q,
                q,
                q,
            ];
            assert_eq!(ids, want, "the selection run is not the key's");
        }
    }

    #[test]
    fn every_link_choice_selects_its_links() {
        check(&|l| select(l, Ids));
    }

    validation::negative_control!(
        every_link_choice_selects_its_links,
        "one arm mapped to another link: tanh_alpha decoded as sigmoid_alpha",
        expected = "the selection run is not the key's",
        check(&|key| {
            let mut l = key.clone();
            if l.alpha.id == <TanhAlpha as Link<1, 1>>::NAME {
                l.alpha.id = <SigmoidAlpha as Link<1, 1>>::NAME.to_owned();
            }
            select(&l, Ids)
        })
    );
}
