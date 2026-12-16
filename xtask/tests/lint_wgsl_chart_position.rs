//! `cargo xtask lint wgsl` over Chart position: the source occupant, presented with the target chart's generated
//! projection it calls (`projection`), reads the chart and is excepted from the chart rule by name, with its reason in
//! render contract Part 4 and in the lint's list; the same chart read in a colour node fails.
//!
//! Controls: the same chart read added to a colour node, and Chart position's entry removed from the lint's list, each
//! fail the lint.

use std::path::{Path, PathBuf};

use validation::negative_control;
use xtask::lint_wgsl::{
    accessors, at_default_fields, check_occupant_after, occupancy, projection, uniform_block,
    view_context, Rule, CHART_POSITION, EXCEPTIONS, GENERATED, OCCUPANT_DIR, READ_SIDE_FILE,
};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    let path = repo().join(rel);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// A colour node that places its input on the target chart, as Chart position's source does.
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
const COLOUR_READS_CHART: &str = "// colour\n\
fn colour(ctx: Ctx, f: Field) -> vec3<f32> {\n    \
let o = chart_position_place(vec3<f32>(ctx.ic.m0, ctx.ic.m1, ctx.ic.m2), ctx.sample.r, ctx.sample.p);\n    \
return vec3<f32>(o.point, 0.0);\n}\n";

/// The findings at `rel` for `source`, presented as the lint presents a context-reading occupant, with `exceptions`
/// lifted.
fn findings(rel: &str, source: &str, exceptions: &[(&str, Rule)]) -> Vec<(Rule, String)> {
    let root = repo();
    let context = view_context(&root).unwrap_or_else(|e| panic!("{e}"));
    let context = format!(
        "{context}{}{}",
        projection(source).unwrap_or_else(|e| panic!("{e}")),
        uniform_block(source).unwrap_or_else(|e| panic!("{e}"))
    );
    let acc = accessors(&read(GENERATED), &read(READ_SIDE_FILE)).unwrap_or_else(|e| panic!("{e}"));
    let occ = occupancy(rel).unwrap_or_else(|| panic!("{rel} is no occupant"));
    check_occupant_after(&context, &at_default_fields(source), occ, &acc)
        .unwrap_or_else(|e| panic!("{rel} does not parse and validate as presented: {e}"))
        .into_iter()
        .filter(|f| {
            !exceptions
                .iter()
                .any(|&(prefix, r)| r == f.rule && rel.starts_with(prefix))
        })
        .map(|f| (f.rule, f.at(rel)))
        .collect()
}

const PLAIN_COLOUR: &str =
    "// colour\nfn colour(ctx: Ctx, f: Field) -> vec3<f32> {\n    return vec3<f32>(0.5);\n}\n";

/// The lint passes Chart position's source and the colour node `colour` under `exceptions`.
fn check_passes(colour: &str, exceptions: &[(&str, Rule)]) {
    let rel = format!("{OCCUPANT_DIR}/colour/test.wgsl");
    for (rel, source) in [
        (CHART_POSITION.to_owned(), read(CHART_POSITION)),
        (rel, colour.to_owned()),
    ] {
        let found = findings(&rel, &source, exceptions);
        assert!(found.is_empty(), "the lint fails {rel}: {found:?}");
    }
}

#[test]
fn lint_wgsl_chart_position() {
    check_passes(PLAIN_COLOUR, &EXCEPTIONS);
    // The exception lifts a real finding: without it, the source reads the chart.
    let raw = findings(CHART_POSITION, &read(CHART_POSITION), &[]);
    assert!(
        raw.iter().any(|(r, _)| *r == Rule::ChartState),
        "the lint does not see Chart position read its target chart: {raw:?}"
    );
    let contract = read("docs/contracts/principia_render_contract.md");
    let part4 = &contract[contract.find("## Part 4").expect("Part 4")..];
    let part4 = &part4[..part4.find("\n## Part 5").expect("Part 5")];
    assert!(
        part4.contains("Chart position, the state map's source, reads")
            && part4.contains("its target chart's projection")
            && part4.contains("excepted from seam 6's chart rule only"),
        "render contract Part 4 does not name Chart position's exception with its reason"
    );
}

negative_control!(
    lint_wgsl_chart_position,
    "the chart read added to a colour node, and Chart position's entry removed from the lint's list, must each fail",
    expected = "every chart-position lint control failed",
    {
        let without: Vec<(&str, Rule)> = EXCEPTIONS
            .iter()
            .copied()
            .filter(|&(p, _)| p != CHART_POSITION)
            .collect();
        type Control<'a> = (&'a str, &'a str, &'a [(&'a str, Rule)]);
        let controls: [Control; 2] = [
            ("the chart read in a colour node", COLOUR_READS_CHART, &EXCEPTIONS),
            ("Chart position's entry removed", PLAIN_COLOUR, &without),
        ];
        for (name, colour, list) in controls {
            let failed = std::panic::catch_unwind(|| check_passes(colour, list)).is_err();
            assert!(failed, "the control {name} passed the lint");
        }
        panic!("every chart-position lint control failed");
    }
);
