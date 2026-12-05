//! `RenderQuad`, the CPU-written quad record (dd_generation_root §3.7a; render contract Part 1): the generated layout
//! against the ledger table field by field, the ledger table against §3.7a's, and render contract Part 1's field list a
//! subset (REQ-PAY-090, R-256's applied note). Each test registers its negative control (R-176).

use ledger::payload;
use ledger::quad::{self, QuadField, RENDER_QUAD};
use ledger::schema::{Storage, Struct};
use validation::negative_control;

/// Render contract Part 1's `RenderQuad` field list, in its order.
const PART_1: [&str; 9] = [
    "quad_depth",
    "quad_state",
    "coherence_score",
    "outcome_impurity",
    "ensemble_spread",
    "suspect_fraction",
    "priority_score",
    "ancestor_gap",
    "cache_age",
];

/// A storage's name as §3.7a's type column and the WGSL struct write it.
fn type_name(storage: Storage) -> &'static str {
    match storage {
        Storage::U32 => "u32",
        Storage::F32 => "f32",
        _ => "not a 4-byte scalar",
    }
}

/// The `name: type` member lines of the one WGSL struct in `wgsl`.
fn members(wgsl: &str) -> Vec<(String, String)> {
    wgsl.lines()
        .skip_while(|l| !l.starts_with("struct "))
        .skip(1)
        .take_while(|l| !l.starts_with('}'))
        .filter_map(|l| {
            let (name, ty) = l.trim().trim_end_matches(',').split_once(": ")?;
            Some((name.to_owned(), ty.to_owned()))
        })
        .collect()
}

/// The generated struct `s` matches `table` field by field: the same names and types in the same order, in its WGSL
/// and in its layout, each member one 4-byte scalar at offset 4·k, 40 B in all with no padding.
fn check_generated(s: &Struct, table: &[QuadField]) {
    let want: Vec<(String, String)> = table
        .iter()
        .map(|f| (f.name.to_owned(), type_name(f.storage).to_owned()))
        .collect();
    assert_eq!(
        members(&quad::wgsl_struct(s)),
        want,
        "the generated RenderQuad differs from the ledger table"
    );
    let (offsets, size) = ledger::gen::rust::offsets(s);
    let packed: Vec<u32> = (0..table.len() as u32).map(|k| 4 * k).collect();
    assert_eq!(
        (offsets, size),
        (packed, 4 * table.len() as u32),
        "the generated RenderQuad differs from the ledger table: not packed 4-byte scalars"
    );
}

#[test]
fn renderquad_fields_generated_layout_matches_the_ledger_table() {
    check_generated(&quad::render_quad(), &RENDER_QUAD);
    assert_eq!(quad::render_quad().name, "RenderQuad");
}

negative_control!(
    renderquad_fields_generated_layout_matches_the_ledger_table,
    "a RenderQuad with cache_age and ancestor_gap swapped differs from the table",
    expected = "the generated RenderQuad differs from the ledger table",
    check_generated(
        &{
            let mut s = quad::render_quad();
            s.members.swap(7, 8);
            s
        },
        &RENDER_QUAD
    )
);

/// §3.7a's table in `doc`, the generation root's text: each row's member and type, in order.
fn section_3_7a(doc: &str) -> Vec<(String, String)> {
    doc.lines()
        .skip_while(|l| !l.starts_with("### 3.7a "))
        .skip(1)
        .take_while(|l| !l.starts_with("### "))
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let name = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            Some((name.to_owned(), (*cells.get(2)?).to_owned()))
        })
        .collect()
}

fn generation_root() -> String {
    std::fs::read_to_string(format!(
        "{}/../../docs/design/principia_dd_generation_root.md",
        crate::manifest_dir()
    ))
    .expect("read dd_generation_root")
}

/// The ledger table is §3.7a's, row by row.
fn check_transcribed(doc: &str, table: &[QuadField]) {
    let want: Vec<(String, String)> = table
        .iter()
        .map(|f| (f.name.to_owned(), type_name(f.storage).to_owned()))
        .collect();
    assert_eq!(
        section_3_7a(doc),
        want,
        "the ledger's RenderQuad table differs from dd_generation_root §3.7a"
    );
}

#[test]
fn renderquad_fields_ledger_table_is_section_3_7a() {
    check_transcribed(&generation_root(), &RENDER_QUAD);
}

negative_control!(
    renderquad_fields_ledger_table_is_section_3_7a,
    "a doc whose cache_age is f32 differs from the ledger table",
    expected = "the ledger's RenderQuad table differs from dd_generation_root §3.7a",
    check_transcribed(
        &generation_root().replace("| `cache_age` | u32 |", "| `cache_age` | f32 |"),
        &RENDER_QUAD
    )
);

/// §3.7a's `quad_state` codes in `doc`: `0 loaded · 1 pending · …` in the row's note.
fn check_states(doc: &str, states: &[&str]) {
    let row = doc
        .lines()
        .find(|l| l.starts_with("| `quad_state` |"))
        .expect("§3.7a's quad_state row");
    let listed: String = states
        .iter()
        .enumerate()
        .map(|(k, s)| format!("{k} {s}"))
        .collect::<Vec<_>>()
        .join(" · ");
    assert!(
        row.contains(&listed),
        "the quad_state codes differ from §3.7a: {listed:?} is not in {row:?}"
    );
}

#[test]
fn renderquad_fields_quad_state_codes_are_section_3_7a() {
    check_states(&generation_root(), &quad::quad_states());
}

negative_control!(
    renderquad_fields_quad_state_codes_are_section_3_7a,
    "codes with pending and loaded swapped differ from §3.7a",
    expected = "the quad_state codes differ from §3.7a",
    check_states(
        &generation_root(),
        &["pending", "loaded", "refinable", "terminal", "stale"]
    )
);

/// Each of `names` is a member of the ledger table.
fn check_subset(names: &[&str]) {
    let missing: Vec<&&str> = names
        .iter()
        .filter(|n| !RENDER_QUAD.iter().any(|f| f.name == **n))
        .collect();
    assert!(
        missing.is_empty(),
        "render contract Part 1's RenderQuad names absent from the ledger table: {missing:?}"
    );
}

#[test]
fn renderquad_fields_render_contract_part_1_is_a_subset() {
    check_subset(&PART_1);
}

negative_control!(
    renderquad_fields_render_contract_part_1_is_a_subset,
    "majority_class is no RenderQuad field (R-20), so the subset check must fail on it",
    expected = "render contract Part 1's RenderQuad names absent from the ledger table",
    check_subset(&["majority_class"])
);

/// No payload struct holds `name`, so the schema version's hash, over the payload structs, never sees it (§3.7a).
fn check_not_payload(name: &str) {
    assert!(
        payload::structs().iter().all(|s| s.name != name),
        "`{name}` is a payload struct, so the schema version hashes it"
    );
}

#[test]
fn renderquad_fields_not_in_the_payload() {
    check_not_payload(quad::render_quad().name);
}

negative_control!(
    renderquad_fields_not_in_the_payload,
    "ICDescriptor is a payload struct",
    expected = "is a payload struct, so the schema version hashes it",
    check_not_payload("ICDescriptor")
);

fn doc(path: &str) -> String {
    std::fs::read_to_string(format!("{}/../../{path}", crate::manifest_dir()))
        .unwrap_or_else(|e| panic!("read {path}: {e}"))
}

fn render_contract() -> String {
    doc("docs/contracts/principia_render_contract.md")
}

/// §3.7a's table in `text`: each row's member and type, in order.
fn table_3_7a(text: &str) -> Vec<(String, String)> {
    let start = text
        .find("### 3.7a `RenderQuad`")
        .expect("dd_generation_root has §3.7a");
    let section = &text[start..];
    let end = section.find("\n### 3.8").expect("§3.8 follows §3.7a");
    section[..end]
        .lines()
        .filter(|l| l.starts_with("| `"))
        .map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            (cells[1].trim_matches('`').to_owned(), cells[2].to_owned())
        })
        .collect()
}

/// Render contract Part 1's `RenderQuad` field list in `text`.
fn part_1_fields(text: &str) -> Vec<String> {
    let line = text
        .lines()
        .find(|l| l.starts_with("- **`RenderQuad`**"))
        .expect("render contract Part 1 lists RenderQuad");
    let list = line
        .split('`')
        .nth(3)
        .expect("Part 1's RenderQuad field list in backticks");
    list.split(',').map(|f| f.trim().to_owned()).collect()
}

fn wgsl_type(s: naga::Scalar) -> &'static str {
    match s.kind {
        naga::ScalarKind::Uint => "u32",
        naga::ScalarKind::Float => "f32",
        _ => "other",
    }
}

/// The generated `RenderQuad` WGSL, through naga's IR: each member `(name, type, offset)` and the struct's size.
fn generated_wgsl() -> (Vec<(String, String, u32)>, u32) {
    let text = quad::wgsl_struct(&quad::render_quad());
    let m = naga::front::wgsl::parse_str(&text)
        .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&text)));
    let (_, t) = m
        .types
        .iter()
        .find(|(_, t)| t.name.as_deref() == Some("RenderQuad"))
        .expect("the generated WGSL declares RenderQuad");
    let naga::TypeInner::Struct { members, span } = &t.inner else {
        panic!("RenderQuad is not a struct")
    };
    let members = members
        .iter()
        .map(|s| {
            let ty = match m.types[s.ty].inner {
                naga::TypeInner::Scalar(sc) => wgsl_type(sc),
                _ => "other",
            };
            (s.name.clone().unwrap_or_default(), ty.to_owned(), s.offset)
        })
        .collect();
    (members, *span)
}

/// The generated layout matches `table` field by field: in WGSL (naga's IR) the same names and types in the same
/// order, each a 4-byte scalar at offset 4·k, 4 B per row in all with no padding (§3.7a: "40 B, aligned to 4, with no
/// padding"); and the Rust-side struct the same names, storages and offsets.
fn check_against(table: &[(String, String)]) {
    let (wgsl, span) = generated_wgsl();
    let want: Vec<(String, String, u32)> = table
        .iter()
        .zip(0u32..)
        .map(|((n, t), k)| (n.clone(), t.clone(), 4 * k))
        .collect();
    assert_eq!(
        wgsl, want,
        "the generated WGSL RenderQuad is not §3.7a's table field by field"
    );
    assert_eq!(span, 4 * table.len() as u32, "RenderQuad is not 4 B a row");
    assert_eq!(span, 40, "RenderQuad is not §3.7a's 40 B");
    let s = quad::render_quad();
    let (at, size) = ledger::gen::rust::offsets(&s);
    let rust: Vec<(String, String, u32)> = s
        .members
        .iter()
        .zip(at)
        .map(|(m, o)| {
            let ty = match m.storage {
                Storage::U32 => "u32",
                Storage::F32 => "f32",
                _ => "other",
            };
            (m.name.to_owned(), ty.to_owned(), o)
        })
        .collect();
    assert_eq!(
        rust, want,
        "the generated Rust RenderQuad layout is not §3.7a's table field by field"
    );
    assert_eq!(size, span, "the Rust and WGSL RenderQuad sizes differ");
}

#[test]
fn renderquad_fields_generated_layout_is_section_3_7a() {
    let table = table_3_7a(&generation_root());
    assert_eq!(table.len(), 10, "§3.7a's table does not have ten rows");
    check_against(&table);
}

negative_control!(
    renderquad_fields_generated_layout_is_section_3_7a,
    "a §3.7a whose cache_age is f32 fails the field-by-field comparison",
    expected = "is not §3.7a's table field by field",
    check_against(&table_3_7a(
        &generation_root().replace("| `cache_age` | u32 |", "| `cache_age` | f32 |")
    ))
);

/// Render contract Part 1's nine `RenderQuad` fields are each a member of the generated struct.
fn check_part_1_generated(part_1: &[String]) {
    assert_eq!(
        part_1.len(),
        9,
        "render contract Part 1 does not list nine RenderQuad fields"
    );
    let (wgsl, _) = generated_wgsl();
    for f in part_1 {
        assert!(
            wgsl.iter().any(|(n, _, _)| n == f),
            "Part 1's `{f}` is not in the generated RenderQuad"
        );
    }
}

#[test]
fn renderquad_fields_part_1_is_a_subset() {
    check_part_1_generated(&part_1_fields(&render_contract()));
}

negative_control!(
    renderquad_fields_part_1_is_a_subset,
    "a Part 1 naming `majority_class` (a deleted field) for `cache_age` is not a subset",
    expected = "Part 1's `majority_class` is not in the generated RenderQuad",
    check_part_1_generated(&part_1_fields(
        &render_contract().replace("ancestor_gap, cache_age`", "ancestor_gap, majority_class`")
    ))
);
