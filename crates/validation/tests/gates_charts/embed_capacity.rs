//! What an image holds of a view's record (`principia_dd_image_embedding.md` §7), measured and printed.
//!
//! Criteria, written before the run. The numbers are reported, never gated:
//! - tier 1 of each view gives at least one tile at 64²: PASS, else §7 says 64² no longer holds it.
//! - tiers 1 and 2 of each view, for the default stain and for `tier2_typical_stain` with its line system, give at least
//!   one tile at 64² and at 128². Where the typical one does not, tier 2 splits.
//!
//! The tests hold what the table rests on: a larger side never holds fewer tiles than a smaller one, and the typical
//! stain is off its default in every parameter.

use validation::embed_capacity::{markdown, table, tier2_typical_stain, Measured};
use validation::negative_control;

fn check_rows(rows: &[(String, Measured)]) {
    for (name, m) in rows {
        assert!(
            m.tiles.windows(2).all(|w| w[0] <= w[1]),
            "{name}: a larger image holds fewer tiles: {:?}",
            m.tiles
        );
    }
}

#[test]
fn embed_capacity_table() {
    let rows = table().expect("the views are records");
    println!("{}", markdown(&rows));
    check_rows(&rows);
}

negative_control!(
    embed_capacity_table,
    "a row whose sides are out of order must fail",
    expected = "a larger image holds fewer tiles",
    {
        let mut rows = table().expect("the views are records");
        rows[0].1.tiles.reverse();
        check_rows(&rows);
    }
);

fn check_typical(render: &engine::contract::render_state::RenderState) {
    for n in render.stain_graph.nodes() {
        for u in render.stain_graph.uniforms(n.id).expect("a node") {
            assert_ne!(
                n.params.get(&u.name),
                Some(&u.default),
                "node {}'s `{}` is at its default",
                n.id.0,
                u.name
            );
            assert!(
                n.params.contains_key(&u.name),
                "node {}'s `{}` is at its default",
                n.id.0,
                u.name
            );
        }
    }
}

#[test]
fn tier2_typical_stain_is_off_every_default() {
    check_typical(&tier2_typical_stain().expect("the fixture builds"));
}

negative_control!(
    tier2_typical_stain_is_off_every_default,
    "the preset as shipped must fail",
    expected = "is at its default",
    {
        let mut render = tier2_typical_stain().expect("the fixture builds");
        render.stain_graph = engine::contract::stain::preset::graph(
            render::presets::file::Section::Production,
            "outcome_ftle",
        )
        .expect("the preset reads");
        check_typical(&render)
    }
);
