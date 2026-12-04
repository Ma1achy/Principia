//! Which edits select a survey variant (`engine::variants`, `engine::flat_grid::plan`), on the CPU.
//!
//! **The criteria, fixed before the first run.** Starting from the Potato tier with the shadow off:
//! - a navigation edit selects the same variant and the table makes no pipeline;
//! - a tier change that binds another occupant selects another variant, and the table makes exactly one pipeline for it;
//! - the shadow switched on selects another variant, one more pipeline; switched off again, the first, none more;
//! - a change of E selects the same variant, whatever E, and makes none;
//! - E is not part of any variant's identity: E = 0 and E = 3 name the same entry.
//!
//! **Control.** A selector that puts E into the key makes a pipeline per E and fails the last two.

use std::collections::BTreeSet;

use engine::variants::{Edit, Selection, SurveyOccupant, SurveyVariant, VariantTable};
use kernel::occupant::table::{default_occupant, Tier};
use validation::negative_control;

fn start() -> Selection {
    Selection {
        occupant: SurveyOccupant::of(default_occupant(Tier::Potato)),
        ftle: false,
        copies: 0,
    }
}

/// The variants `key` names, over the edits, and the pipelines made: one per distinct key, as a table makes them.
fn run(key: impl Fn(Selection) -> (SurveyVariant, u32)) -> Vec<usize> {
    let other_tier = Tier::ALL
        .into_iter()
        .find(|&t| default_occupant(t) != default_occupant(Tier::Potato))
        .expect("a tier that binds another occupant");
    let edits = [
        Edit::Navigation,
        Edit::Tier(other_tier),
        Edit::Ftle(true),
        Edit::Ftle(false),
        Edit::Copies(3),
        Edit::Copies(0),
        Edit::Copies(15),
    ];
    let mut made = BTreeSet::new();
    made.insert(key(start()));
    let mut at = start();
    let mut counts = Vec::new();
    for e in edits {
        at = at.apply(e);
        // `Edit::Tier` sets E from the tier too; the edits after it set their own.
        made.insert(key(at));
        counts.push(made.len());
    }
    counts
}

fn check(counts: &[usize]) {
    // After: navigation, tier, ftle on, ftle off, E = 3, E = 0, E = 15.
    assert_eq!(counts[0], 1, "a navigation edit made a pipeline");
    assert_eq!(counts[1], 2, "a tier change made other than one pipeline");
    assert_eq!(counts[2], 3, "the shadow made other than one pipeline");
    assert_eq!(counts[3], 3, "the shadow switched off made a pipeline");
    assert_eq!(counts[4], 3, "a change of E made a pipeline");
    assert_eq!(counts[5], 3, "E back to 0 made a pipeline");
    assert_eq!(counts[6], 3, "a change of E made a pipeline");
}

#[test]
fn variant_selection() {
    check(&run(|s| (s.variant().expect("a compiled variant"), 0)));
}

/// The pipelines a table makes over a run of edits, each variant keyed by `key`.
fn made_by_table(key: impl Fn(Selection) -> (SurveyVariant, u32)) -> usize {
    let mut table = std::collections::BTreeMap::new();
    let mut at = start();
    for e in [
        Edit::Navigation,
        Edit::Ftle(true),
        Edit::Copies(7),
        Edit::Copies(0),
    ] {
        at = at.apply(e);
        table.entry(key(at)).or_insert(());
    }
    table.len()
}

#[test]
fn variant_selection_through_the_table() {
    let mut table = VariantTable::<u32>::default();
    let mut created = 0;
    let mut at = start();
    for e in [
        Edit::Navigation,
        Edit::Ftle(true),
        Edit::Copies(7),
        Edit::Copies(0),
    ] {
        at = at.apply(e);
        table
            .get(at.variant().expect("compiled"), |_| {
                created += 1;
                Ok::<_, ()>(created)
            })
            .expect("made");
    }
    assert_eq!(
        created, 2,
        "the table made other than one pipeline per variant"
    );
    assert_eq!(
        made_by_table(|s| (s.variant().expect("compiled"), 0)),
        2,
        "the table made other than one pipeline per variant"
    );
}

negative_control!(
    variant_selection_through_the_table,
    "a table keyed by E as well",
    expected = "the table made other than one pipeline per variant",
    assert_eq!(
        made_by_table(|s| (s.variant().expect("compiled"), s.copies)),
        2,
        "the table made other than one pipeline per variant"
    )
);

fn check_identity(a: Selection, b: Selection, key: impl Fn(Selection) -> (SurveyVariant, u32)) {
    assert_eq!(key(a), key(b), "E = 0 and E = 3 select different variants");
}

#[test]
fn variant_selection_e_is_not_identity() {
    let (a, b) = (
        Selection {
            copies: 0,
            ..start()
        },
        Selection {
            copies: 3,
            ..start()
        },
    );
    check_identity(a, b, |s| (s.variant().expect("compiled"), 0));
}

negative_control!(
    variant_selection_e_is_not_identity,
    "E in the variant's identity",
    expected = "E = 0 and E = 3 select different variants",
    {
        let (a, b) = (
            Selection {
                copies: 0,
                ..start()
            },
            Selection {
                copies: 3,
                ..start()
            },
        );
        check_identity(a, b, |s| (s.variant().expect("compiled"), s.copies));
    }
);

negative_control!(
    variant_selection,
    "a selector with E in the variant's key",
    expected = "a change of E made a pipeline",
    check(&run(|s| (s.variant().expect("compiled"), s.copies)))
);
