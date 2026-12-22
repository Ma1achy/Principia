//! A baked uniform has no member in the block the lint declares for a node (`xtask::lint_wgsl::uniform_block`): the
//! assembler writes its value into the code, as it does a `field`. Pass criterion: for a source declaring one baked
//! uniform and one plain, the block holds the plain one and not the baked one. Control: the same source with the
//! `baked` word taken off puts it in the block. A list, gradient or lookup table member is a struct declared before the
//! block, so the block is WGSL naga reads; control: the block without the declarations before it.

use validation::negative_control;
use xtask::lint_wgsl::{is_template, uniform_block};

fn check_block(baked: &str) {
    let source = format!(
        "// @uniform curve: u32 = 1 [0, 4]{baked}\n// @uniform gain: f32 = 0.5 [0, 1]\nfn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>(uniforms.gain); }}\n"
    );
    let block = uniform_block(&source).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        block.contains("gain: f32"),
        "the plain uniform is in the block: {block}"
    );
    assert!(
        !block.contains("curve"),
        "a baked uniform is in the block: {block}"
    );
}

#[test]
fn a_baked_uniform_is_not_in_the_block() {
    check_block(" baked");
}

negative_control!(
    a_baked_uniform_is_not_in_the_block,
    "the same uniform without the `baked` word is in the block",
    expected = "a baked uniform is in the block",
    check_block("")
);

/// A node that reads a baked uniform through a word is a template even with no `//? when` line.
fn check_template(read: &str) {
    let source = format!(
        "// @uniform kernel: u32 = 0 [0, 2] baked\nfn colour(ctx: Ctx) -> vec3<f32> {{\n    {read}\n    return vec3<f32>(0.0);\n}}\n"
    );
    assert!(
        is_template(&source),
        "a node written through a baked word is not a template: {read}"
    );
}

#[test]
fn a_node_reading_a_baked_word_is_a_template() {
    check_template("uniforms.kernel.weights");
}

negative_control!(
    a_node_reading_a_baked_word_is_a_template,
    "a node that reads no baked word is no template",
    expected = "is not a template",
    check_template("let w = 1.0;")
);

/// The block of a node with a list, a gradient and a lookup table, through `block`, is WGSL.
fn check_struct_types(block: impl Fn(&str) -> String) {
    let source = "// @uniform sites: list<vec3<f32>, 4> = [(1.0, 0.0, 0.0)]\n\
                  // @uniform shades: gradient<8> = linear 0:(0.0, 0.0, 0.0) 1:(1.0, 1.0, 1.0)\n\
                  // @uniform shape: lut<8> = [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 1.0]\n";
    let text = format!(
        "{}fn oklab_to_linear(c: vec3<f32>) -> vec3<f32> {{ return c; }}\n\
         fn read() -> f32 {{ return uniforms.sites.items[0].x + lut8_at(uniforms.shape, 0.5) + gradient8_at(uniforms.shades, 0.5).x; }}\n",
        block(source)
    );
    if let Err(e) = naga::front::wgsl::parse_str(&text) {
        panic!("the block is no WGSL: {}", e.emit_to_string(&text));
    }
}

fn declared(source: &str) -> String {
    uniform_block(source).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn a_struct_type_is_declared_with_the_block() {
    check_struct_types(declared);
}

negative_control!(
    a_struct_type_is_declared_with_the_block,
    "the block without the structs it names",
    expected = "the block is no WGSL",
    check_struct_types(|source| {
        let text = declared(source);
        text[text.find("struct OccupantUniforms").expect("the block")..].to_owned()
    })
);
