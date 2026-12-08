//! The fragment registry (gui_state_contract §3), on a temporary `frag/` tree and on the crate's own:
//! - a `.wgsl` file dropped into `frag/colour/` is listed by the rebuilt registry, in the build's table
//!   and in the scan, with no code edited; a custom registered at run time appears the same way; the compositor's
//!   fixed passes are not scanned; the crate's registry is the build's embedded scan and reads no file
//!   (e));
//! - an occupant is valid only in its slot, a colour occupant refused in the combiner slot, and every
//!   entry carries all six fields;
//! - every entry has `inputDomains`, an untransformed input recording "inherits"; resolved on a wire, its
//!   domain is the manifest `[lo, hi]` of the wired field and `(0, 1)` for an unbounded field; for a field
//!   with one finite end no domain is defined yet, and none is given.
//!
//! Each test has a registered negative control.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ledger::schema::{Bound, Range};
use render::assemble::{Declaration, Kind, Occupant, Shape, MAX_INPUTS};
use render::registry::{self, Category, Entry, RegistryError, Unruled};
use validation::negative_control;

/// A fresh scratch directory named after `case`.
fn scratch(case: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = validation::scratch_path!(format!(
        "registry_scan_{case}_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&root);
    root
}

/// Writes `files` (each a path relative to `root` and its text) under `root`.
fn write(root: &Path, files: &[(&str, &str)]) {
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        std::fs::write(&path, text).expect("the file");
    }
}

const COLOUR: &str =
    "// @uniform gain: f32 = 1.0 [0.0, 4.0]\n// @input t [2.0, 5.0]\n// @input u\n\
fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x * uniforms.gain); }\n";
const PLAIN_COLOUR: &str =
    "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }\n";
const VALUE: &str = "fn value(ctx: Ctx) -> f32 { return 0.5; }\n";
const COMBINER: &str = "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }\n";
const RECOLOUR: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }\n";

/// A render crate's tree before anything is dropped into it: one combiner, one generated view, one generated
/// reduction, and the fixed passes and the library beside `frag/`.
const TREE: [(&str, &str); 6] = [
    ("shaders/wgsl/frag/combiner/multiply.wgsl", COMBINER),
    ("frag/debug/generated/state.wgsl", PLAIN_COLOUR),
    ("frag/debug/reductions/rho_dircos.wgsl", PLAIN_COLOUR),
    ("shaders/wgsl/compositor/blur.wgsl", RECOLOUR),
    ("shaders/wgsl/lib/oklab.wgsl", RECOLOUR),
    ("shaders/wgsl/frag/colour/notes.txt", PLAIN_COLOUR),
];

/// The ids the scan gives [`TREE`].
const TREE_IDS: [&str; 3] = [
    "combiner/multiply",
    "debug/generated/state",
    "debug/reductions/rho_dircos",
];

fn ids(entries: &[Entry]) -> Vec<&str> {
    entries.iter().map(|e| e.id.as_str()).collect()
}

// ── adding a file registers it ──────────────────────────────────────────────────────────────────────

/// Drops the file `dropped` into [`TREE`] and asserts the rebuilt registry lists it as `id`, an occupant of `slot`:
/// in the files the build's scan finds, in the table the build embeds, and in the scan's entries; and that none of
/// them listed it before.
fn check_dropped(dropped: (&str, &str), id: &str, slot: Shape) {
    let root = scratch("dropped");
    write(&root, &TREE);
    let before = registry::scan(&root).expect("the scan before");
    assert_eq!(ids(&before), TREE_IDS, "the tree before the drop");
    assert!(
        !registry::shipped_table(&registry::occupant_files(&root).expect("the files before"))
            .contains(id),
        "`{id}` is in the table before it is dropped"
    );

    write(&root, &[dropped]);
    let found = registry::occupant_files(&root).expect("the files after");
    let table = registry::shipped_table(&found);
    let after = registry::scan(&root);
    let _ = std::fs::remove_dir_all(&root);
    let after = after.expect("the scan after");

    let file = found.iter().find(|f| f.id == id);
    let Some(file) = file else {
        panic!(
            "`{id}` is not listed by the build's scan: {:?}",
            found.iter().map(|f| &f.id).collect::<Vec<_>>()
        );
    };
    assert_eq!(file.rel, dropped.0, "`{id}`'s path in the crate");
    assert_eq!(file.path, root.join(dropped.0), "`{id}`'s file");
    let line = format!(
        "    ({id:?}, {:?}, include_str!({:?})),\n",
        dropped.0,
        file.path.to_string_lossy()
    );
    assert!(
        table.contains(&line),
        "the table has no line {line:?}:\n{table}"
    );
    assert!(
        table.starts_with("/// ")
            && table.contains("\npub const SHIPPED: &[(&str, &str, &str)] = &[\n"),
        "the table's declaration:\n{table}"
    );
    assert!(table.ends_with("),\n];\n"), "the table's end:\n{table}");
    assert_eq!(
        table.matches("include_str!").count(),
        TREE_IDS.len() + 1,
        "one line per file:\n{table}"
    );

    let mut expected: Vec<&str> = TREE_IDS.to_vec();
    expected.push(id);
    expected.sort_unstable();
    assert_eq!(ids(&after), expected, "the registry after the drop");
    assert_eq!(
        found.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(),
        expected,
        "the build's scan, sorted by id"
    );
    let entry = after.iter().find(|e| e.id == id).expect("listed");
    assert_eq!(entry.slot, slot, "`{id}`'s slot");
    assert_eq!(entry.source, dropped.1, "`{id}`'s source");
    assert_eq!(entry.path, root.join(dropped.0), "`{id}`'s path");
}

#[test]
fn registry_scan_lists_a_dropped_file() {
    check_dropped(
        ("shaders/wgsl/frag/colour/new.wgsl", COLOUR),
        "colour/new",
        Shape::Colour,
    );
    check_dropped(
        ("shaders/wgsl/frag/value/deep/lit.wgsl", VALUE),
        "value/deep/lit",
        Shape::Value,
    );
    check_dropped(
        ("shaders/wgsl/frag/recolour/new.wgsl", RECOLOUR),
        "recolour/new",
        Shape::Recolour,
    );
    check_dropped(
        ("frag/debug/generated/d_min.wgsl", PLAIN_COLOUR),
        "debug/generated/d_min",
        Shape::Colour,
    );
    check_dropped(
        ("frag/debug/reductions/lambda_dircos.wgsl", PLAIN_COLOUR),
        "debug/reductions/lambda_dircos",
        Shape::Colour,
    );
}

negative_control!(
    registry_scan_lists_a_dropped_file,
    "a file dropped beside frag/, among the fixed passes, is not listed",
    expected = "is not listed by the build's scan",
    check_dropped(
        ("shaders/wgsl/compositor/new.wgsl", COLOUR),
        "colour/new",
        Shape::Colour
    )
);

/// The crate's registry is the build's embedded scan: `entries`, the registry, are the entries of a scan of the
/// crate's tree now, so the table is not stale; and they are made from the table alone, the same from a crate
/// directory that does not exist, but for the path each names.
fn check_embedded(entries: &[Entry]) {
    let render = Path::new(env!("CARGO_MANIFEST_DIR"));
    let scanned = registry::scan(render).expect("the scan of the crate");
    assert!(
        scanned.len() >= 20,
        "the crate has {} entries",
        scanned.len()
    );
    assert_eq!(entries.len(), scanned.len(), "the embedded entries' count");
    for (e, s) in entries.iter().zip(&scanned) {
        assert_eq!(e, s, "`{}` is embedded as scanned", s.id);
    }
    assert_eq!(registry::SHIPPED.len(), scanned.len(), "the table's length");

    let absent = Path::new("/nonexistent/render");
    assert!(!absent.exists());
    let moved = registry::embedded(absent, registry::SHIPPED).expect("the table alone");
    assert_eq!(moved.len(), scanned.len(), "the moved entries' count");
    for ((m, s), &(_, rel, _)) in moved.iter().zip(&scanned).zip(registry::SHIPPED) {
        assert_eq!(
            m.path,
            absent.join(rel),
            "`{}`'s path names its crate",
            s.id
        );
        let mut at_home = m.clone();
        at_home.path = s.path.clone();
        assert_eq!(&at_home, s, "`{}` from the table alone", s.id);
    }
}

#[test]
fn registry_scan_is_embedded_at_build_time() {
    check_embedded(&registry::registry().expect("the crate's registry"));
}

negative_control!(
    registry_scan_is_embedded_at_build_time,
    "a registry lacking one of the crate's files is not the scan",
    expected = "the embedded entries' count",
    check_embedded(&registry::registry().expect("the crate's registry")[1..])
);

/// Registers the custom `source` as `id` at run time in the registry of [`TREE`], and asserts it appears as the same
/// file dropped into the tree does: the same entry but for its path, at its place in id order.
fn check_custom(id: &str, source: &str) {
    let root = scratch("custom");
    write(&root, &TREE);
    let mut registered = registry::scan(&root).expect("the scan");
    let got = registry::register(&mut registered, id, source);
    let file = format!("shaders/wgsl/frag/{id}.wgsl");
    write(&root, &[(file.as_str(), source)]);
    let dropped = registry::scan(&root);
    let _ = std::fs::remove_dir_all(&root);
    let dropped = dropped.expect("the scan with the file dropped");

    assert_eq!(got, Ok(None), "`{id}` was not registered as new");
    assert_eq!(ids(&registered), ids(&dropped), "the ids, in order");
    for (r, d) in registered.iter().zip(&dropped) {
        let mut at_file = r.clone();
        at_file.path = d.path.clone();
        assert_eq!(&at_file, d, "`{}` registered as dropped", d.id);
    }
    let entry = registered.iter().find(|e| e.id == id).expect("registered");
    assert_eq!(entry.path, PathBuf::from(format!("{id}.wgsl")));
}

#[test]
fn registry_scan_registers_a_runtime_custom() {
    // Before, between and after the tree's ids.
    check_custom("colour/custom", COLOUR);
    check_custom("value/custom", VALUE);
    check_custom("recolour/custom", RECOLOUR);

    // Registering at an id again replaces the entry and returns the one it replaced.
    let mut entries = Vec::new();
    assert_eq!(
        registry::register(&mut entries, "colour/custom", PLAIN_COLOUR),
        Ok(None)
    );
    let first = entries[0].clone();
    assert_eq!(
        registry::register(&mut entries, "colour/custom", COLOUR),
        Ok(Some(first))
    );
    assert_eq!(ids(&entries), ["colour/custom"]);
    assert_eq!(entries[0].source, COLOUR);

    // A custom is refused as a scanned file is, and a refusal registers nothing.
    let before = entries.clone();
    assert_eq!(
        registry::register(&mut entries, "custom", COLOUR),
        Err(RegistryError::NoSlot(PathBuf::from("custom.wgsl")))
    );
    assert!(matches!(
        registry::register(
            &mut entries,
            "colour/bad",
            "// @unifrom x: f32 = 1.0\nfn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.0); }\n"
        ),
        Err(RegistryError::Occupant(path, _)) if path == Path::new("colour/bad.wgsl")
    ));
    // A file that defines no slot function, or two, is no occupant.
    for text in [
        "// @uniform x: f32 = 1.0\n",
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(0.0); }\nfn value(ctx: Ctx) -> f32 { return 0.0; }\n",
    ] {
        assert_eq!(
            registry::register(&mut entries, "colour/none", text),
            Err(RegistryError::NoSlot(PathBuf::from("colour/none.wgsl")))
        );
    }
    assert_eq!(entries, before);
}

negative_control!(
    registry_scan_registers_a_runtime_custom,
    "a custom registered under another directory is not the file dropped",
    expected = "the ids, in order",
    {
        let root = scratch("custom_control");
        write(&root, &TREE);
        let mut registered = registry::scan(&root).expect("the scan");
        registry::register(&mut registered, "value/custom", COLOUR).expect("registers");
        write(&root, &[("shaders/wgsl/frag/colour/custom.wgsl", COLOUR)]);
        let dropped = registry::scan(&root).expect("the scan");
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(ids(&registered), ids(&dropped), "the ids, in order");
    }
);

/// The `.wgsl` files under `dir`, recursively, as paths.
fn wgsl_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for item in std::fs::read_dir(dir).expect("the directory") {
        let path = item.expect("an item").path();
        if path.is_dir() {
            wgsl_under(&path, out);
        } else if path.extension().is_some_and(|x| x == "wgsl") {
            out.push(path);
        }
    }
}

/// None of `entries` is a file of the crate's `outside` directory, which holds `.wgsl` files.
fn check_not_scanned(entries: &[Entry], outside: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(outside);
    let mut files = Vec::new();
    wgsl_under(&dir, &mut files);
    assert!(!files.is_empty(), "`{outside}` holds no .wgsl file");
    for e in entries {
        assert!(
            !e.path.starts_with(&dir),
            "`{}`, a file of `{outside}`, is scanned",
            e.id
        );
    }
    for file in files {
        let text = std::fs::read_to_string(&file).expect("the file");
        assert!(
            registry::SHIPPED
                .iter()
                .all(|&(_, _, source)| source != text),
            "{} is embedded",
            file.display()
        );
    }
}

#[test]
fn registry_scan_leaves_the_compositor_out() {
    // The temporary tree: the fixed passes, the library and a file that is not WGSL are no entries.
    let root = scratch("compositor");
    write(&root, &TREE);
    let scanned = registry::scan(&root);
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(ids(&scanned.expect("the scan")), TREE_IDS);
    // The crate: its fixed passes are in no entry and in no line of the embedded table.
    let entries = registry::registry().expect("the crate's registry");
    check_not_scanned(&entries, "shaders/wgsl/compositor");
    check_not_scanned(&entries, "shaders/wgsl/lib");
    assert!(entries.iter().all(|e| !e.id.starts_with("compositor")));
}

negative_control!(
    registry_scan_leaves_the_compositor_out,
    "the occupants' own directory is scanned",
    expected = "is scanned",
    check_not_scanned(
        &registry::registry().expect("the crate's registry"),
        "shaders/wgsl/frag"
    )
);

// ── six fields, and an occupant valid only in its slot ──────────────────────────────────────────────

const KINDS: [Kind; 7] = [
    Kind::Source,
    Kind::Map,
    Kind::Combiner,
    Kind::Constant,
    Kind::Math,
    Kind::Reroute,
    Kind::Out,
];

/// Each of `entries` gives its occupant, its WGSL, in the node kind `own(entry)` and is refused in every other, the
/// refusal naming the entry, its slot and the kind asked.
fn check_slots(entries: &[Entry], own: impl Fn(&Entry) -> Kind) {
    for e in entries {
        for kind in KINDS {
            let got = e.occupant(kind);
            if kind == own(e) {
                assert_eq!(
                    got,
                    Ok(Occupant::Custom(e.source.clone())),
                    "`{}` in its own slot, {}",
                    e.id,
                    kind.name()
                );
            } else {
                assert_eq!(
                    got,
                    Err(RegistryError::WrongSlot(e.id.clone(), e.slot, kind)),
                    "`{}` was not refused in the {} slot",
                    e.id,
                    kind.name()
                );
            }
        }
    }
}

/// One occupant of each slot directory.
fn one_of_each() -> Vec<Entry> {
    let mut entries = Vec::new();
    for (id, source) in [
        ("colour/c", COLOUR),
        ("value/b", VALUE),
        ("combiner/k", COMBINER),
        ("recolour/p", RECOLOUR),
        ("debug/b", VALUE),
    ] {
        registry::register(&mut entries, id, source).expect("registers");
    }
    entries
}

#[test]
fn registry_slots_refuse_another_slot() {
    let entries = one_of_each();
    let slots: Vec<Shape> = entries.iter().map(|e| e.slot).collect();
    assert_eq!(
        slots,
        [
            Shape::Colour,
            Shape::Combine,
            Shape::Value,
            Shape::Recolour,
            Shape::Value
        ],
        "each file's slot function"
    );
    check_slots(&entries, |e| e.slot.kind());
    check_slots(&registry::registry().expect("the crate's registry"), |e| {
        e.slot.kind()
    });

    // A colour occupant in a combiner.
    let colour = entries
        .iter()
        .find(|e| e.id == "colour/c")
        .expect("the colour");
    let refused = colour.occupant(Kind::Combiner).expect_err("refused");
    assert_eq!(
        refused,
        RegistryError::WrongSlot("colour/c".into(), Shape::Colour, Kind::Combiner)
    );
    assert_eq!(
        refused.to_string(),
        "`colour/c` is a map occupant, valid only in its slot: the combiner slot does not take it"
    );
}

negative_control!(
    registry_slots_refuse_another_slot,
    "a colour occupant is not taken by a map node",
    expected = "was not refused in the map slot",
    check_slots(&one_of_each(), |e| match e.slot {
        Shape::Colour => Kind::Combiner,
        slot => slot.kind(),
    })
);

/// Every one of `entries` carries all six fields: an id, unique, that names its directory; one of the slot functions; its
/// source, defining its slot's function; its category, debug under a `debug/` directory and slot elsewhere; and the
/// `uniformSchema` and `inputDomains` its source declares.
fn check_six_fields(entries: &[Entry]) {
    assert!(!entries.is_empty(), "no entries");
    let mut seen = std::collections::BTreeSet::new();
    for e in entries {
        assert!(seen.insert(&e.id), "`{}` is registered twice", e.id);
        let (dirs, name) = e.id.rsplit_once('/').expect("an id names its directory");
        assert!(!name.is_empty(), "`{}` has no name", e.id);
        let debug = dirs.split('/').any(|d| d == "debug");
        assert_eq!(
            e.category,
            if debug {
                Category::Debug
            } else {
                Category::Slot
            },
            "`{}`'s category",
            e.id
        );
        let by_directory: Option<&[Shape]> = match dirs.split('/').next() {
            Some("source") => Some(&[Shape::Source]),
            Some("colour") => Some(&[Shape::Colour]),
            Some("value") => Some(&[Shape::Value]),
            Some("recolour") => Some(&[Shape::Recolour, Shape::Measure]),
            Some("combiner") => Some(&[Shape::Combine]),
            Some("constant") => Some(&[Shape::Number, Shape::Swatch]),
            Some("math") => Some(&[Shape::Math, Shape::Compose]),
            _ => None,
        };
        assert!(
            debug || by_directory.is_some_and(|shapes| shapes.contains(&e.slot)),
            "`{}`'s slot is not its directory's",
            e.id
        );
        assert!(Shape::ALL.contains(&e.slot), "`{}`'s slot is no slot", e.id);
        assert!(
            registry::slot_functions(&e.source).is_ok_and(|f| f.contains(&e.slot)),
            "`{}`'s source does not define its slot's function",
            e.id
        );
        let declared = Declaration::parse(&e.source).expect("the declarations");
        assert_eq!(
            e.uniform_schema, declared.uniforms,
            "`{}`'s uniformSchema",
            e.id
        );
        if !declared.inputs.is_empty() {
            assert_eq!(
                e.input_domains, declared.inputs,
                "`{}`'s inputDomains",
                e.id
            );
        }
        assert!(!e.path.as_os_str().is_empty(), "`{}` has no path", e.id);
    }
}

#[test]
fn registry_slots_every_entry_has_six_fields() {
    let entries = registry::registry().expect("the crate's registry");
    check_six_fields(&entries);
    // No measure is shipped.
    for slot in Shape::ALL.into_iter().filter(|s| *s != Shape::Measure) {
        assert!(
            entries.iter().any(|e| e.slot == slot),
            "the crate has no `{}` occupant",
            slot.function()
        );
    }
    assert!(entries.iter().any(|e| e.category == Category::Debug));
    assert!(entries.iter().any(|e| e.category == Category::Slot));
    assert!(entries.iter().any(|e| !e.uniform_schema.is_empty()));
    check_six_fields(&one_of_each());
}

negative_control!(
    registry_slots_every_entry_has_six_fields,
    "an entry whose source is gone does not carry its fields",
    expected = "source does not define its slot's function",
    {
        let mut entries = one_of_each();
        entries[0].source.clear();
        check_six_fields(&entries)
    }
);

// ── inputDomains ────────────────────────────────────────────────────────────────────────────────────

/// Every one of `entries` has its `inputDomains`: a source, a combiner and a constant none, a map one to [`MAX_INPUTS`]
/// inputs, a maths node up to [`MAX_INPUTS`]; each input named, its domain the bracket its `// @input` line declares and,
/// with no bracket, "inherits".
fn check_input_domains(entries: &[Entry]) {
    for e in entries {
        let n = e.input_domains.len();
        let counted = match e.slot.kind() {
            Kind::Map => (1..=MAX_INPUTS).contains(&n),
            Kind::Source | Kind::Combiner | Kind::Constant => n == 0,
            Kind::Math => n <= MAX_INPUTS,
            Kind::Reroute | Kind::Out => false,
        };
        assert!(
            counted,
            "`{}`, a `{}`, has {n} inputs",
            e.id,
            e.slot.function()
        );
        let lines: Vec<&str> = e
            .source
            .lines()
            .filter_map(|l| l.trim_start().strip_prefix("// @input"))
            .collect();
        if lines.is_empty() {
            assert!(
                e.input_domains
                    .iter()
                    .all(|i| i.name == "field" && i.domain.is_none()),
                "`{}` declares no input, and its default one does not inherit: {:?}",
                e.id,
                e.input_domains
            );
            continue;
        }
        assert_eq!(lines.len(), n, "`{}`'s inputs", e.id);
        for (line, input) in lines.iter().zip(&e.input_domains) {
            assert!(!input.name.is_empty(), "`{}` has an unnamed input", e.id);
            assert_eq!(
                input.domain.is_some(),
                line.contains('['),
                "`{}`'s input `{}` records {:?}, declared `{line}`",
                e.id,
                input.name,
                input.domain
            );
        }
    }
}

#[test]
fn registry_input_domains_inherit_by_default() {
    let entries = registry::registry().expect("the crate's registry");
    check_input_domains(&entries);
    assert!(
        entries
            .iter()
            .any(|e| e.input_domains.iter().any(|i| i.domain.is_none())),
        "no entry of the crate inherits"
    );
    let ours = one_of_each();
    check_input_domains(&ours);
    let colour = ours
        .iter()
        .find(|e| e.id == "colour/c")
        .expect("the colour");
    let domains: Vec<(&str, Option<(f64, f64)>)> = colour
        .input_domains
        .iter()
        .map(|i| (i.name.as_str(), i.domain))
        .collect();
    assert_eq!(domains, [("t", Some((2.0, 5.0))), ("u", None)]);
}

negative_control!(
    registry_input_domains_inherit_by_default,
    "an entry whose inputDomains are gone does not carry them",
    expected = "has 0 inputs",
    {
        let mut entries = one_of_each();
        entries[0].input_domains.clear();
        check_input_domains(&entries)
    }
);

/// The manifest `[lo, hi]` of `range`, read off its bounds: both ends where each is a finite number, else none.
fn manifest(range: Range) -> Option<(f64, f64)> {
    let end = |b: Bound| match b {
        Bound::Closed(v) | Bound::Open(v) => Some(v).filter(|v| v.is_finite()),
        Bound::Unbounded => None,
    };
    end(range.lo).zip(end(range.hi))
}

/// How `node`'s input `input` resolves on a wire to a field of manifest range `range`.
type Resolved = Result<(f64, f64), Unruled>;

/// The entry `node`, wired to each of the manifest's fields in turn, `resolved(node, input, range)` its domain there:
/// its untransformed input `inherits` has the field's manifest `[lo, hi]`, `(0, 1)` where the field is unbounded, and
/// no domain, [`Unruled`] naming the range, where the field has one finite end; its input `declares` keeps
/// the domain `own` whatever is wired. [`Entry::domain`] gives the same, `None` for no domain. The manifest has fields
/// of each kind.
fn check_wired(
    node: &Entry,
    (inherits, declares, own): (usize, usize, (f64, f64)),
    resolved: impl Fn(&Entry, usize, Range) -> Resolved,
) {
    assert_eq!(
        node.input_domains[inherits].domain, None,
        "records inherits"
    );
    assert_eq!(node.input_domains[declares].domain, Some(own));
    let fields = ledger::gen::validate(&ledger::layout()).expect("the ledger validates");
    let (mut bounded, mut unbounded, mut half) = (0, 0, 0);
    for field in &fields {
        let expected = match manifest(field.range) {
            Some(range) => {
                bounded += 1;
                Ok(range)
            }
            None if field.range == Range::UNBOUNDED => {
                unbounded += 1;
                Ok((0.0, 1.0))
            }
            None => {
                half += 1;
                Err(Unruled(field.range))
            }
        };
        assert_eq!(
            resolved(node, inherits, field.range),
            expected,
            "an untransformed input wired to `{}`, whose manifest range is {}",
            field.name,
            field.range
        );
        assert_eq!(
            node.domain(inherits, field.range),
            expected.ok(),
            "`Entry::domain` of an untransformed input wired to `{}`",
            field.name
        );
        assert_eq!(
            resolved(node, declares, field.range),
            Ok(own),
            "a declared domain, wired to `{}`",
            field.name
        );
    }
    assert!(
        bounded > 0 && unbounded > 0 && half > 0,
        "the manifest's fields: {bounded} bounded, {unbounded} unbounded, {half} with one end"
    );
}

/// `node`'s input `input` on a wire to `range`, as the registry resolves it.
fn on_wire(node: &Entry, input: usize, range: Range) -> Resolved {
    registry::resolve(node.input_domains[input].domain, range)
}

fn our_colour() -> Entry {
    one_of_each()
        .into_iter()
        .find(|e| e.id == "colour/c")
        .expect("the colour")
}

#[test]
fn registry_input_domains_resolve_per_wire() {
    let colour = our_colour();
    check_wired(&colour, (1, 0, (2.0, 5.0)), on_wire);
    assert_eq!(colour.domain(2, Range::int(0, 9)), None, "no third input");

    // The two ruled kinds of range, each kind of bound.
    let range = |lo, hi| Range { lo, hi };
    for (wired, expected) in [
        (Range::int(0, 65535), (0.0, 65535.0)),
        (range(Bound::Closed(-1.5), Bound::Open(4.0)), (-1.5, 4.0)),
        (range(Bound::Open(0.0), Bound::Closed(2.0)), (0.0, 2.0)),
        (Range::UNBOUNDED, (0.0, 1.0)),
    ] {
        assert_eq!(
            registry::resolve(None, wired),
            Ok(expected),
            "inherited from {wired}"
        );
        assert_eq!(
            colour.domain(1, wired),
            Some(expected),
            "input `u` on {wired}"
        );
        assert_eq!(
            registry::resolve(Some((8.0, 9.0)), wired),
            Ok((8.0, 9.0)),
            "declared, on {wired}"
        );
    }
    assert_eq!(registry::UNIT_DOMAIN, (0.0, 1.0));

    // A generated view of the crate, untransformed: its one input inherits whatever field is wired.
    let entries = registry::registry().expect("the crate's registry");
    let view = entries
        .iter()
        .find(|e| e.id == "debug/generated/state")
        .expect("the state view");
    assert_eq!(view.domain(0, Range::int(0, 7)), Some((0.0, 7.0)));
    assert_eq!(view.domain(0, Range::UNBOUNDED), Some((0.0, 1.0)));
}

negative_control!(
    registry_input_domains_resolve_per_wire,
    "an input that resolves to the unit interval on every wire does not inherit its field's range",
    expected = "an untransformed input wired to",
    check_wired(&our_colour(), (1, 0, (2.0, 5.0)), |node, input, _| on_wire(
        node,
        input,
        Range::UNBOUNDED
    ))
);

/// Each range with exactly one finite end, an end at `±∞` counted as none: `resolved(range)`, an untransformed
/// input's domain on a wire to it, is no domain, [`Unruled`] naming the range (nothing is chosen, so
/// neither `(0, 1)` nor the finite end stands in).
fn check_one_finite_end(resolved: impl Fn(Range) -> Resolved) {
    let range = |lo, hi| Range { lo, hi };
    let none = Bound::Unbounded;
    for wired in [
        range(Bound::Closed(3.0), none),
        range(Bound::Open(0.0), none),
        range(none, Bound::Closed(-3.0)),
        range(none, Bound::Open(0.0)),
        range(Bound::Closed(3.0), Bound::Closed(f64::INFINITY)),
        range(Bound::Open(f64::NEG_INFINITY), Bound::Closed(7.0)),
    ] {
        assert_eq!(
            resolved(wired),
            Err(Unruled(wired)),
            "a range with one finite end, {wired}, was given a domain"
        );
    }
}

#[test]
fn registry_input_domains_one_finite_end_is_unruled() {
    let colour = our_colour();
    check_one_finite_end(|wired| registry::resolve(None, wired));
    check_one_finite_end(|wired| on_wire(&colour, 1, wired));
    // `Entry::domain` gives no domain there, and the node's declared input keeps its own.
    let k0 = Range {
        lo: Bound::Closed(0.0),
        hi: Bound::Unbounded,
    };
    assert_eq!(colour.domain(1, k0), None);
    assert_eq!(colour.domain(0, k0), Some((2.0, 5.0)));
    assert_eq!(registry::resolve(Some((2.0, 5.0)), k0), Ok((2.0, 5.0)));
    // The refusal names the range and the queue entry.
    let text = Unruled(k0).to_string();
    assert!(text.contains(&k0.to_string()), "{text}");
    assert!(text.ends_with("(RQ-786)"), "{text}");
}

negative_control!(
    registry_input_domains_one_finite_end_is_unruled,
    "a range with one finite end silently given the unit interval is a chosen default",
    expected = "was given a domain",
    check_one_finite_end(|_| Ok(registry::UNIT_DOMAIN))
);

mod registry_scan_findings {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use ledger::schema::{Bound, Range};
    use render::assemble::{Kind, Shape};
    use render::registry::{self, Category, Entry};
    use validation::negative_control;

    // ── Fixtures ─────────────────────────────────────────────────────────────────────────────────────────────────────

    const COLOUR: &str =
        "// @uniform gain: f32 = 1.0 [0.0, 4.0]\n// @input a [2.0, 5.0]\n// @input b\n\
    fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x * uniforms.gain); }\n";
    const PLAIN_COLOUR: &str =
        "fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(ctx.inputs[0].x); }\n";
    const VALUE: &str = "fn value(ctx: Ctx) -> f32 { return 0.5; }\n";
    const COMBINER: &str = "fn combine(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }\n";
    const RECOLOUR: &str = "fn recolour(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb; }\n";

    /// The scanned root and the compositor's, relative to a render crate (gui_state_contract §3's tree).
    const FRAG: &str = "shaders/wgsl/frag";
    const COMPOSITOR: &str = "shaders/wgsl/compositor";

    /// A tree before anything is added: one combiner, and a fixed pass and a library file beside `frag/`.
    const BASE: [(&str, &str); 3] = [
        ("shaders/wgsl/frag/combiner/base.wgsl", COMBINER),
        ("shaders/wgsl/compositor/blur.wgsl", RECOLOUR),
        ("shaders/wgsl/lib/oklab.wgsl", RECOLOUR),
    ];

    /// One occupant in each of five scanned directories: its file under `frag/`, its text, and the slot function and
    /// the category it gives it (the debug one a colour occupant, tagged debug).
    const FIVE: [(&str, &str, Shape, Category); 5] = [
        ("colour/qa_c", COLOUR, Shape::Colour, Category::Slot),
        ("value/qa_b", VALUE, Shape::Value, Category::Slot),
        ("combiner/qa_m", COMBINER, Shape::Combine, Category::Slot),
        ("recolour/qa_p", RECOLOUR, Shape::Recolour, Category::Slot),
        ("debug/qa_d", PLAIN_COLOUR, Shape::Colour, Category::Debug),
    ];

    const KINDS: [Kind; 7] = [
        Kind::Source,
        Kind::Map,
        Kind::Combiner,
        Kind::Constant,
        Kind::Math,
        Kind::Reroute,
        Kind::Out,
    ];

    fn scratch(case: &str) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = validation::scratch_path!(format!(
            "qa_m7_13_{case}_{}_{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn write(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("the directory");
        std::fs::write(&path, text).expect("the file");
    }

    fn base(case: &str) -> PathBuf {
        let root = scratch(case);
        for (rel, text) in BASE {
            write(&root, rel, text);
        }
        root
    }

    /// The scan of a tree holding [`BASE`] and [`FIVE`].
    fn five() -> Vec<Entry> {
        let root = base("five");
        for (id, text, _, _) in FIVE {
            write(&root, &format!("{FRAG}/{id}.wgsl"), text);
        }
        let scanned = registry::scan(&root);
        let _ = std::fs::remove_dir_all(&root);
        scanned.expect("the scan of one occupant per directory")
    }

    fn ids(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(|e| e.id.clone()).collect()
    }

    /// Every `.wgsl` file under `dir`, by this file's own walk.
    fn wgsl_under(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(items) = std::fs::read_dir(dir) else {
            return;
        };
        for item in items {
            let path = item.expect("a directory item").path();
            if path.is_dir() {
                wgsl_under(&path, out);
            } else if path.extension().is_some_and(|x| x == "wgsl") {
                out.push(path);
            }
        }
    }

    fn render_crate() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    /// The declarations a file's text makes, read here: the names of its `// @uniform` lines, and each `// @input` line's
    /// name with its bracketed domain, if it has one.
    #[allow(clippy::type_complexity)] // the two lists a declaration is, read once
    fn declared(source: &str) -> (Vec<String>, Vec<(String, Option<(f64, f64)>)>) {
        let (mut uniforms, mut inputs) = (Vec::new(), Vec::new());
        for line in source.lines() {
            let Some(rest) = line.trim_start().strip_prefix("// @") else {
                continue;
            };
            if let Some(u) = rest.strip_prefix("uniform ") {
                let name = u.split(':').next().expect("a name").trim();
                uniforms.push(name.to_owned());
            } else if let Some(i) = rest.strip_prefix("input ") {
                let (name, domain) = match i.split_once('[') {
                    None => (i.trim(), None),
                    Some((name, bracket)) => {
                        let inner = bracket.trim().trim_end_matches(']');
                        let (lo, hi) = inner.split_once(',').expect("two ends");
                        let end = |s: &str| s.trim().parse::<f64>().expect("a number");
                        (name.trim(), Some((end(lo), end(hi))))
                    }
                };
                inputs.push((name.to_owned(), domain));
            }
        }
        (uniforms, inputs)
    }

    /// The inputs an entry of `slot` whose text is `source` has (gui_state_contract §3): the ones it declares, and for a
    /// map that declares none, the one input `field`, its domain inherited.
    fn expected_inputs(slot: Shape, source: &str) -> Vec<(String, Option<(f64, f64)>)> {
        let (_, mut inputs) = declared(source);
        if inputs.is_empty() && slot.kind() == Kind::Map {
            inputs.push(("field".to_owned(), None));
        }
        inputs
    }

    fn inputs_of(entry: &Entry) -> Vec<(String, Option<(f64, f64)>)> {
        entry
            .input_domains
            .iter()
            .map(|i| (i.name.clone(), i.domain))
            .collect()
    }

    // ── adding a file registers it ──────────────────────────────────────────────────────────────────────

    /// Adds the file `rel` to [`BASE`] and asserts the scan lists it as `id`, an occupant of `slot` tagged `category`,
    /// that it was not listed before, and that nothing else joined or left.
    fn check_added(rel: &str, text: &str, id: &str, slot: Shape, category: Category) {
        let root = base("added");
        let before = registry::scan(&root);
        write(&root, rel, text);
        let after = registry::scan(&root);
        let _ = std::fs::remove_dir_all(&root);
        let before = before.expect("the scan before the file is added");
        let after = after.unwrap_or_else(|e| panic!("the scan after `{rel}` is added: {e}"));

        assert!(
            !ids(&before).iter().any(|i| i == id),
            "`{id}` is listed before its file is added"
        );
        let entry = after.iter().find(|e| e.id == id).unwrap_or_else(|| {
            panic!(
                "`{id}` is not listed after `{rel}` is added: {:?}",
                ids(&after)
            )
        });
        assert_eq!(entry.slot, slot, "`{id}`'s slot");
        assert_eq!(entry.category, category, "`{id}`'s category");
        assert_eq!(entry.source, text, "`{id}`'s source");
        let mut expected = ids(&before);
        expected.push(id.to_owned());
        expected.sort_unstable();
        let mut got = ids(&after);
        got.sort_unstable();
        assert_eq!(got, expected, "the registry after `{rel}` is added");
    }

    #[test]
    fn registry_scan_each_directory_registers_an_added_file() {
        for (id, text, slot, category) in FIVE {
            check_added(&format!("{FRAG}/{id}.wgsl"), text, id, slot, category);
        }
    }

    negative_control!(
        registry_scan_each_directory_registers_an_added_file,
        "a file added to compositor/, which is not scanned, must fail the check that an added file is listed",
        expected = "is not listed after",
        check_added(
            "shaders/wgsl/compositor/qa_p.wgsl",
            RECOLOUR,
            "compositor/qa_p",
            Shape::Recolour,
            Category::Slot
        )
    );

    /// The six fields of an entry that do not say where its source came from.
    fn content(e: &Entry) -> impl PartialEq + std::fmt::Debug + '_ {
        (
            &e.id,
            e.slot,
            &e.source,
            e.category,
            &e.uniform_schema,
            &e.input_domains,
        )
    }

    /// A custom registered at run time as `id` with the text `custom` gives the registry the entries a file of the text
    /// `file` dropped at `id` gives the scan: the same ids in the same order, each entry's six fields equal.
    fn check_custom(id: &str, file: &str, custom: &str) {
        let root = base("custom");
        let scanned = registry::scan(&root);
        write(&root, &format!("{FRAG}/{id}.wgsl"), file);
        let dropped = registry::scan(&root);
        let _ = std::fs::remove_dir_all(&root);
        let dropped = dropped.expect("the scan with the file dropped");
        let mut registered = scanned.expect("the scan before");

        let replaced = registry::register(&mut registered, id, custom)
            .unwrap_or_else(|e| panic!("registering the custom `{id}`: {e}"));
        assert!(replaced.is_none(), "`{id}` was already registered");
        assert_eq!(
            ids(&registered),
            ids(&dropped),
            "the custom `{id}` does not join as a dropped file does"
        );
        for (r, d) in registered.iter().zip(&dropped) {
            assert_eq!(
                format!("{:?}", content(r)),
                format!("{:?}", content(d)),
                "the custom `{}` is not the entry its dropped file is",
                d.id
            );
            assert!(
                content(r) == content(d),
                "the custom `{}` is not the entry its dropped file is",
                d.id
            );
        }
    }

    #[test]
    fn registry_scan_a_runtime_custom_joins_as_a_file_does() {
        for (id, text, _, _) in FIVE {
            check_custom(id, text, text);
        }
    }

    negative_control!(
        registry_scan_a_runtime_custom_joins_as_a_file_does,
        "a custom whose text declares another domain than the dropped file's must fail the comparison",
        expected = "is not the entry its dropped file is",
        check_custom(
            "colour/qa_c",
            COLOUR,
            &COLOUR.replace("[2.0, 5.0]", "[2.0, 6.0]")
        )
    );

    /// No fixed pass under `render`'s `compositor/` is in `entries` (by id, by path or by text), and every `.wgsl` file
    /// under its `frag/` is, with its text.
    fn check_compositor_absent(render: &Path, entries: &[Entry], what: &str) {
        let mut passes = Vec::new();
        wgsl_under(&render.join(COMPOSITOR), &mut passes);
        assert!(
            !passes.is_empty(),
            "no compositor pass under {} to look for",
            render.display()
        );
        for pass in &passes {
            let text = std::fs::read_to_string(pass).expect("the pass");
            let stem = pass.file_stem().expect("a stem").to_string_lossy();
            for e in entries {
                assert!(
                    e.path != *pass && e.source != text && !e.id.starts_with("compositor"),
                    "the compositor pass `{stem}` is in {what} as `{}`",
                    e.id
                );
            }
        }
        let frag = render.join(FRAG);
        let mut occupants = Vec::new();
        wgsl_under(&frag, &mut occupants);
        assert!(
            !occupants.is_empty(),
            "no occupant under {}",
            frag.display()
        );
        for file in &occupants {
            let under = file.strip_prefix(&frag).expect("under frag/");
            let id = under
                .with_extension("")
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let entry = entries
                .iter()
                .find(|e| e.id == id)
                .unwrap_or_else(|| panic!("the file `{id}` under frag/ is not in {what}"));
            assert_eq!(
                entry.source,
                std::fs::read_to_string(file).expect("the occupant"),
                "`{id}`'s source in {what} is not its file's text"
            );
        }
    }

    #[test]
    fn registry_scan_the_compositor_is_absent() {
        let render = render_crate();
        let shipped = registry::registry().expect("the crate's registry");
        check_compositor_absent(&render, &shipped, "the crate's registry");
        let scanned = registry::scan(&render).expect("the scan of the crate");
        check_compositor_absent(&render, &scanned, "the scan of the crate");
        // The registry the build embedded is the scan of the tree it was built from.
        assert_eq!(
            ids(&shipped),
            ids(&scanned),
            "the crate's registry is not the scan of its tree"
        );
        for (s, d) in shipped.iter().zip(&scanned) {
            assert!(
                content(s) == content(d),
                "the crate's registry entry `{}` is not the scanned one",
                d.id
            );
        }
    }

    negative_control!(
        registry_scan_the_compositor_is_absent,
        "a registry holding a compositor pass's text must fail the check",
        expected = "the compositor pass",
        {
            let render = render_crate();
            let mut entries = registry::registry().expect("the crate's registry");
            let mut passes = Vec::new();
            wgsl_under(&render.join(COMPOSITOR), &mut passes);
            let mut stray = entries[0].clone();
            stray.id = "recolour/qa_stray".to_owned();
            stray.source = std::fs::read_to_string(&passes[0]).expect("the pass");
            entries.push(stray);
            check_compositor_absent(&render, &entries, "the tampered registry")
        }
    );

    // ── keyed by directory, valid only in its slot ──────────────────────────────────────────────────────

    /// The slot functions a slot directory holds (gui_state_contract §3's tree); `None` for `debug/`, whose occupants
    /// are of any.
    fn directory_slots(id: &str) -> Option<&'static [Shape]> {
        match id.split('/').next() {
            Some("source") => Some(&[Shape::Source]),
            Some("colour") => Some(&[Shape::Colour]),
            Some("value") => Some(&[Shape::Value]),
            Some("recolour") => Some(&[Shape::Recolour, Shape::Measure]),
            Some("combiner") => Some(&[Shape::Combine]),
            Some("constant") => Some(&[Shape::Number, Shape::Swatch]),
            Some("math") => Some(&[Shape::Math, Shape::Compose]),
            _ => None,
        }
    }

    /// The kind of node a slot directory's occupants go in.
    fn directory_kind(id: &str) -> Option<Kind> {
        directory_slots(id).map(|s| s[0].kind())
    }

    /// Each entry gives its occupant in exactly one kind of node and is refused in every other; an entry under a slot
    /// directory in that directory's kind, a colour occupant so refused in a combiner.
    fn check_slots(entries: &[Entry]) {
        assert!(!entries.is_empty(), "no entry to check");
        for e in entries {
            let taken: Vec<Kind> = KINDS
                .into_iter()
                .filter(|&k| e.occupant(k).is_ok())
                .collect();
            match directory_kind(&e.id) {
                Some(own) => assert_eq!(
                    taken,
                    vec![own],
                    "`{}` is valid only in the {} slot, its directory's",
                    e.id,
                    own.name()
                ),
                None => assert_eq!(
                    taken.len(),
                    1,
                    "`{}` is valid in exactly one slot, not {taken:?}",
                    e.id
                ),
            }
            if e.id.starts_with("colour/") {
                let refused = e.occupant(Kind::Combiner);
                assert!(
                    refused.is_err(),
                    "the colour occupant `{}` is taken by the combiner slot",
                    e.id
                );
            }
        }
    }

    #[test]
    fn registry_slots_an_occupant_is_valid_only_in_its_slot() {
        let ours = five();
        assert_eq!(ours.len(), FIVE.len() + 1, "{:?}", ids(&ours));
        check_slots(&ours);
        check_slots(&registry::registry().expect("the crate's registry"));
        // A custom registered at run time is held to its slot as a file is.
        let mut with_custom = Vec::new();
        registry::register(&mut with_custom, "colour/qa_custom", PLAIN_COLOUR)
            .expect("registering a colour custom");
        check_slots(&with_custom);
    }

    negative_control!(
        registry_slots_an_occupant_is_valid_only_in_its_slot,
        "a colour occupant that the combiner slot takes must fail the check",
        expected = "is valid only in the map slot",
        {
            let mut entries = five();
            let colour = entries
                .iter_mut()
                .find(|e| e.id == "colour/qa_c")
                .expect("the colour");
            colour.slot = Shape::Combine;
            check_slots(&entries)
        }
    );

    /// The file an entry of the crate's own registry was scanned from, found from its id: under `shaders/wgsl/frag/`, or
    /// for a generated debug view under `frag/`.
    fn file_of(render: &Path, id: &str) -> Option<PathBuf> {
        [FRAG, "frag"]
            .iter()
            .map(|root| render.join(root).join(format!("{id}.wgsl")))
            .find(|p| p.is_file())
    }

    /// Each entry carries the six fields its file gives it: its id unique; its slot its directory's; its source the
    /// file's text (`text_of`); its category debug exactly under a `debug/` directory; its uniformSchema the file's
    /// `// @uniform` lines, in order; its inputDomains the file's `// @input` lines.
    fn check_six_fields(entries: &[Entry], text_of: impl Fn(&str) -> Option<String>) {
        assert!(!entries.is_empty(), "no entry to check");
        let mut seen = ids(entries);
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), entries.len(), "an id is listed twice");
        for e in entries {
            let id = &e.id;
            assert!(!id.is_empty() && !id.ends_with(".wgsl"), "the id `{id}`");
            let text = text_of(id).unwrap_or_else(|| panic!("`{id}` has no file"));
            assert_eq!(e.source, text, "`{id}`'s source");
            if let Some(own) = directory_slots(id) {
                assert!(own.contains(&e.slot), "`{id}`'s slot is its directory's");
            }
            let debug = id.split('/').next() == Some("debug");
            let category = if debug {
                Category::Debug
            } else {
                Category::Slot
            };
            assert_eq!(e.category, category, "`{id}`'s category");
            let (uniforms, _) = declared(&text);
            let schema: Vec<String> = e.uniform_schema.iter().map(|u| u.name.clone()).collect();
            assert_eq!(schema, uniforms, "`{id}`'s uniformSchema");
            assert_eq!(
                inputs_of(e),
                expected_inputs(e.slot, &text),
                "`{id}`'s inputDomains"
            );
        }
    }

    fn five_text(id: &str) -> Option<String> {
        FIVE.iter()
            .find(|(i, ..)| *i == id)
            .map(|(_, text, ..)| (*text).to_owned())
            .or_else(|| (id == "combiner/base").then(|| COMBINER.to_owned()))
    }

    #[test]
    fn registry_slots_every_entry_carries_its_six_fields() {
        let ours = five();
        check_six_fields(&ours, five_text);
        // The values, for the one that declares each kind of line.
        let colour = ours
            .iter()
            .find(|e| e.id == "colour/qa_c")
            .expect("the colour");
        let gain = &colour.uniform_schema[0];
        assert_eq!(
            (gain.default.as_slice(), gain.range),
            (&[1.0][..], Some((0.0, 4.0))),
            "the declared uniform's default and range"
        );

        let render = render_crate();
        let shipped = registry::registry().expect("the crate's registry");
        check_six_fields(&shipped, |id| {
            file_of(&render, id).map(|p| std::fs::read_to_string(p).expect("the file"))
        });
        assert!(
            shipped.iter().any(|e| !e.uniform_schema.is_empty())
                && shipped.iter().any(|e| e.category == Category::Debug)
                && shipped.iter().any(|e| e.category == Category::Slot),
            "the crate's registry has a uniform schema, a debug entry and a slot entry to check"
        );
    }

    negative_control!(
        registry_slots_every_entry_carries_its_six_fields,
        "an entry that lost its uniformSchema must fail the check",
        expected = "uniformSchema",
        {
            let mut entries = five();
            let colour = entries
                .iter_mut()
                .find(|e| e.id == "colour/qa_c")
                .expect("the colour");
            colour.uniform_schema.clear();
            check_six_fields(&entries, five_text)
        }
    );

    // ── inputDomains ────────────────────────────────────────────────────────────────────────────────────

    /// Every entry has its inputDomains: one per input its file declares, a declared domain recorded as declared and an
    /// untransformed input recording "inherits"; a map has at least one input.
    fn check_input_domains(entries: &[Entry]) {
        assert!(!entries.is_empty(), "no entry to check");
        for e in entries {
            let expected = expected_inputs(e.slot, &e.source);
            if e.slot.kind() == Kind::Map {
                assert!(
                    !e.input_domains.is_empty(),
                    "`{}` has no inputDomains",
                    e.id
                );
            }
            for (got, want) in inputs_of(e).iter().zip(&expected) {
                assert_eq!(
                    got.1, want.1,
                    "`{}`'s input `{}` records {:?}, and its file declares {:?} (None is inherits)",
                    e.id, want.0, got.1, want.1
                );
            }
            assert_eq!(inputs_of(e), expected, "`{}`'s inputDomains", e.id);
        }
    }

    #[test]
    fn registry_input_domains_every_entry_has_them() {
        let ours = five();
        check_input_domains(&ours);
        let colour = ours
            .iter()
            .find(|e| e.id == "colour/qa_c")
            .expect("the colour");
        assert_eq!(
            inputs_of(colour),
            vec![("a".to_owned(), Some((2.0, 5.0))), ("b".to_owned(), None)],
            "a declared domain, and an untransformed input recording inherits"
        );
        let value = ours
            .iter()
            .find(|e| e.id == "value/qa_b")
            .expect("the value");
        assert_eq!(
            inputs_of(value),
            vec![("field".to_owned(), None)],
            "an occupant declaring no input has `field`, inherited"
        );
        let shipped = registry::registry().expect("the crate's registry");
        check_input_domains(&shipped);
        assert!(
            shipped.iter().any(|e| e.slot.kind() == Kind::Map),
            "the crate's registry has a map to check"
        );
    }

    negative_control!(
        registry_input_domains_every_entry_has_them,
        "an untransformed input that records a domain, where it should record inherits, must fail the check",
        expected = "(None is inherits)",
        {
            let mut entries = five();
            let colour = entries
                .iter_mut()
                .find(|e| e.id == "colour/qa_c")
                .expect("the colour");
            colour.input_domains[1].domain = Some((0.0, 1.0));
            check_input_domains(&entries)
        }
    );

    /// A range's `[lo, hi]` where both its ends are finite numbers.
    fn both_ends(range: Range) -> Option<(f64, f64)> {
        let end = |b: Bound| match b {
            Bound::Closed(v) | Bound::Open(v) if v.is_finite() => Some(v),
            _ => None,
        };
        end(range.lo).zip(end(range.hi))
    }

    /// `resolved(input, range)` is the domain of the colour [`COLOUR`]'s input `input` (0 declares `[2, 5]`, 1 is
    /// untransformed) when a field of manifest range `range` is wired to it. Over every field of the manifest: the
    /// untransformed input has the field's `[lo, hi]` where the range has both, and `(0, 1)` where it is unbounded
    ///; the declared one keeps its own. A field with one finite end is passed over.
    fn check_wired(resolved: impl Fn(usize, Range) -> Option<(f64, f64)>) {
        let fields = ledger::gen::validate(&ledger::layout()).expect("the ledger validates");
        let mut wires: Vec<(String, Range)> = fields
            .iter()
            .map(|f| (f.name.to_string(), f.range))
            .collect();
        wires.push(("a hand-made [0, 65535]".to_owned(), Range::int(0, 65535)));
        wires.push((
            "a hand-made [-2.5, 7.25]".to_owned(),
            Range {
                lo: Bound::Closed(-2.5),
                hi: Bound::Closed(7.25),
            },
        ));
        wires.push(("a hand-made unbounded".to_owned(), Range::UNBOUNDED));
        let (mut bounded, mut unbounded) = (0, 0);
        for (name, range) in &wires {
            assert_eq!(
                resolved(0, *range),
                Some((2.0, 5.0)),
                "a declared domain is the node's own, wired to `{name}`"
            );
            let expected = match both_ends(*range) {
                Some(ends) => {
                    bounded += 1;
                    ends
                }
                None if *range == Range::UNBOUNDED => {
                    unbounded += 1;
                    (0.0, 1.0)
                }
                None => continue,
            };
            assert_eq!(
                resolved(1, *range),
                Some(expected),
                "an untransformed input wired to `{name}`, range {range:?}"
            );
        }
        assert!(
            bounded > 3 && unbounded > 1,
            "the manifest gave {bounded} bounded and {unbounded} unbounded fields beyond the hand-made ones"
        );
    }

    #[test]
    fn registry_input_domains_a_wired_input_takes_its_fields_range() {
        let ours = five();
        let colour = ours
            .iter()
            .find(|e| e.id == "colour/qa_c")
            .expect("the colour");
        check_wired(|input, range| colour.domain(input, range));
        // The same of a custom registered at run time.
        let mut customs = Vec::new();
        registry::register(&mut customs, "colour/qa_custom", COLOUR)
            .expect("registering the custom");
        check_wired(|input, range| customs[0].domain(input, range));
    }

    negative_control!(
        registry_input_domains_a_wired_input_takes_its_fields_range,
        "an untransformed input given (0, 1) whatever is wired, the field's range ignored, must fail the check",
        expected = "an untransformed input wired to",
        check_wired(|input, _| Some(if input == 0 { (2.0, 5.0) } else { (0.0, 1.0) }))
    );

    // ── a field with one finite end is given no domain ─────────────────────────────────────────

    /// Whether a range has exactly one finite end, an end at `±∞` (closed or open) or `Unbounded` counted as none.
    fn one_finite_end(range: Range) -> bool {
        let finite = |b: Bound| matches!(b, Bound::Closed(v) | Bound::Open(v) if v.is_finite());
        finite(range.lo) != finite(range.hi)
    }

    /// The wires to a field with one finite end: every such field of the manifest (render_gui_spec §10.1 names `K_0`
    /// `[0, ∞)` and `V_0` `(−∞, 0]`), and hand-made ones with the missing end written each way, on each side.
    fn one_finite_end_wires() -> Vec<(String, Range)> {
        let fields = ledger::gen::validate(&ledger::layout()).expect("the ledger validates");
        let mut wires: Vec<(String, Range)> = fields
            .iter()
            .filter(|f| one_finite_end(f.range))
            .map(|f| (f.name.to_string(), f.range))
            .collect();
        assert!(
            !wires.is_empty(),
            "the manifest has no field with one finite end to wire"
        );
        let r = |lo, hi| Range { lo, hi };
        for (what, lo, hi) in [
            ("[0, unbounded)", Bound::Closed(0.0), Bound::Unbounded),
            ("(unbounded, 0]", Bound::Unbounded, Bound::Closed(0.0)),
            (
                "(1.5, +inf]",
                Bound::Open(1.5),
                Bound::Closed(f64::INFINITY),
            ),
            (
                "[-4, +inf)",
                Bound::Closed(-4.0),
                Bound::Open(f64::INFINITY),
            ),
            (
                "[-inf, 2)",
                Bound::Closed(f64::NEG_INFINITY),
                Bound::Open(2.0),
            ),
            (
                "(-inf, -2]",
                Bound::Open(f64::NEG_INFINITY),
                Bound::Closed(-2.0),
            ),
        ] {
            wires.push((format!("a hand-made {what}"), r(lo, hi)));
        }
        wires
    }

    /// `entries`' inputs, each wired to every field with one finite end: `domain(entry, input, range)` is the domain the
    /// registry gives it. An untransformed input gets none; a declared one keeps its own (the requirement: a node that transforms
    /// its field declares its domain, whatever is wired).
    fn check_unruled(
        entries: &[Entry],
        domain: impl Fn(&Entry, usize, Range) -> Option<(f64, f64)>,
    ) {
        let wires = one_finite_end_wires();
        let mut inherited = 0;
        for e in entries {
            for (i, input) in e.input_domains.iter().enumerate() {
                for (name, range) in &wires {
                    let got = domain(e, i, *range);
                    match input.domain {
                        None => {
                            inherited += 1;
                            assert_eq!(
                                got, None,
                                "`{}`'s untransformed input `{}` wired to `{name}`, range {range:?}, was given \
                                 a domain, and the requirement rules none",
                                e.id, input.name
                            );
                        }
                        Some(own) => assert_eq!(
                            got,
                            Some(own),
                            "`{}`'s declared input `{}` wired to `{name}` lost its own domain",
                            e.id,
                            input.name
                        ),
                    }
                }
            }
        }
        assert!(inherited > 0, "no untransformed input was wired");
    }

    /// The entries the unruled arm is checked on: one per scanned slot directory, a custom registered at run time, and
    /// the crate's own registry.
    fn unruled_entries() -> Vec<Entry> {
        let mut entries = five();
        registry::register(&mut entries, "colour/qa_custom", COLOUR)
            .expect("registering the custom");
        entries.extend(registry::registry().expect("the crate's registry"));
        entries
    }

    #[test]
    fn registry_input_domains_one_finite_end_is_given_none() {
        let entries = unruled_entries();
        check_unruled(&entries, |e, i, range| e.domain(i, range));
        // The same through `resolve`, which says why: no domain is defined for that range.
        check_unruled(&entries, |e, i, range| {
            match registry::resolve(e.input_domains[i].domain, range) {
                Ok(d) => Some(d),
                Err(registry::Unruled(named)) => {
                    assert_eq!(
                        named, range,
                        "the refusal names another range than the wired one"
                    );
                    None
                }
            }
        });
    }

    negative_control!(
        registry_input_domains_one_finite_end_is_given_none,
        "an untransformed input given (0, 1) on a field with one finite end, a default chosen for the requirement, must fail",
        expected = "and the requirement rules none",
        check_unruled(&unruled_entries(), |e, i, range| {
            e.domain(i, range).or(Some(registry::UNIT_DOMAIN))
        })
    );
}
