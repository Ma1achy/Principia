//! The fragment snippets `cargo xtask build-kernel` emits from the translation (R-116; REQ-COL-006, REQ-SYS-085): the
//! decode, the descriptor, the encode and the shape map of `crates/kernel/src/stage/fragment.rs`, each compiled from the
//! one Rust source by rust-gpu to SPIR-V and read back by naga, then lifted out of the kernel's module into a WGSL
//! snippet the fragment assembler places. Nothing in a snippet is written by hand: its body is naga's translation of
//! the entry point's, and its glue only moves values in and out of the body's words at the offsets of the ledger's
//! layout table (`ledger::fragment`), the table the kernel's constants are generated from.
//!
//! **The lift** ([`lift`]). The module is cut to the one entry point (naga's `compact`), whose wrapper calls the body;
//! the body becomes a plain function of its words, `<prefix>_body(words_in: <prefix>_words) -> <prefix>_words`: the
//! entry point's sized storage array becomes the function's argument, copied into a local the body reads and writes and
//! returns (`localise`), so the snippet keeps no global state and stores to no global; its uniform, where it has one,
//! keeps its type and is rebound at the fragment's [`DECODE_UNIFORMS`] group and binding; and every type takes a name
//! under the prefix (the words' struct `<prefix>_words`, its array the member `w`), so snippets placed side by side, and
//! the shader around them, share no name.
//!
//! **The files** ([`snippets`]): `crates/render/wgsl/decode.wgsl` (one section per chart the DECODE preset draws, each
//! defining `frag_decode(uv)`, the descriptor's section, `frag_describe`, and the free decode's, `frag_decode_free(z)`,
//! the ROUNDTRIP preset's second `D`), `crates/render/wgsl/encode.wgsl`
//! (`frag_encode`) and `crates/ledger/wgsl/shape.wgsl` (`shape(r, m)`, the read side's shape map). They are checked in,
//! so the render and ledger crates build without rust-gpu, and [`check`] fails the build when one differs from its
//! translation: a hand edit, or a kernel change not re-emitted (`cargo xtask build-kernel --bless` writes them).

use std::fmt::Write as _;
use std::path::Path;

use ledger::fragment;

use naga::{
    AddressSpace, Block, Expression, Function, FunctionArgument, FunctionResult, GlobalVariable,
    Handle, LocalVariable, Module, ResourceBinding, Statement, Type, TypeInner,
};

/// The fragment's decode uniform, the decode stage's `DecodeUniforms`: group 2 (the context's group) and binding 3,
/// past the context's uniforms, the per-quad frames and the chart classification (`render::bind`). Applied per R-369:
/// a harness binding in the harness's own group, as the per-quad frames are.
pub const DECODE_UNIFORMS: (u32, u32) = (2, 3);

/// The decode snippets' file, relative to the workspace root.
pub const DECODE_FILE: &str = "crates/render/wgsl/decode.wgsl";
/// The encode snippet's file.
pub const ENCODE_FILE: &str = "crates/render/wgsl/encode.wgsl";
/// The projection snippets' file: one section per chart the projection reads.
pub const PROJECT_FILE: &str = "crates/render/wgsl/project.wgsl";
/// The shape map's file, which the read side's generator includes (`ledger::gen::read`).
pub const SHAPE_FILE: &str = "crates/ledger/wgsl/shape.wgsl";

/// The charts the fragment decodes, each `(section, entry point)`: the M2 charts of lowering's appendix
/// (REQ-RENDER-027), under the default links.
pub const DECODE_CHARTS: [(&str, &str); 11] = [
    ("latent", "stage_fragment_decode_latent_defaults"),
    (
        "shape_sphere",
        "stage_fragment_decode_shape_sphere_defaults",
    ),
    (
        "invariant_le",
        "stage_fragment_decode_invariant_le_defaults",
    ),
    (
        "invariant_lk",
        "stage_fragment_decode_invariant_lk_defaults",
    ),
    (
        "mass_simplex",
        "stage_fragment_decode_mass_simplex_defaults",
    ),
    (
        "euclid_plane",
        "stage_fragment_decode_euclid_plane_defaults",
    ),
    (
        "burrau_theta_k",
        "stage_fragment_decode_burrau_theta_k_defaults",
    ),
    ("third_body", "stage_fragment_decode_third_body_defaults"),
    ("jacobi_ac", "stage_fragment_decode_jacobi_ac_defaults"),
    (
        "suvakov_plane",
        "stage_fragment_decode_suvakov_plane_defaults",
    ),
    (
        "burrau_lattice",
        "stage_fragment_decode_burrau_lattice_defaults",
    ),
];

/// The charts the fragment projects onto, each `(section, entry point)`: the charts that have an inverse.
pub const PROJECT_CHARTS: [(&str, &str); 5] = [
    ("latent", "stage_fragment_project_latent_defaults"),
    (
        "shape_sphere",
        "stage_fragment_project_shape_sphere_defaults",
    ),
    (
        "invariant_le",
        "stage_fragment_project_invariant_le_defaults",
    ),
    (
        "invariant_lk",
        "stage_fragment_project_invariant_lk_defaults",
    ),
    (
        "mass_simplex",
        "stage_fragment_project_mass_simplex_defaults",
    ),
];

/// Every snippet file's first lines.
pub fn header(what: &str) -> String {
    format!(
        "// GENERATED by `cargo xtask build-kernel` (xtask/src/fragment_wgsl.rs): {what}, translated from the one Rust\n\
         // source, crates/kernel/src/stage/fragment.rs, through rust-gpu → SPIR-V → naga (R-116). Never edit it by hand:\n\
         // build-kernel fails when it differs from the translation; `cargo xtask build-kernel --bless` re-emits it.\n"
    )
}

/// `entry`'s body lifted out of `module` as WGSL under `prefix` (the module's note): `<prefix>_body(words_in)`, its words
/// the struct `<prefix>_words` (array member `w`), its uniform, if any, `<prefix>_uniforms` at [`DECODE_UNIFORMS`], each
/// function it calls `<prefix>_f<k>`.
pub fn lift(module: &Module, entry: &str, prefix: &str) -> Result<String, String> {
    let mut m = module.clone();
    let at = m
        .entry_points
        .iter()
        .position(|e| e.name.replace("::", "_") == entry)
        .ok_or_else(|| format!("the kernel's module has no entry point `{entry}`"))?;
    let kept = m.entry_points.swap_remove(at);
    m.entry_points.clear();
    m.entry_points.push(kept);
    naga::compact::compact(&mut m, naga::compact::KeepUnused::No);
    let ep = m
        .entry_points
        .pop()
        .ok_or("compaction dropped the entry point")?;
    let body = ep
        .function
        .body
        .iter()
        .find_map(|s| match s {
            Statement::Call { function, .. } => Some(*function),
            _ => None,
        })
        .ok_or_else(|| format!("`{entry}`'s wrapper calls no body"))?;
    if !ep.function.arguments.is_empty() {
        return Err(format!(
            "`{entry}` takes arguments: a fragment export reads only its words and uniform"
        ));
    }
    let mut words = None;
    let mut kept = naga::Arena::new();
    let mut moved = std::collections::HashMap::new();
    for (h, g) in m.global_variables.iter() {
        match g.space {
            AddressSpace::Storage { .. } if words.is_none() => words = Some((h, g.ty)),
            AddressSpace::Storage { .. } => {
                return Err(format!(
                    "`{entry}` has two storage arrays: a fragment export has one, its words"
                ))
            }
            AddressSpace::Uniform => {
                let mut g = g.clone();
                g.binding = Some(ResourceBinding {
                    group: DECODE_UNIFORMS.0,
                    binding: DECODE_UNIFORMS.1,
                });
                g.name = Some(format!("{prefix}_uniforms"));
                moved.insert(h, kept.append(g, naga::Span::UNDEFINED));
            }
            other => {
                return Err(format!(
                    "`{entry}` reads a global in {other:?}: a fragment export reads only its words and uniform"
                ))
            }
        }
    }
    let (words, words_ty) =
        words.ok_or_else(|| format!("`{entry}` has no storage array, its words"))?;
    // Every other function the body calls is named under the prefix too: ROUNDTRIP places two sections in one module,
    // and naga's default names (`function_`, …) would collide there.
    let helpers: Vec<_> = m
        .functions
        .iter()
        .map(|(h, _)| h)
        .filter(|&h| h != body)
        .collect();
    for (k, h) in helpers.into_iter().enumerate() {
        m.functions.get_mut(h).name = Some(format!("{prefix}_f{k}"));
    }
    let f = m.functions.get_mut(body);
    f.name = Some(format!("{prefix}_body"));
    localise(f, words, words_ty, &moved);
    m.global_variables = kept;
    let handles: Vec<_> = m.types.iter().map(|(h, _)| h).collect();
    for (k, h) in handles.into_iter().enumerate() {
        let mut ty: Type = m.types[h].clone();
        ty.name = Some(format!("{prefix}_t{k}"));
        if h == words_ty {
            ty.name = Some(format!("{prefix}_words"));
            if let TypeInner::Struct { members, .. } = &mut ty.inner {
                if let [only] = members.as_mut_slice() {
                    only.name = Some("w".to_owned());
                }
            }
        }
        m.types.replace(h, ty);
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&m)
    .map_err(|e| format!("naga rejected `{entry}`'s lifted body: {e:?}"))?;
    naga::back::wgsl::write_string(&m, &info, naga::back::wgsl::WriterFlags::empty())
        .map_err(|e| format!("naga could not write `{entry}`'s lifted body: {e}"))
}

/// Makes the body `f` a function of its words: `words_in` its argument, copied into a local `words` that every access
/// of the global `words` now reads and writes, and returned at each `return`, so the lifted body stores to no global
/// (REQ-RENDER-001: the read side emits no setter). Each other global the body reads, its uniform, is `moved` to its
/// handle in the cut arena.
fn localise(
    f: &mut Function,
    words: Handle<GlobalVariable>,
    ty: Handle<Type>,
    moved: &std::collections::HashMap<Handle<GlobalVariable>, Handle<GlobalVariable>>,
) {
    let span = naga::Span::UNDEFINED;
    let local = f.local_variables.append(
        LocalVariable {
            name: Some("words".to_owned()),
            ty,
            init: None,
        },
        span,
    );
    for (_, e) in f.expressions.iter_mut() {
        if let Expression::GlobalVariable(g) = *e {
            // `lift` admits only the words and the uniform, so a global not moved is the words.
            *e = match moved.get(&g) {
                Some(&to) => Expression::GlobalVariable(to),
                None => {
                    debug_assert_eq!(g, words, "a global neither moved nor the words");
                    Expression::LocalVariable(local)
                }
            };
        }
    }
    let pointer = f.expressions.append(Expression::LocalVariable(local), span);
    f.arguments.push(FunctionArgument {
        name: Some("words_in".to_owned()),
        ty,
        binding: None,
    });
    let argument = f.expressions.append(Expression::FunctionArgument(0), span);
    let mut body = std::mem::take(&mut f.body);
    returning(&mut body, &mut f.expressions, pointer);
    let mut start = Block::from_vec(vec![Statement::Store {
        pointer,
        value: argument,
    }]);
    start.append(&mut body);
    f.body = start;
    f.result = Some(FunctionResult { ty, binding: None });
}

/// Each `return` in `block`, at any depth, made `return words;`: a load of `pointer`, emitted just before it.
fn returning(
    block: &mut Block,
    expressions: &mut naga::Arena<Expression>,
    pointer: Handle<Expression>,
) {
    let old = std::mem::take(block);
    for (statement, span) in old.span_into_iter() {
        match statement {
            Statement::Return { value: None } => {
                let load = expressions.append(Expression::Load { pointer }, span);
                block.push(
                    Statement::Emit(naga::Range::new_from_bounds(load, load)),
                    span,
                );
                block.push(Statement::Return { value: Some(load) }, span);
            }
            Statement::Block(mut b) => {
                returning(&mut b, expressions, pointer);
                block.push(Statement::Block(b), span);
            }
            Statement::If {
                condition,
                mut accept,
                mut reject,
            } => {
                returning(&mut accept, expressions, pointer);
                returning(&mut reject, expressions, pointer);
                block.push(
                    Statement::If {
                        condition,
                        accept,
                        reject,
                    },
                    span,
                );
            }
            Statement::Switch {
                selector,
                mut cases,
            } => {
                for c in &mut cases {
                    returning(&mut c.body, expressions, pointer);
                }
                block.push(Statement::Switch { selector, cases }, span);
            }
            Statement::Loop {
                mut body,
                continuing,
                break_if,
            } => {
                returning(&mut body, expressions, pointer);
                block.push(
                    Statement::Loop {
                        body,
                        continuing,
                        break_if,
                    },
                    span,
                );
            }
            other => block.push(other, span),
        }
    }
}

/// The WGSL reading word `at` of `words` as an f32.
fn f(words: &str, at: usize) -> String {
    format!("bitcast<f32>({words}.w[{at}])")
}

/// The WGSL reading the fifteen `(m, r, p)` words from `at` of `words` into `out`'s `m`, `r` and `p`.
fn read_ic(out: &mut String, var: &str, words: &str, at: usize) {
    let _ = writeln!(
        out,
        "    {var}.m = vec3<f32>({}, {}, {});",
        f(words, at),
        f(words, at + 1),
        f(words, at + 2)
    );
    for b in 0..3 {
        let _ = writeln!(
            out,
            "    {var}.r[{b}] = vec2<f32>({}, {});",
            f(words, at + 3 + 2 * b),
            f(words, at + 4 + 2 * b)
        );
    }
    for b in 0..3 {
        let _ = writeln!(
            out,
            "    {var}.p[{b}] = vec2<f32>({}, {});",
            f(words, at + 9 + 2 * b),
            f(words, at + 10 + 2 * b)
        );
    }
}

/// The WGSL writing `(m, r, p)` into the fifteen words from `at` of `words`.
fn write_ic(out: &mut String, words: &str, at: usize) {
    for (k, v) in ["m.x", "m.y", "m.z"].iter().enumerate() {
        let _ = writeln!(out, "    {words}.w[{}] = bitcast<u32>({v});", at + k);
    }
    for b in 0..3 {
        let _ = writeln!(
            out,
            "    {words}.w[{}] = bitcast<u32>(r[{b}].x);",
            at + 3 + 2 * b
        );
        let _ = writeln!(
            out,
            "    {words}.w[{}] = bitcast<u32>(r[{b}].y);",
            at + 4 + 2 * b
        );
    }
    for b in 0..3 {
        let _ = writeln!(
            out,
            "    {words}.w[{}] = bitcast<u32>(p[{b}].x);",
            at + 9 + 2 * b
        );
        let _ = writeln!(
            out,
            "    {words}.w[{}] = bitcast<u32>(p[{b}].y);",
            at + 10 + 2 * b
        );
    }
}

/// The descriptor's twelve fields, in the generated `ICDescriptor`'s order (kernel `stage::fragment::write_fields`).
pub const DESCRIPTOR_FIELDS: [&str; 12] = [
    "m0",
    "m1",
    "m2",
    "q_mass",
    "rho_mag",
    "lambda_mag",
    "rho_ratio",
    "rho_angle",
    "K_0",
    "V_0",
    "virial_ratio",
    "r_min_pair_0",
];

/// The WGSL reading the twelve descriptor words from `at` of `words` into `var`, each field as its stored bits, so a
/// caller tests a pole value on its bits (R-436).
fn read_descriptor(out: &mut String, var: &str, words: &str, at: usize) {
    for (k, name) in DESCRIPTOR_FIELDS.iter().enumerate() {
        let _ = writeln!(out, "    {var}.{name} = {words}.w[{}];", at + k);
    }
}

/// The structs the decode's sections return: the decode stage's offsets (kernel `stage::fragment`).
const DECODE_TYPES: &str = "
// The descriptor's twelve fields as the fragment decode stores them, each its f32 bits, so a caller tests a pole
// value on its bits before any arithmetic (R-436).
struct FragDescriptor {
    m0: u32,
    m1: u32,
    m2: u32,
    q_mass: u32,
    rho_mag: u32,
    lambda_mag: u32,
    rho_ratio: u32,
    rho_angle: u32,
    K_0: u32,
    V_0: u32,
    virial_ratio: u32,
    r_min_pair_0: u32,
}

// One sample's fragment decode (colour_composition §3, \"Fragment-side recompute\"; REQ-COL-057): `z`, the chart's Φ
// output, the 8-D latent where `z_latent` (the latent chart) and the latent blocks the chart carries otherwise; the
// canonical (m, r, p); the descriptor; the DEGENERATE tag word (0 none); and whether the chart's decode lands on C's
// section (every chart's but the shape sphere's, R-544).
struct FragDecode {
    z: array<f32, 8>,
    z_latent: bool,
    m: vec3<f32>,
    r: array<vec2<f32>, 3>,
    p: array<vec2<f32>, 3>,
    d: FragDescriptor,
    tag: u32,
    on_section: bool,
}
";

/// A chart's decode section's glue: `frag_decode(uv)`, the body run on `uv`.
fn decode_glue(prefix: &str) -> String {
    let l = fragment::decode();
    let mut out = format!(
        "\n// The fragment decode at the chart point `uv`: the pixel's `ctx.chart.slice_uv` for a view of the pixel, the\n\
         // sample's tile centre for a comparison against the payload (colour_composition §3).\n\
         fn frag_decode(uv: vec2<f32>) -> FragDecode {{\n    \
         var wi: {prefix}_words;\n    \
         wi.w[{uv}] = bitcast<u32>(uv.x);\n    \
         wi.w[{v}] = bitcast<u32>(uv.y);\n    \
         let wo = {prefix}_body(wi);\n    \
         var o: FragDecode;\n",
        uv = l.at("UV"),
        v = l.at("UV") + 1,
    );
    for k in 0..8 {
        let _ = writeln!(out, "    o.z[{k}] = {};", f("wo", l.at("Z") + k));
    }
    let _ = writeln!(out, "    o.z_latent = wo.w[{}] != 0u;", l.at("Z_LATENT"));
    read_ic(&mut out, "o", "wo", l.at("IC"));
    read_descriptor(&mut out, "o.d", "wo", l.at("DESCRIPTOR"));
    let _ = write!(
        out,
        "    o.tag = wo.w[{}];\n    o.on_section = wo.w[{}] != 0u;\n    return o;\n}}\n",
        l.at("TAG"),
        l.at("ON_SECTION")
    );
    out
}

/// The opening of a glue function taking the state `(m, r, p)`: `wi`, the body's words, holding it.
fn state_in(out: &mut String, prefix: &str, ic: usize) {
    let _ = writeln!(out, "    var wi: {prefix}_words;");
    write_ic(out, "wi", ic);
    let _ = writeln!(out, "    let wo = {prefix}_body(wi);");
}

/// The descriptor section's glue: `frag_describe(m, r, p)`.
fn describe_glue(prefix: &str) -> String {
    let mut out = String::from(
        "\n// The fragment decode's descriptor alone on the state (m, r, p): its producers' pole selects (R-436).\n\
         fn frag_describe(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> FragDescriptor {\n",
    );
    let l = fragment::describe();
    state_in(&mut out, prefix, l.at("IC"));
    out.push_str("    var o: FragDescriptor;\n");
    read_descriptor(&mut out, "o", "wo", l.at("DESCRIPTOR"));
    out.push_str("    return o;\n}\n");
    out
}

/// The encode's glue: `FragCanonical`, `FragEncoded` and `frag_encode(m, r, p)`.
fn encode_glue(prefix: &str) -> String {
    let mut out = String::from(
        "\n// C's canonical (m, r, p), the state the encode's z decodes to (inverse-encode Part 1, T3).\n\
         struct FragCanonical {\n    m: vec3<f32>,\n    r: array<vec2<f32>, 3>,\n    p: array<vec2<f32>, 3>,\n}\n\n\
         // One state's encode under the default links (kernel stage::encode's words): z, α, β, λ and the notices word\n\
         // (bit 0 the coincident inner pair, bits 8 to 15 the clamped controls); and C's canonical state.\n\
         struct FragEncoded {\n    z: array<f32, 8>,\n    alpha: f32,\n    beta: f32,\n    lambda: f32,\n    notices: u32,\n    canonical: FragCanonical,\n}\n\n\
         // The fragment encode of the state (m, r, p).\n\
         fn frag_encode(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> FragEncoded {\n",
    );
    let l = fragment::encode();
    let at = l.at("OUT");
    state_in(&mut out, prefix, l.at("IC"));
    out.push_str("    var o: FragEncoded;\n");
    for k in 0..8 {
        let _ = writeln!(out, "    o.z[{k}] = {};", f("wo", at + k));
    }
    let _ = writeln!(
        out,
        "    o.alpha = {};\n    o.beta = {};\n    o.lambda = {};\n    o.notices = wo.w[{}];",
        f("wo", at + 8),
        f("wo", at + 9),
        f("wo", at + 10),
        at + 11
    );
    read_ic(&mut out, "o.canonical", "wo", l.at("CANON"));
    out.push_str("    return o;\n}\n");
    out
}

/// The projection's result: the chart point, and whether the state leaves the chart (state map SM5).
const PROJECT_TYPES: &str = "
// One state's projection onto the chart (kernel encode::project, the one projection): the chart point `(u, v)`, NaN
// where a shown axis places nothing, and whether the state leaves the chart.
struct FragProject {
    point: vec2<f32>,
    leaves: bool,
}
";

/// A chart's projection section's glue: `frag_project(m, r, p)`.
fn project_glue(prefix: &str) -> String {
    let l = fragment::project();
    let mut out = String::from(
        "\n// The fragment projection of the state (m, r, p) onto this chart, under the default links.\n\
         fn frag_project(m: vec3<f32>, r: array<vec2<f32>, 3>, p: array<vec2<f32>, 3>) -> FragProject {\n",
    );
    state_in(&mut out, prefix, l.at("IC"));
    let at = l.at("POINT");
    let _ = write!(
        out,
        "    var o: FragProject;\n    o.point = vec2<f32>({}, {});\n    o.leaves = wo.w[{}] != 0u;\n    return o;\n}}\n",
        f("wo", at),
        f("wo", at + 1),
        l.at("LEAVES")
    );
    out
}

/// The shape map's glue: `shape(r, m)`, the read side's signature.
fn shape_glue(prefix: &str) -> String {
    let mut out = format!(
        "\n// The shape-sphere point n of the configuration r with masses m (the read side's shape map).\n\
         fn shape(r: array<vec2<f32>, 3>, m: vec3<f32>) -> vec3<f32> {{\n    var wi: {prefix}_words;\n"
    );
    let l = fragment::shape();
    let (r_at, m_at, n_at) = (l.at("R"), l.at("M"), l.at("N"));
    for b in 0..3 {
        let _ = writeln!(out, "    wi.w[{}] = bitcast<u32>(r[{b}].x);", r_at + 2 * b);
        let _ = writeln!(
            out,
            "    wi.w[{}] = bitcast<u32>(r[{b}].y);",
            r_at + 2 * b + 1
        );
    }
    for (k, c) in ["x", "y", "z"].iter().enumerate() {
        let _ = writeln!(out, "    wi.w[{}] = bitcast<u32>(m.{c});", m_at + k);
    }
    let _ = writeln!(
        out,
        "    let wo = {prefix}_body(wi);\n    return vec3<f32>({}, {}, {});\n}}",
        f("wo", n_at),
        f("wo", n_at + 1),
        f("wo", n_at + 2)
    );
    out
}

/// The free decode's glue: `FragFree` and `frag_decode_free(z)`, the shared decoder on a latent `z`.
fn free_glue(prefix: &str) -> String {
    let mut out = format!(
        "\n// One free decode (kernel stage::fragment::decode_free): the canonical (m, r, p) of a latent z and the\n\
         // DEGENERATE tag word (0 none).\n\
         struct FragFree {{\n    m: vec3<f32>,\n    r: array<vec2<f32>, 3>,\n    p: array<vec2<f32>, 3>,\n    tag: u32,\n}}\n\n\
         // The free decode of the latent z under the default links: the ROUNDTRIP preset's second D, of the encode's z.\n\
         fn frag_decode_free(z: array<f32, 8>) -> FragFree {{\n    var wi: {prefix}_words;\n"
    );
    let l = fragment::free();
    for k in 0..8 {
        let _ = writeln!(out, "    wi.w[{}] = bitcast<u32>(z[{k}]);", l.at("Z") + k);
    }
    let _ = writeln!(out, "    let wo = {prefix}_body(wi);\n    var o: FragFree;");
    read_ic(&mut out, "o", "wo", l.at("IC"));
    let _ = write!(
        out,
        "    o.tag = wo.w[{}];\n    return o;\n}}\n",
        l.at("TAG")
    );
    out
}

/// The opening line of section `name` in `decode.wgsl`.
pub fn section_start(name: &str) -> String {
    format!("// ── section {name} ──")
}

/// The closing line of section `name`.
pub fn section_end(name: &str) -> String {
    format!("// ── end {name} ──")
}

/// The three snippet files, each `(path relative to the workspace root, text)`, from the kernel's SPIR-V `spv`.
pub fn snippets(spv: &[u8]) -> Result<Vec<(&'static str, String)>, String> {
    let module = naga::front::spv::parse_u8_slice(spv, &naga::front::spv::Options::default())
        .map_err(|e| format!("naga could not read the SPIR-V: {e}"))?;
    let mut decode = header("the fragment decode, one section per chart, and its descriptor");
    decode.push_str(&format!(
        "\n{}\n{DECODE_TYPES}{}\n",
        section_start("types"),
        section_end("types")
    ));
    for (name, entry) in DECODE_CHARTS {
        let prefix = format!("fd_{name}");
        let _ = write!(
            decode,
            "\n{}\n{}{}{}\n",
            section_start(name),
            lift(&module, entry, &prefix)?,
            decode_glue(&prefix),
            section_end(name)
        );
    }
    let _ = write!(
        decode,
        "\n{}\n{}{}{}\n",
        section_start("describe"),
        lift(&module, "stage_fragment_describe", "fd_describe")?,
        describe_glue("fd_describe"),
        section_end("describe")
    );
    let _ = write!(
        decode,
        "\n{}\n{}{}{}\n",
        section_start("free"),
        lift(&module, "stage_fragment_decode_free", "fd_free")?,
        free_glue("fd_free"),
        section_end("free")
    );
    let encode = format!(
        "{}\n{}{}",
        header("the fragment encode"),
        lift(&module, "stage_fragment_encode", "fe")?,
        encode_glue("fe")
    );
    let mut project = header("the fragment projection, one section per chart");
    project.push_str(&format!(
        "\n{}\n{PROJECT_TYPES}{}\n",
        section_start("types"),
        section_end("types")
    ));
    for (name, entry) in PROJECT_CHARTS {
        let prefix = format!("fp_{name}");
        let _ = write!(
            project,
            "\n{}\n{}{}{}\n",
            section_start(name),
            lift(&module, entry, &prefix)?,
            project_glue(&prefix),
            section_end(name)
        );
    }
    let shape = format!(
        "{}\n{}{}",
        header("the read side's shape map"),
        lift(&module, "stage_fragment_shape", "shape_map")?,
        shape_glue("shape_map")
    );
    Ok(vec![
        (DECODE_FILE, decode),
        (ENCODE_FILE, encode),
        (PROJECT_FILE, project),
        (SHAPE_FILE, shape),
    ])
}

/// The snippet files under `root` against their translation `fresh`: with `bless`, each that differs is written; without,
/// `Err` naming each that differs or is missing, so the build fails on a hand edit or a stale snippet.
pub fn check(root: &Path, fresh: &[(&str, String)], bless: bool) -> Result<Vec<String>, String> {
    let mut stale = Vec::new();
    for (path, text) in fresh {
        let file = root.join(path);
        let current = std::fs::read_to_string(&file).ok();
        if current.as_deref() == Some(text.as_str()) {
            continue;
        }
        if bless {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        }
        stale.push((*path).to_owned());
    }
    if !bless && !stale.is_empty() {
        return Err(format!(
            "build-kernel: {} differ from their translation (edited by hand, or the kernel changed): run \
             `cargo xtask build-kernel --bless` to re-emit them",
            stale.join(", ")
        ));
    }
    Ok(stale)
}
