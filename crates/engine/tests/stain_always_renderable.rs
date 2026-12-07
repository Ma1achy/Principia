//! The stain graph is always renderable (TASK-M7-12; render_gui_spec Part II §13, "Always-renderable"; §7;
//! REQ-RENDER-072; R-814, RQ-676 (b): the property runs here, in the crate that holds `StainGraph`):
//! - `stain_always_renderable_through_every_edit`, a property over random edit sequences (add, delete, duplicate,
//!   wire, unwire, reorder, pick an occupant), `validation::prop::CASES` cases (REQ-VAL-151): after every edit,
//!   accepted or refused, the graph lowers and assembles to a fragment, never the fallback and never an error, and
//!   each sequence's last graph draws on the GPU (a fragment drawn once is not drawn again); and that graph's node
//!   list, forced invalid (a second combiner, a second `OUT`, no `OUT`, `OUT` reading itself, or the combiner None),
//!   still renders: the defined fallback, with the refusal. The assemblies and the draws are the test's whole cost,
//!   and each is a function of its graph's canonical form, so the run's distinct forms are assembled and drawn once
//!   each, across threads, before the property runs with the same seed ([`warm`]); the property then asserts what
//!   it always did, of every state of every case;
//! - `stain_always_renderable_a_panic_ahead_is_the_propertys_failure`: a panic in that ahead pass is caught there and
//!   met by the property in its own case, so the failure still names its seed and minimal case;
//! - `stain_always_renderable_the_fallback_draws_its_colour`: the fallback's fragment draws the fallback's flat
//!   colour on the GPU, bit for bit.
//!
//! Dangling in-ports and None occupants render by identity (§13), so no edit sequence reaches the fallback: the
//! forced-invalid lists are written straight to the assembler, past the graph's own checks, which refuse them.
//! Each test registers its negative control (R-176).

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use engine::contract::set_field::{Edit, RenderField};
use engine::contract::stain::edit::{apply, StainEdit};
use engine::stain::{NodeId, NodeKind, Occupant, StainGraph};
use ledger::gen::prelude;
use proptest::prelude::*;
use render::assemble::{self, AssembleError, Fragment, Kind, Rendered, Stain, Tier, View};
use render::codegen::fallback;
use render::pipeline_cache::{block_layout, encode};
use validation::gpu::{BindingKind, GpuHarness};
use validation::negative_control;

// ── The draw ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The entry appended to an assembled stain: `shade()`'s colour at the pixel, its bits, for a sample whose `n` and
/// `ftle` the entry fills; the draw reads no buffer.
const ENTRY: &str = r"
@fragment
fn t_shade(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    var ctx: Ctx;
    ctx.frag_xy = pos.xy;
    ctx.sample.n = vec3<f32>(0.25, 0.5, 0.75);
    ctx.sample.ftle = 0.5;
    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);
}
";

/// `fragment` drawn: `shade()`'s linear RGB at one pixel, each node's uniforms at their defaults; or why it did not
/// draw.
fn draw(gpu: &GpuHarness, fragment: &Fragment) -> Result<[f32; 3], String> {
    let source = fragment.source.clone() + ENTRY;
    let mut kinds = vec![BindingKind::Uniform];
    kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
    let kernel = gpu
        .fragment(&source, "t_shade", &[&kinds], 1, 1)
        .map_err(|e| e.to_string())?;
    let blocks: Vec<Vec<u32>> = fragment
        .uniforms
        .iter()
        .map(|block| {
            let (offsets, size) = block_layout(&block.uniforms);
            let mut bytes = vec![0u8; size as usize];
            for (u, &at) in block.uniforms.iter().zip(&offsets) {
                let value = encode(u.ty, &u.default);
                bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
            }
            bytes
                .chunks(4)
                .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                .collect()
        })
        .collect();
    let prelude_words = prelude::uniform_words(0);
    let mut group: Vec<&[u32]> = vec![&prelude_words];
    group.extend(blocks.iter().map(|w| &w[..]));
    let px = kernel.draw(&[&group]).map_err(|e| e.to_string())?;
    Ok([px[0][0], px[0][1], px[0][2]].map(f32::from_bits))
}

// ── The edits ────────────────────────────────────────────────────────────────────────────────────────────────────

fn custom(text: &str) -> Occupant {
    Occupant::Custom(text.to_owned())
}

fn builtin(id: &str) -> Occupant {
    Occupant::Named(id.to_owned())
}

const COLOUR: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
const BRIGHTNESS: &str = "fn brightness(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
const HALVE: &str = "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * 0.5; }";
const LIFT: &str =
    "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb + vec3<f32>(0.125); }";
/// A post with a field input after its colour.
const MASK: &str = "// @input mask
fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ctx.inputs[0].x; }";

/// What an edit adds or picks: every kind, each with occupants that compile, None among them, and the margin, a
/// colour of two field inputs.
fn palette() -> Vec<(NodeKind, Occupant)> {
    vec![
        (NodeKind::Source, Occupant::Field("n".into())),
        (NodeKind::Source, Occupant::Field("ftle".into())),
        (NodeKind::Colour, custom(COLOUR)),
        (NodeKind::Colour, builtin("margin")),
        (NodeKind::Colour, Occupant::None),
        (NodeKind::Brightness, custom(BRIGHTNESS)),
        (NodeKind::Brightness, Occupant::None),
        (NodeKind::Post, custom(HALVE)),
        (NodeKind::Post, custom(LIFT)),
        (NodeKind::Post, custom(MASK)),
        (NodeKind::Post, Occupant::None),
        (NodeKind::Combiner, builtin("multiply")),
        (NodeKind::Combiner, builtin("replace_l")),
        (NodeKind::Combiner, builtin("pass_through")),
        (NodeKind::Combiner, Occupant::None),
        (NodeKind::Out, Occupant::None),
    ]
}

/// One drawn edit: its nodes picked among the graph's by index, its occupant from the [`palette`], for `Pick` among
/// those of the picked node's kind.
#[derive(Clone, Copy, Debug)]
enum Op {
    Add(u8),
    Delete(u8),
    Duplicate(u8),
    Wire(u8, u8, u8),
    Unwire(u8, u8),
    Reorder(u8, u8),
    Pick(u8, u8),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        any::<u8>().prop_map(Op::Add),
        any::<u8>().prop_map(Op::Delete),
        any::<u8>().prop_map(Op::Duplicate),
        (any::<u8>(), any::<u8>(), 0u8..3).prop_map(|(a, b, p)| Op::Wire(a, b, p)),
        (any::<u8>(), 0u8..3).prop_map(|(a, p)| Op::Unwire(a, p)),
        (any::<u8>(), 0u8..8).prop_map(|(a, p)| Op::Reorder(a, p)),
        (any::<u8>(), any::<u8>()).prop_map(|(a, o)| Op::Pick(a, o)),
    ]
}

/// The graph a sequence starts from: a source of `n` into a colour and a brightness, Multiply, two posts and `OUT`,
/// so that the first deletions and unwires already leave in-ports dangling.
fn start() -> StainGraph {
    let mut g = StainGraph::new();
    let (combiner, out) = (NodeId(0), NodeId(1));
    let s = g
        .add(NodeKind::Source, Occupant::Field("n".into()))
        .expect("source");
    let c = g.add(NodeKind::Colour, custom(COLOUR)).expect("colour");
    let b = g
        .add(NodeKind::Brightness, custom(BRIGHTNESS))
        .expect("brightness");
    let p1 = g.add(NodeKind::Post, custom(HALVE)).expect("post");
    let p2 = g.add(NodeKind::Post, custom(LIFT)).expect("post");
    g.set_occupant(combiner, builtin("multiply"))
        .expect("combiner");
    for (from, to, port) in [
        (s, c, 0),
        (s, b, 0),
        (c, combiner, 0),
        (b, combiner, 1),
        (combiner, p1, 0),
        (p1, p2, 0),
        (p2, out, 0),
    ] {
        g.connect(from, to, port).expect("a backbone wire");
    }
    g
}

/// `op` as an edit of `g`.
fn edit_of(g: &StainGraph, op: Op) -> StainEdit {
    let ids: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
    let pick = |i: u8| ids[i as usize % ids.len()];
    let palette = palette();
    let from_palette = |o: u8| palette[o as usize % palette.len()].clone();
    match op {
        Op::Add(o) => {
            let (kind, occupant) = from_palette(o);
            StainEdit::Add { kind, occupant }
        }
        Op::Delete(a) => StainEdit::Delete { node: pick(a) },
        Op::Duplicate(a) => StainEdit::Duplicate { node: pick(a) },
        Op::Wire(a, b, p) => StainEdit::Wire {
            from: pick(a),
            to: pick(b),
            port: u32::from(p),
        },
        Op::Unwire(a, p) => StainEdit::Unwire {
            to: pick(a),
            port: u32::from(p),
        },
        Op::Reorder(a, p) => StainEdit::Reorder {
            post: pick(a),
            position: u32::from(p),
        },
        Op::Pick(a, o) => {
            // An occupant of the node's own kind: another kind's custom text would be a node that does not compile,
            // the custom occupant's failure and its last-valid path (gui_state_contract §5), not this property's.
            let node = pick(a);
            let kind = g.node(node).map(|n| n.kind);
            let options: Vec<Occupant> = palette
                .iter()
                .filter(|(k, _)| Some(*k) == kind)
                .map(|(_, occupant)| occupant.clone())
                .collect();
            StainEdit::Occupant {
                node,
                occupant: options[o as usize % options.len()].clone(),
            }
        }
    }
}

// ── The property ─────────────────────────────────────────────────────────────────────────────────────────────────

/// What renders a node list: the assembler's total entry point, or a control's stand-in.
type Render = fn(Vec<assemble::Node>) -> Result<Rendered, AssembleError>;

/// `nodes`, a graph's, forced invalid in one of five ways, by `how`: a second combiner; a second `OUT`; no `OUT`, a
/// None post in its place; `OUT` reading itself; the combiner None.
fn forced_invalid(mut nodes: Vec<assemble::Node>, how: u8) -> Vec<assemble::Node> {
    let at = |nodes: &[assemble::Node], kind: Kind| {
        nodes
            .iter()
            .position(|n| n.kind == kind)
            .expect("a graph holds a combiner and an OUT")
    };
    let extra = |kind: Kind, occupant: assemble::Occupant, inputs: usize| assemble::Node {
        kind,
        occupant,
        inputs: vec![None; inputs],
    };
    match how % 5 {
        0 => nodes.push(extra(
            Kind::Combiner,
            assemble::Occupant::Named("multiply".into()),
            2,
        )),
        1 => nodes.push(extra(Kind::Out, assemble::Occupant::None, 1)),
        2 => {
            let out = at(&nodes, Kind::Out);
            nodes[out].kind = Kind::Post;
        }
        3 => {
            let out = at(&nodes, Kind::Out);
            nodes[out].inputs = vec![Some(out)];
        }
        _ => {
            let combiner = at(&nodes, Kind::Combiner);
            nodes[combiner].occupant = assemble::Occupant::None;
        }
    }
    nodes
}

/// The fragments already assembled, by the canonical form's text, which the assembly is a function of at one tier
/// and view: a state seen before is not assembled again.
type Seen = RefCell<BTreeMap<String, Fragment>>;

/// `g` rendered through `render`: its fragment, never the fallback and never an error.
fn rendered(g: &StainGraph, render: Render, seen: &Seen) -> Result<Fragment, String> {
    let stain = g
        .lower()
        .map_err(|e| format!("the graph does not lower: {e}"))?;
    let key = stain.canonical().text();
    if let Some(f) = seen.borrow().get(&key) {
        return Ok(f.clone());
    }
    let r = render(stain.nodes().to_vec()).map_err(|e| format!("a state did not render: {e}"))?;
    if let Some(why) = r.invalid {
        return Err(format!(
            "a state an edit reached rendered the fallback: {why}"
        ));
    }
    seen.borrow_mut().insert(key, r.fragment.clone());
    Ok(r.fragment)
}

/// The graphs a sequence passes through: [`start`], then the graph after each of `ops`, an edit the graph refuses
/// leaving it as it was; each with the edit that led to it.
fn states(ops: &[Op]) -> Result<Vec<(Option<StainEdit>, StainGraph)>, String> {
    let mut g = start();
    let mut out = vec![(None, g.clone())];
    for &op in ops {
        let edit = edit_of(&g, op);
        if let Ok(set) = apply(&g, &edit) {
            g = match set.edit {
                Edit::Render(RenderField::StainGraph(next)) => next,
                _ => {
                    return Err(format!(
                        "{edit:?} wrote something other than the stain graph"
                    ))
                }
            };
        }
        out.push((Some(edit), g.clone()));
    }
    Ok(out)
}

/// One sequence: from [`start`], each of `ops` applied where the graph accepts it, the graph rendering after every
/// one ([`rendered`]); then the last graph drawn on the GPU, and its node list forced invalid by `how`, which the
/// graph's own check refuses and `render` still renders, as `fallback`'s fragment, with the refusal.
fn run_ops(
    ops: &[Op],
    how: u8,
    render: Render,
    gpu: &GpuHarness,
    fallback: &Fragment,
    seen: &Seen,
    drawn: &RefCell<BTreeSet<String>>,
) -> Result<(), String> {
    let states = states(ops)?;
    let mut last = None;
    for (edit, g) in &states {
        let fragment = rendered(g, render, seen).map_err(|e| match edit {
            Some(edit) => format!("after {edit:?}: {e}"),
            None => e,
        })?;
        last = Some((g, fragment));
    }
    let (g, fragment) = last.ok_or("a sequence holds its start")?;
    // A fragment drawn before draws the same again: the draw is a function of its source.
    if !drawn.borrow().contains(&fragment.source) {
        draw(gpu, &fragment).map_err(|e| format!("the last graph did not draw: {e}"))?;
        drawn.borrow_mut().insert(fragment.source);
    }

    let nodes = forced_invalid(g.lower().map_err(|e| e.to_string())?.nodes().to_vec(), how);
    if Stain::new(nodes.clone()).is_ok() {
        return Err(format!(
            "forced invalid by {how}, the list is still a graph"
        ));
    }
    let r = render(nodes).map_err(|e| format!("a forced-invalid graph did not render: {e}"))?;
    if r.invalid.is_none() || &r.fragment != fallback {
        return Err(format!(
            "a forced-invalid graph did not render the fallback: refusal {:?}",
            r.invalid
        ));
    }
    Ok(())
}

/// The property's assemblies and draws, done ahead of it and across threads: the property is run once over the same
/// cases (`seed`'s) to collect each state's canonical form and node list, with no assembly, then each distinct form is
/// assembled through `render`, and drawn where it is some sequence's last graph, on as many threads as the machine
/// gives. What succeeds is kept, in `seen` and `drawn`, as the property keeps it itself; whatever fails here, a
/// state that does not lower, an assembly that errs, panics or gives the fallback, a draw that errs or panics, is
/// kept nowhere, so the property meets it again in its case and fails there, with the seed, the edit and proptest's
/// minimal case. A panic is caught here for that: each form's assembly and draw run through `guard`, [`caught`],
/// under `catch_unwind`, as proptest runs the property's own; through a guard that lets it unwind, a control's, the
/// scope would re-raise it before the property ran, and the failure would name no seed and no case. Nothing the
/// property asserts is asserted here in its place: this only fills the two caches.
fn warm(
    guard: Guard,
    seed: u64,
    strategy: &impl Strategy<Value = (Vec<Op>, u8)>,
    render: Render,
    gpu: &GpuHarness,
    seen: &Seen,
    drawn: &RefCell<BTreeSet<String>>,
) {
    // Each distinct form: its node list, and whether some sequence ends on it.
    let forms: RefCell<BTreeMap<String, (Vec<assemble::Node>, bool)>> = RefCell::default();
    let _ = validation::prop::check_with_seed(seed, strategy, |(ops, _)| {
        let Ok(states) = states(&ops) else {
            return Ok(());
        };
        for (i, (_, g)) in states.iter().enumerate() {
            let Ok(stain) = g.lower() else { continue };
            let mut forms = forms.borrow_mut();
            let form = forms
                .entry(stain.canonical().text())
                .or_insert_with(|| (stain.nodes().to_vec(), false));
            form.1 |= i + 1 == states.len();
        }
        Ok(())
    });
    let forms: Vec<(String, Vec<assemble::Node>, bool)> = forms
        .into_inner()
        .into_iter()
        .map(|(key, (nodes, last))| (key, nodes, last))
        .collect();
    let next = AtomicUsize::new(0);
    let done: Mutex<Vec<(String, Fragment, bool)>> = Mutex::default();
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(forms.len()) {
            scope.spawn(|| {
                while let Some((key, nodes, last)) = forms.get(next.fetch_add(1, Ordering::Relaxed))
                {
                    // The form's assembly and, where a sequence ends on it, its draw: `None` for a form to keep
                    // nowhere.
                    let form = || {
                        let r = render(nodes.clone()).ok()?;
                        if r.invalid.is_some() {
                            return None;
                        }
                        let drew = *last && draw(gpu, &r.fragment).is_ok();
                        Some((r.fragment, drew))
                    };
                    let Some((fragment, drew)) = guard(&form) else {
                        continue;
                    };
                    done.lock().unwrap_or_else(PoisonError::into_inner).push((
                        key.clone(),
                        fragment,
                        drew,
                    ));
                }
            });
        }
    });
    for (key, fragment, drew) in done.into_inner().unwrap_or_else(PoisonError::into_inner) {
        if drew {
            drawn.borrow_mut().insert(fragment.source.clone());
        }
        seen.borrow_mut().insert(key, fragment);
    }
}

/// A form assembled ahead, and whether it was drawn; `None` for a form to keep nowhere.
type Formed = Option<(Fragment, bool)>;

/// What runs one form's assembly and draw in the ahead pass ([`warm`]): [`caught`], or a control's.
type Guard = fn(&dyn Fn() -> Formed) -> Formed;

/// `form` run with a panic caught: a form that panics is kept nowhere, as one that errs is.
fn caught(form: &dyn Fn() -> Formed) -> Formed {
    catch_unwind(AssertUnwindSafe(form)).ok().flatten()
}

/// The property, over `render`; with `ahead`, its assemblies and draws are done ahead of it ([`warm`]), each through
/// that guard, which changes how long it takes and nothing it asserts. A control that fails in its first case runs
/// without.
fn check_always_renderable(render: Render, ahead: Option<Guard>) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let fallback = assemble::fallback(Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let seen = Seen::default();
    let drawn = RefCell::new(BTreeSet::new());
    let strategy = (prop::collection::vec(op(), 1..24), any::<u8>());
    // One seed for both passes, so the forms assembled ahead are the property's own.
    let seed = validation::prop::seed();
    if let Some(guard) = ahead {
        warm(guard, seed, &strategy, render, &gpu, &seen, &drawn);
    }
    let (ahead_forms, ahead_draws) = (seen.borrow().len(), drawn.borrow().len());
    let result = validation::prop::check_with_seed(seed, &strategy, |(ops, how)| {
        run_ops(&ops, how, render, &gpu, &fallback, &seen, &drawn).map_err(TestCaseError::fail)
    });
    eprintln!(
        "stain_always_renderable: {} distinct canonical forms assembled and {} distinct last graphs drawn over {} \
         cases ({ahead_forms} and {ahead_draws} of them ahead of the property)",
        seen.borrow().len(),
        drawn.borrow().len(),
        validation::prop::CASES
    );
    if let Err(failure) = result {
        eprintln!("{failure}");
        panic!("{failure}");
    }
}

#[test]
fn stain_always_renderable_through_every_edit() {
    check_always_renderable(
        |nodes| assemble::assemble_or_fallback(nodes, Tier::FULL, View::Presentation),
        Some(caught),
    );
}

negative_control!(
    stain_always_renderable_through_every_edit,
    "an assembler with no fallback refuses a forced-invalid graph, which then does not render",
    expected = "a forced-invalid graph did not render",
    check_always_renderable(
        |nodes| {
            let stain = Stain::new(nodes)?;
            Ok(Rendered {
                fragment: assemble::assemble(&stain, Tier::FULL)?,
                invalid: None,
            })
        },
        None
    )
);

/// A renderer that panics on every graph, as an assembler with a fault would on some: the property over it, its
/// assemblies done ahead through `guard`, must fail as a property does, its failure naming the seed that reproduces
/// it and the minimal case (`validation::prop::Failure`), whichever pass met the panic first.
fn check_panic_ahead(guard: Guard) {
    let failed = catch_unwind(|| {
        check_always_renderable(
            |nodes| {
                // The panic comes before any assembly, so each of proptest's shrinking steps costs nothing.
                assert!(Stain::new(nodes.clone()).is_err(), "the assembler's fault");
                assemble::assemble_or_fallback(nodes, Tier::FULL, View::Presentation)
            },
            Some(guard),
        );
    })
    .expect_err("a renderer that panics on every graph passed the property");
    let message = failed
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| failed.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    for part in [
        "property failed: ",
        "the assembler's fault",
        "minimal case: ",
        "re-run with PROPTEST_RNG_SEED=",
    ] {
        assert!(
            message.contains(part),
            "a panic ahead of the property lost its report: no `{part}` in `{message}`"
        );
    }
}

#[test]
fn stain_always_renderable_a_panic_ahead_is_the_propertys_failure() {
    check_panic_ahead(caught);
}

negative_control!(
    stain_always_renderable_a_panic_ahead_is_the_propertys_failure,
    "an ahead pass that lets a panic unwind fails before the property runs, naming no seed and no case",
    expected = "a panic ahead of the property lost its report",
    check_panic_ahead(|form| form())
);

/// The fallback's fragment drawn: `colour`, bit for bit.
fn check_fallback_draw(colour: [f32; 3]) {
    let gpu = GpuHarness::new().expect("a GPU device");
    let fallback = assemble::fallback(Tier::FULL).unwrap_or_else(|e| panic!("{e}"));
    let got = draw(&gpu, &fallback).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        got.map(f32::to_bits),
        colour.map(f32::to_bits),
        "the fallback draws {got:?}, not its colour {colour:?}"
    );
}

#[test]
fn stain_always_renderable_the_fallback_draws_its_colour() {
    check_fallback_draw(fallback::linear());
}

negative_control!(
    stain_always_renderable_the_fallback_draws_its_colour,
    "the fallback is not black",
    expected = "the fallback draws",
    check_fallback_draw([0.0; 3])
);

/// Graphs built by typed edits lower, render and draw.
/// Every graph here is built and changed by the typed edits alone (`StainEdit` through `apply`), lowered, rendered
/// through the assembler's total entry point and drawn on the GPU:
/// - the colour node of a two-slot graph deleted, the draw is the greyscale of the brightness, under
///   Multiply (`white · B`) and under Replace-L (`OKLab(L = B, 0, 0)`);
/// - every one of the 64 sets of free nodes deleted from a full graph, one node at a time, each
///   state renders as a graph, never the fallback and never an error, and draws. This is
///   exhaustive over deletions and bounded; the random edit sequences are the implementer's property;
/// - 8 posts are taken into the chain and a 9th is refused; moving a post in the chain, and inserting
///   one, change the draw to the new order's;
/// - picking a source's field sets its out-port's subtype, vector for the shape `n`, and a source has no
///   in-port.
///
/// Exactness: the sample's values and the occupants' constants are exact in binary and every occupant is a product or
/// a swizzle, so a draw is compared with its mirror bit for bit. The one colour that goes through OKLab, Replace-L's
/// `OKLab(L = B, 0, 0)`, is compared in linear sRGB within the round-trip tolerance, read from
/// `fixtures/gates/oklab-roundtrip/gate.json` (provisional): an achromatic OKLab `(L, 0, 0)` is linear `L³` on
/// each channel, by Ottosson's matrices, whose rows from LMS sum to 1.
///
/// Every check takes its subject as an argument, and its negative control runs it on a wrong one.
mod editor_graph_renders {
    use std::collections::BTreeMap;
    use std::path::Path;

    use engine::contract::set_field::{Edit, RenderField};
    use engine::contract::stain::edit::{apply, Refusal, StainEdit};
    use engine::contract::stain::ports::{PortType, Subtype};
    use engine::stain::{NodeId, NodeKind, Occupant, StainGraph};
    use ledger::gen::prelude;
    use render::assemble::{self, AssembleError, Fragment, Rendered, Tier, View};
    use render::pipeline_cache::{block_layout, encode};
    use validation::gpu::{BindingKind, GpuHarness};
    use validation::negative_control;

    // ── The draw ─────────────────────────────────────────────────────────────────────────────────────────────────────

    /// The sample the entry fills: `n` and `ftle`.
    const N: [f32; 3] = [0.5, 0.25, 0.125];
    const FTLE: f32 = 0.75;

    const ENTRY: &str = r"
@fragment
fn shade_entry(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<u32> {
    var ctx: Ctx;
    ctx.frag_xy = pos.xy;
    ctx.sample.n = vec3<f32>(0.5, 0.25, 0.125);
    ctx.sample.ftle = 0.75;
    return vec4<u32>(bitcast<vec3<u32>>(shade(ctx)), 0u);
}
";

    /// `fragment` drawn: `shade`'s linear RGB at one pixel, each node's uniforms at their defaults; or why not.
    fn draw(gpu: &GpuHarness, fragment: &Fragment) -> Result<[f32; 3], String> {
        let source = fragment.source.clone() + ENTRY;
        let mut kinds = vec![BindingKind::Uniform];
        kinds.extend(fragment.uniforms.iter().map(|_| BindingKind::Uniform));
        let kernel = gpu
            .fragment(&source, "shade_entry", &[&kinds], 1, 1)
            .map_err(|e| e.to_string())?;
        let blocks: Vec<Vec<u32>> = fragment
            .uniforms
            .iter()
            .map(|block| {
                let (offsets, size) = block_layout(&block.uniforms);
                let mut bytes = vec![0u8; size as usize];
                for (u, &at) in block.uniforms.iter().zip(&offsets) {
                    let value = encode(u.ty, &u.default);
                    bytes[at as usize..at as usize + value.len()].copy_from_slice(&value);
                }
                bytes
                    .chunks(4)
                    .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
                    .collect()
            })
            .collect();
        let prelude_words = prelude::uniform_words(0);
        let mut group: Vec<&[u32]> = vec![&prelude_words];
        group.extend(blocks.iter().map(|w| &w[..]));
        let px = kernel.draw(&[&group]).map_err(|e| e.to_string())?;
        Ok([px[0][0], px[0][1], px[0][2]].map(f32::from_bits))
    }

    /// What renders a node list: the assembler's total entry point, or a control's stand-in.
    type Render = fn(Vec<assemble::Node>) -> Result<Rendered, AssembleError>;

    fn total(nodes: Vec<assemble::Node>) -> Result<Rendered, AssembleError> {
        assemble::assemble_or_fallback(nodes, Tier::FULL, View::Presentation)
    }

    /// `g` lowered and rendered through `render` as a graph: its fragment, never the fallback and never an error.
    fn rendered(g: &StainGraph, render: Render) -> Result<Fragment, String> {
        let stain = g
            .lower()
            .map_err(|e| format!("the graph does not lower: {e}"))?;
        let r =
            render(stain.nodes().to_vec()).map_err(|e| format!("a state did not render: {e}"))?;
        match r.invalid {
            Some(why) => Err(format!("a state rendered the fallback: {why}")),
            None => Ok(r.fragment),
        }
    }

    /// `g` rendered and drawn.
    fn colour_of(gpu: &GpuHarness, g: &StainGraph) -> [f32; 3] {
        let fragment = rendered(g, total).unwrap_or_else(|e| panic!("{e}"));
        draw(gpu, &fragment).unwrap_or_else(|e| panic!("a state did not draw: {e}"))
    }

    fn bits(c: [f32; 3]) -> [u32; 3] {
        c.map(f32::to_bits)
    }

    /// the round-trip tolerance, read from the gate's configuration.
    fn tolerance() -> f64 {
        let root = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
        let config = validation::gate::config(root, "oklab-roundtrip")
            .expect("the oklab-roundtrip gate config");
        config.threshold.value
    }

    // ── The edits ────────────────────────────────────────────────────────────────────────────────────────────────────

    const COMBINER: NodeId = NodeId(0);
    const OUT: NodeId = NodeId(1);

    /// `edit` applied to `g` where the editor accepts it; refused, `g` is as it was.
    fn edit(g: &mut StainGraph, edit: StainEdit) -> Result<(), Refusal> {
        let set = apply(g, &edit)?;
        match set.edit {
            Edit::Render(RenderField::StainGraph(next)) => *g = next,
            other => panic!("{edit:?} wrote something other than the stain graph: {other:?}"),
        }
        Ok(())
    }

    /// `edit`, which the editor must accept.
    fn must(g: &mut StainGraph, e: StainEdit) {
        if let Err(why) = edit(g, e.clone()) {
            panic!("{e:?} was refused: {why:?}");
        }
    }

    /// A node of `kind` holding `occupant` added by an edit: its id, the one the graph did not hold before.
    fn add(g: &mut StainGraph, kind: NodeKind, occupant: Occupant) -> NodeId {
        let before: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
        must(g, StainEdit::Add { kind, occupant });
        g.nodes()
            .map(|n| n.id)
            .find(|id| !before.contains(id))
            .expect("an accepted add adds a node")
    }

    fn wire(g: &mut StainGraph, from: NodeId, to: NodeId, port: u32) {
        must(g, StainEdit::Wire { from, to, port });
    }

    fn custom(text: &str) -> Occupant {
        Occupant::Custom(text.to_owned())
    }

    fn builtin(id: &str) -> Occupant {
        Occupant::Named(id.to_owned())
    }

    fn field(name: &str) -> Occupant {
        Occupant::Field(name.to_owned())
    }

    const COLOUR: &str = "fn colour(ctx: Ctx) -> vec3<f32> { return ctx.inputs[0].xyz; }";
    const BRIGHTNESS: &str = "fn brightness(ctx: Ctx) -> f32 { return ctx.inputs[0].x; }";
    const ROTATE: &str = "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb.yzx; }";
    const QUARTER_G: &str =
    "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * vec3<f32>(1.0, 0.25, 1.0); }";
    const HALVE_R: &str =
        "fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * vec3<f32>(0.5, 1.0, 1.0); }";
    /// A post with a field in after its colour.
    const MASK: &str = "// @input mask
fn post(ctx: Ctx, rgb: vec3<f32>) -> vec3<f32> { return rgb * ctx.inputs[0].x; }";

    /// A post's mirror, in f32.
    type Mirror = fn([f32; 3]) -> [f32; 3];

    fn rotate([r, g, b]: [f32; 3]) -> [f32; 3] {
        [g, b, r]
    }

    fn quarter_g([r, g, b]: [f32; 3]) -> [f32; 3] {
        [r, g * 0.25, b]
    }

    fn halve_r([r, g, b]: [f32; 3]) -> [f32; 3] {
        [r * 0.5, g, b]
    }

    // ── the colour node deleted, the output is the greyscale of the brightness ──────────────────────────

    /// The two-slot graph's free nodes.
    #[derive(Clone, Copy, Debug)]
    struct TwoSlot {
        colour: NodeId,
        brightness: NodeId,
    }

    /// A two-slot graph under `combiner`: a source of `n` into a colour, a source of `ftle` into a brightness.
    fn two_slot(combiner: &str) -> (StainGraph, TwoSlot) {
        let mut g = StainGraph::new();
        must(
            &mut g,
            StainEdit::Occupant {
                node: COMBINER,
                occupant: builtin(combiner),
            },
        );
        let n = add(&mut g, NodeKind::Source, field("n"));
        let ftle = add(&mut g, NodeKind::Source, field("ftle"));
        let colour = add(&mut g, NodeKind::Colour, custom(COLOUR));
        let brightness = add(&mut g, NodeKind::Brightness, custom(BRIGHTNESS));
        wire(&mut g, n, colour, 0);
        wire(&mut g, ftle, brightness, 0);
        wire(&mut g, colour, COMBINER, 0);
        wire(&mut g, brightness, COMBINER, 1);
        (g, TwoSlot { colour, brightness })
    }

    /// The node `which` picks deleted from the two-slot graph, under Multiply and under Replace-L: the node and its wires
    /// are gone, the graph still renders as a graph, and its draw, which was no grey, is the greyscale of the brightness
    /// `B = ftle` (colour_composition §4.1: `white · B`, and `OKLab(L = B, 0, 0)`, linear `B³`).
    fn check_delete(which: fn(TwoSlot) -> NodeId) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let tol = tolerance();
        for combiner in ["multiply", "replace_l"] {
            let (mut g, ids) = two_slot(combiner);
            let before = colour_of(&gpu, &g);
            assert!(
                before[0] != before[1],
                "{combiner}: the two-slot graph is already grey: {before:?}"
            );
            let gone = which(ids);
            must(&mut g, StainEdit::Delete { node: gone });
            assert!(g.node(gone).is_none(), "the deleted node is still there");
            assert!(
                g.wires().iter().all(|w| w.from != gone && w.to != gone),
                "a wire of the deleted node is still there"
            );
            let got = colour_of(&gpu, &g);
            let grey = match combiner {
                "multiply" => bits(got) == bits([FTLE; 3]),
                _ => got
                    .iter()
                    .all(|&x| (f64::from(x) - f64::from(FTLE).powi(3)).abs() <= tol),
            };
            assert!(
            grey,
            "{combiner}: with the node deleted shade() draws {got:?}, not the greyscale of the brightness {FTLE}"
        );
        }
    }

    #[test]
    fn delete_the_colour_node_gives_the_greyscale_of_the_brightness() {
        check_delete(|ids| ids.colour);
    }

    negative_control!(
        delete_the_colour_node_gives_the_greyscale_of_the_brightness,
        "the brightness deleted instead, the colour is drawn as it is, which is no grey",
        expected = "not the greyscale of the brightness",
        check_delete(|ids| ids.brightness)
    );

    // ── every state deletion reaches renders ─────────────────────────────────────────────────────────

    /// A full graph: a source of `n` into a colour, a source of `ftle` into a brightness and into the second post's
    /// field in, Multiply, and two posts. With it, its six free nodes.
    fn full() -> (StainGraph, Vec<NodeId>) {
        let (mut g, ids) = two_slot("multiply");
        let sources: Vec<NodeId> = g
            .nodes()
            .filter(|n| n.kind == NodeKind::Source)
            .map(|n| n.id)
            .collect();
        let ftle = *sources
            .iter()
            .find(|&&s| g.node(s).map(|n| &n.occupant) == Some(&field("ftle")))
            .expect("the ftle source");
        let first = add(&mut g, NodeKind::Post, custom(ROTATE));
        let second = add(&mut g, NodeKind::Post, custom(MASK));
        wire(&mut g, COMBINER, first, 0);
        wire(&mut g, first, second, 0);
        wire(&mut g, ftle, second, 1);
        wire(&mut g, second, OUT, 0);
        let free = [sources, vec![ids.colour, ids.brightness, first, second]].concat();
        (g, free)
    }

    /// From the full graph, every set of its six free nodes deleted, one node at a time: the fixed singletons refuse and
    /// leave the graph as it was (render_gui_spec §4, §7); every other deletion is taken; and each of the 64 states
    /// renders through `render` as a graph, its dangling in-ports None (§13), and draws a finite colour.
    fn check_every_deletion_renders(render: Render) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let (start, free) = full();
        assert_eq!(free.len(), 6);
        for fixed in [COMBINER, OUT] {
            let mut g = start.clone();
            assert!(
                edit(&mut g, StainEdit::Delete { node: fixed }).is_err(),
                "a fixed singleton was deleted"
            );
            assert_eq!(g, start, "a refused edit changed the graph");
        }
        let mut assembled: BTreeMap<String, Fragment> = BTreeMap::new();
        let mut drawn: BTreeMap<String, [f32; 3]> = BTreeMap::new();
        let mut state = |g: &StainGraph, what: &str| -> Fragment {
            let key = g
                .canonical()
                .unwrap_or_else(|e| panic!("{what}: no canonical form: {e}"))
                .text();
            if let Some(f) = assembled.get(&key) {
                return f.clone();
            }
            let f = rendered(g, render).unwrap_or_else(|e| panic!("{what}: {e}"));
            assembled.insert(key, f.clone());
            f
        };
        // Each set's graph is the graph of the set without its last node, with that node deleted: 63 deletions, each
        // state rendered where it is reached.
        let mut graphs: Vec<StainGraph> = vec![start.clone()];
        state(&start, "the full graph");
        for set in 1usize..(1 << free.len()) {
            let last = set.ilog2() as usize;
            let mut g = graphs[set & !(1 << last)].clone();
            must(&mut g, StainEdit::Delete { node: free[last] });
            let fragment = state(&g, &format!("set {set:06b}, node {} deleted", free[last].0));
            graphs.push(g);
            let colour = match drawn.get(&fragment.source) {
                Some(&c) => c,
                None => {
                    let c = draw(&gpu, &fragment)
                        .unwrap_or_else(|e| panic!("set {set:06b}: the state did not draw: {e}"));
                    drawn.insert(fragment.source.clone(), c);
                    c
                }
            };
            assert!(
                colour.iter().all(|x| x.is_finite()),
                "set {set:06b}: the state draws {colour:?}"
            );
        }
        let states = graphs.len();
        // The full graph and the graph with every free node deleted are different pictures: the count below is no
        // count of one state seen 64 times.
        assert!(
            drawn.len() > 1,
            "every deletion draws one fragment: nothing was deleted"
        );
        eprintln!(
        "every_deletion_renders: {states} states, {} distinct canonical forms assembled, {} distinct \
         fragments drawn",
        assembled.len(),
        drawn.len()
    );
    }

    #[test]
    fn every_deletion_renders() {
        check_every_deletion_renders(total);
    }

    negative_control!(
    every_deletion_renders,
    "a renderer with no identity for a dangling in-port refuses the states that have one, which then do not render",
    expected = "a state did not render",
    check_every_deletion_renders(|nodes| {
        if nodes.iter().any(|n| n.kind != assemble::Kind::Combiner && n.inputs.contains(&None)) {
            return Err(AssembleError::Occupant(
                "the control's renderer takes no dangling in-port".into(),
            ));
        }
        let stain = assemble::Stain::new(nodes)?;
        Ok(Rendered {
            fragment: assemble::assemble(&stain, Tier::FULL)?,
            invalid: None,
        })
    })
);

    // ── at most 8 posts, in declaration order, with insert and reorder ──────────────────────────────────

    /// A colour of `n` through the pass-through combiner: the graph a chain is built on.
    fn chain_base() -> StainGraph {
        let mut g = StainGraph::new();
        let n = add(&mut g, NodeKind::Source, field("n"));
        let colour = add(&mut g, NodeKind::Colour, custom(COLOUR));
        wire(&mut g, n, colour, 0);
        wire(&mut g, colour, COMBINER, 0);
        g
    }

    /// A post holding `occupant` appended to the live chain by three edits: added, fed by what `OUT` read, and read by
    /// `OUT`. Refused at any of them, the graph is as that edit found it.
    fn push_post(g: &mut StainGraph, occupant: Occupant) -> Result<NodeId, Refusal> {
        let tail = g
            .wires()
            .iter()
            .find(|w| w.to == OUT && w.port == 0)
            .map(|w| w.from)
            .expect("OUT reads the chain");
        let before: Vec<NodeId> = g.nodes().map(|n| n.id).collect();
        edit(
            g,
            StainEdit::Add {
                kind: NodeKind::Post,
                occupant,
            },
        )?;
        let post = g
            .nodes()
            .map(|n| n.id)
            .find(|id| !before.contains(id))
            .expect("an accepted add adds a node");
        edit(
            g,
            StainEdit::Wire {
                from: tail,
                to: post,
                port: 0,
            },
        )?;
        edit(
            g,
            StainEdit::Wire {
                from: post,
                to: OUT,
                port: 0,
            },
        )?;
        Ok(post)
    }

    /// Posts appended to the chain one at a time, `last` of them: each before the last is taken, the chain growing by
    /// one; the last is refused, the chain stays at 8 (colour_composition §4.2: "Bounded at ≤ 8"), and the graph still
    /// renders, its draw the 8 posts in order.
    fn check_bound(last: usize) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let mut g = chain_base();
        let mut want = N;
        for k in 1..last {
            let (occupant, mirror): (&str, Mirror) = match k % 3 {
                0 => (ROTATE, rotate),
                1 => (QUARTER_G, quarter_g),
                _ => (HALVE_R, halve_r),
            };
            if let Err(why) = push_post(&mut g, custom(occupant)) {
                panic!("post {k} of the chain is refused: {why:?}");
            }
            want = mirror(want);
            assert_eq!(g.chain().len(), k, "the chain after post {k}");
        }
        let taken = push_post(&mut g, custom(ROTATE));
        assert!(
            taken.is_err(),
            "post {last} of the chain was not refused: the chain holds {}",
            g.chain().len()
        );
        assert_eq!(g.chain().len(), 8, "the chain after the refusal");
        let got = colour_of(&gpu, &g);
        assert_eq!(
            bits(got),
            bits(want),
            "the 8-post chain draws {got:?}, not its posts in declaration order, {want:?}"
        );
    }

    #[test]
    fn post_chain_takes_eight_posts_and_refuses_a_ninth() {
        check_bound(9);
    }

    negative_control!(
        post_chain_takes_eight_posts_and_refuses_a_ninth,
        "the 8th post is within the bound, and is taken",
        expected = "post 8 of the chain was not refused",
        check_bound(8)
    );

    /// A chain of two posts, rotate then quarter-G; the second moved to `position`; then a third, halve-R, inserted
    /// between the two. With `position` 0 the chain reads quarter-G, rotate, and then quarter-G, halve-R, rotate: each
    /// draw is its chain's posts in order, so the reorder and the insert change the output accordingly.
    fn check_reorder(position: u32) {
        let gpu = GpuHarness::new().expect("a GPU device");
        let mut g = chain_base();
        let first = push_post(&mut g, custom(ROTATE)).expect("the first post");
        let second = push_post(&mut g, custom(QUARTER_G)).expect("the second post");
        assert_eq!(g.chain(), [first, second]);
        let before = colour_of(&gpu, &g);
        assert_eq!(
            bits(before),
            bits(quarter_g(rotate(N))),
            "two posts draw {before:?}, not rotate then quarter-G"
        );

        // A move to the post's own place may be taken or refused; either way the chain is what it was.
        let _ = edit(
            &mut g,
            StainEdit::Reorder {
                post: second,
                position,
            },
        );
        let got = colour_of(&gpu, &g);
        let want = rotate(quarter_g(N));
        assert_ne!(bits(want), bits(before), "the two posts commute");
        assert_eq!(
        bits(got),
        bits(want),
        "the second post moved to the front: the chain draws {got:?}; reordering did not change the output \
         accordingly, to {want:?}"
    );
        assert_eq!(g.chain(), [second, first]);

        let third = add(&mut g, NodeKind::Post, custom(HALVE_R));
        wire(&mut g, second, third, 0);
        wire(&mut g, third, first, 0);
        assert_eq!(g.chain(), [second, third, first]);
        let got = colour_of(&gpu, &g);
        let want = rotate(halve_r(quarter_g(N)));
        assert_eq!(
            bits(got),
            bits(want),
            "a post inserted mid-chain: the chain draws {got:?}, not {want:?}"
        );
    }

    #[test]
    fn post_chain_reorder_and_insert_change_the_output() {
        check_reorder(0);
    }

    negative_control!(
        post_chain_reorder_and_insert_change_the_output,
        "a post moved to its own place leaves the chain, and the output, as they were",
        expected = "reordering did not change the output accordingly",
        check_reorder(1)
    );

    // ── a source's one param, its field, sets its out-port's subtype ────────────────────────────────────

    /// A source whose field is picked, each of `cases` in turn: it has no in-port (render_gui_spec §3.1) and one `field`
    /// out-port, whose subtype is the picked field's (§5), and the in-port of the colour it feeds reads the same.
    fn check_picking(cases: &[(&str, Subtype)]) {
        let mut g = StainGraph::new();
        let source = add(&mut g, NodeKind::Source, field("diffusion"));
        let colour = add(&mut g, NodeKind::Colour, custom(COLOUR));
        wire(&mut g, source, colour, 0);
        for (name, want) in cases {
            must(
                &mut g,
                StainEdit::Occupant {
                    node: source,
                    occupant: field(name),
                },
            );
            let ports = g.ports_of(source).unwrap_or_else(|e| panic!("{e}"));
            assert!(ports.inputs.is_empty(), "a source keeps no input");
            assert_eq!(ports.outputs.len(), 1, "a source has one out-port");
            assert_eq!(ports.outputs[0].ty, PortType::Field);
            assert_eq!(
                ports.outputs[0].subtype.as_ref(),
                Some(want),
                "picking `{name}` does not set the out-port's subtype"
            );
            let fed = g.ports_of(colour).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(
                fed.inputs[0].subtype.as_ref(),
                Some(want),
                "the colour's in-port does not read `{name}`'s subtype"
            );
        }
    }

    #[test]
    fn picking_a_vector_field_sets_the_out_port_subtype() {
        check_picking(&[
            ("n", Subtype::Vector),
            ("ftle", Subtype::Scalar),
            ("n", Subtype::Vector),
        ]);
        // The picked vector field is carried whole: a colour of its three lanes draws them.
        let gpu = GpuHarness::new().expect("a GPU device");
        let got = colour_of(&gpu, &chain_base());
        assert_eq!(bits(got), bits(N), "a source of `n` draws {got:?}");
    }

    negative_control!(
        picking_a_vector_field_sets_the_out_port_subtype,
        "a scalar field picked is no vector",
        expected = "picking `ftle` does not set the out-port's subtype",
        check_picking(&[("ftle", Subtype::Vector)])
    );
}
