//! `cargo xtask lint builtin` (node SDK §4, the lock): it passes on this tree; a shipped id as a literal, or a
//! `Builtin` or `BuiltIn`, in the non-test code of the render, engine or gui crates fails it, named by file and line;
//! the registry and the saved-form reader may name them; tests, comments and everyday words are not findings.
//!
//! Pass criterion, written before the run: on the seeded tree the lint's findings are exactly the seeded ones.

use std::fs;
use std::path::Path;

use validation::negative_control;
use xtask::lint_builtin::{check, Finding};

#[path = "../../crates/validation/tests/support/scratch.rs"]
mod scratch;
use scratch::Scratch;

/// The lint finds nothing under `root`.
fn check_clean(root: &Path) {
    let found = check(root).expect("lint ran");
    assert!(
        found.is_empty(),
        "a shipped id or a built-in match outside the registry and the saved-form reader: {found:?}"
    );
}

#[test]
fn lint_builtin_passes_on_the_tree() {
    check_clean(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
}

/// A scratch tree with the shipped files `files` under the fragment directory, and each `(path, source)` of `code`.
fn tree(tag: &str, code: &[(&str, &str)]) -> Scratch {
    let root = Scratch::new(tag);
    let write = |path: &str, source: &str| {
        let file = root.join(path);
        fs::create_dir_all(file.parent().expect("a parent")).expect("tree created");
        fs::write(file, source).expect("file written");
    };
    for shipped in ["combiner/multiply", "colour/outcome_state", "source/field"] {
        write(
            &format!("crates/render/shaders/wgsl/frag/{shipped}.wgsl"),
            "fn f() {}\n",
        );
    }
    for (path, source) in code {
        write(path, source);
    }
    root
}

#[test]
fn lint_builtin_a_tree_with_none_passes() {
    check_clean(&tree(
        "lint_builtin_clean",
        &[(
            "crates/gui/src/stain/x.rs",
            "fn f() -> &'static str { \"Field\" }\n",
        )],
    ));
}

negative_control!(
    lint_builtin_a_tree_with_none_passes,
    "a tree with a shipped id planted in the editor fails the clean check",
    expected = "a shipped id or a built-in match outside the registry",
    check_clean(&tree(
        "lint_builtin_control",
        &[(
            "crates/gui/src/stain/x.rs",
            "fn f() -> &'static str { \"combiner/multiply\" }\n"
        )]
    ))
);

/// Uses that are not findings: comments, the everyday word `field`, longer identifiers, and the registry's, the
/// saved-form reader's and tests' own.
const QUIET: &str = "// Occupant::Builtin(\"multiply\") combiner/multiply\nconst A: &str = \"field\";\nstruct BuiltInfo;\n";

/// The seeded violations beside what must stay quiet.
fn seeded() -> Vec<(&'static str, String)> {
    vec![
        (
            "crates/engine/src/a.rs",
            format!("{QUIET}fn f(o: Occupant) {{ match o {{ Occupant::Builtin(_) => {{}} _ => {{}} }} }}\n"),
        ),
        (
            "crates/gui/src/b.rs",
            format!("{QUIET}const N: &str = \"outcome_state\";\nconst G: &str = \"debug/generated/state\";\n"),
        ),
        ("crates/render/src/c.rs", format!("{QUIET}use x::BuiltIn;\n")),
        // What may name them.
        ("crates/render/src/registry.rs", "const Z: &str = \"multiply\";\nfn g() { BuiltIn }\n".to_owned()),
        ("crates/render/src/registry/entry.rs", "const Z: &str = \"multiply\";\n".to_owned()),
        ("crates/engine/src/contract/stain/saved.rs", "enum Form { Builtin(String) }\n".to_owned()),
        // What is not read: tests, and the code after a test module opens.
        ("crates/gui/src/tests/d.rs", "const Z: &str = \"multiply\";\n".to_owned()),
        ("crates/gui/src/tests.rs", "const Z: &str = \"multiply\";\n".to_owned()),
        (
            "crates/engine/src/e.rs",
            "fn ok() {}\n#[cfg(test)]\nmod tests {\n    const Z: &str = \"multiply\";\n}\n".to_owned(),
        ),
        // A test module in its own file is declared, and what follows it is code.
        (
            "crates/engine/src/f.rs",
            "#[cfg(test)]\nmod tests;\nconst Z: &str = \"multiply\";\n".to_owned(),
        ),
        // Other crates are not read.
        ("crates/kernel/src/g.rs", "const Z: &str = \"multiply\";\n".to_owned()),
    ]
}

/// `found` is exactly the seeded violations.
fn check_seeded(found: &[Finding]) {
    let lines: Vec<String> = found
        .iter()
        .map(|f| format!("{}:{}: {}", f.path.display(), f.line, f.what))
        .collect();
    assert_eq!(
        lines,
        [
            "crates/engine/src/a.rs:4: `Builtin`".to_owned(),
            "crates/engine/src/f.rs:3: the shipped id or name \"multiply\"".to_owned(),
            "crates/gui/src/b.rs:4: the shipped id or name \"outcome_state\"".to_owned(),
            "crates/gui/src/b.rs:5: the shipped id or name \"debug/generated/state\"".to_owned(),
            "crates/render/src/c.rs:4: `BuiltIn`".to_owned(),
        ],
        "the lint does not find exactly the seeded violations"
    );
}

fn seeded_tree(tag: &str, without: Option<&str>) -> Scratch {
    let files = seeded();
    let refs: Vec<(&str, &str)> = files
        .iter()
        .filter(|(p, _)| Some(*p) != without)
        .map(|(p, s)| (*p, s.as_str()))
        .collect();
    tree(tag, &refs)
}

#[test]
fn lint_builtin_seeded_violations_fail() {
    check_seeded(&check(&seeded_tree("lint_builtin_seeded", None)).expect("lint ran"));
}

negative_control!(
    lint_builtin_seeded_violations_fail,
    "the seeded tree with the engine's variant match removed",
    expected = "the lint does not find exactly the seeded violations",
    check_seeded(
        &check(&seeded_tree(
            "lint_builtin_seeded_control",
            Some("crates/engine/src/a.rs")
        ))
        .expect("lint ran")
    )
);

negative_control!(
    lint_builtin_passes_on_the_tree,
    "a tree with a planted `Builtin` in the editor fails the clean check",
    expected = "a shipped id or a built-in match outside the registry",
    check_clean(&tree(
        "lint_builtin_tree_control",
        &[(
            "crates/gui/src/stain/x.rs",
            "fn f(o: Occupant) { if let Occupant::Builtin(_) = o {} }\n"
        )]
    ))
);

/// A word that is both a read-side field's name and a shipped source's name, as `chazy_final` is.
const FIELD_AS_NODE: &str = "colour/chazy_final";

/// A tree with a shipped source named like a field; its code names the field by a literal and, if `id`, the source by its id.
fn field_tree(tag: &str, id: bool) -> Scratch {
    let root = tree(
        tag,
        &[(
            "crates/render/src/colour/x.rs",
            if id {
                "const F: &str = \"chazy_final\";\nconst S: &str = \"colour/chazy_final\";\n"
            } else {
                "const F: &str = \"chazy_final\";\n"
            },
        )],
    );
    let file = root.join(format!(
        "crates/render/shaders/wgsl/frag/{FIELD_AS_NODE}.wgsl"
    ));
    fs::create_dir_all(file.parent().expect("a parent")).expect("dir");
    fs::write(file, "fn f() {}\n").expect("file");
    root
}

/// A literal that is a field's name is not a shipped node's; the source's own id still is one.
fn check_field_names(fields_are_nodes: bool) {
    let run = |id| {
        let root = field_tree("lint_builtin_field", id);
        let go = || check(&root).expect("lint ran");
        if fields_are_nodes {
            #[cfg(feature = "controls")]
            return xtask::lint_builtin::probe::fields_are_nodes_in(go);
        }
        go()
    };
    assert!(
        run(false).is_empty(),
        "a field's name was taken for a shipped node's"
    );
    let found = run(true);
    assert_eq!(
        found.len(),
        1,
        "the source's id is still a finding: {found:?}"
    );
}

#[test]
fn lint_builtin_a_field_named_like_a_node_is_a_field() {
    check_field_names(false);
}

negative_control!(
    lint_builtin_a_field_named_like_a_node_is_a_field,
    "a lint that takes a field's name for a node's",
    expected = "a field's name was taken for a shipped node's",
    check_field_names(true)
);
