//! The occupant algebra's expression tree (colour_composition §1; REQ-COL-011): a tree with an `f32` node feeding a
//! `vec3` root type-checks; an `f32` root in the colour slot fails type-checking; a duplicated id, a wrong input count
//! and an input of the wrong type are refused; and a checked tree lowers to one generated function per node. The
//! operations here are the tests' own, each a call into the shared WGSL library: the algebra's are TASK-M7-05 to -10's.
//! Each test registers its negative control (R-176). Its helpers' numbers are test inputs, not register constants
//! (REQ-SYS-082).

use render::codegen::{self, schema::MapParam, Arg, Call, Param};

use crate::contract::stain::occupant::{Expr, Primitive, Slot, Tree, ValueType};

/// The tests' operations.
#[derive(Clone, Debug, PartialEq)]
enum T {
    /// An `f32` leaf: the lightness `L`, `f32(L)`.
    Lightness(f64),
    /// `f32 → vec3`: the greyscale ramp, `ramp_grey`.
    Grey,
    /// A `vec3` leaf: OKLCH at `L`, `C` and a hue in turns, `oklch_to_linear`.
    Lch(f64, f64, f64),
    /// `vec3, vec3 → vec3`: a constant-weight blend at strength `s`, `mix`.
    Mix(f64),
}

impl Primitive for T {
    fn output(&self) -> ValueType {
        match self {
            T::Lightness(_) => ValueType::F32,
            _ => ValueType::Vec3,
        }
    }

    fn inputs(&self) -> Vec<ValueType> {
        match self {
            T::Lightness(_) | T::Lch(..) => vec![],
            T::Grey => vec![ValueType::F32],
            T::Mix(_) => vec![ValueType::Vec3, ValueType::Vec3],
        }
    }

    fn call(&self) -> Call {
        let call = |name: &str, function: &str, args: Vec<Arg>, params: Vec<Param>| Call {
            name: name.into(),
            function: function.into(),
            args,
            params,
        };
        match *self {
            T::Lightness(l) => call(
                "lightness",
                "f32",
                vec![Arg::Param(0)],
                vec![Param::ranged("L", MapParam::L, l)],
            ),
            T::Grey => call("grey", "ramp_grey", vec![Arg::Input(0)], vec![]),
            T::Lch(l, c, hue) => call(
                "oklch",
                "oklch_to_linear",
                vec![Arg::Param(0), Arg::Param(1), Arg::Param(2)],
                vec![
                    Param::ranged("L", MapParam::L, l),
                    Param::ranged("C", MapParam::C, c),
                    Param::free("hue", render::assemble::UniformType::F32, vec![hue]),
                ],
            ),
            T::Mix(s) => call(
                "mix_const",
                "mix",
                vec![Arg::Input(0), Arg::Input(1), Arg::Param(0)],
                vec![Param::ranged("s", MapParam::S, s)],
            ),
        }
    }
}

fn leaf(id: u32, op: T) -> Expr<T> {
    Expr::new(id, op, vec![])
}

/// `mix_const(oklch, grey(lightness))`: the `f32` lightness feeds the `vec3` grey, under the `vec3` root.
fn f32_under_vec3_root() -> Expr<T> {
    Expr::new(
        3,
        T::Mix(0.25),
        vec![
            leaf(0, T::Lch(0.7, 0.12, 0.3)),
            Expr::new(2, T::Grey, vec![leaf(1, T::Lightness(0.6))]),
        ],
    )
}

// ----- an f32 node feeding a vec3 root type-checks -----

fn check_accepted(slot: Slot, root: Expr<T>) {
    match Tree::new(slot, root.clone()) {
        Ok(tree) => assert_eq!((tree.slot(), tree.root()), (slot, &root)),
        Err(e) => panic!("the tree did not type-check: {e}"),
    }
}

#[test]
fn occupant_typecheck_f32_node_feeds_vec3_root() {
    check_accepted(
        Slot::Colour,
        Expr::new(1, T::Grey, vec![leaf(0, T::Lightness(0.5))]),
    );
    check_accepted(Slot::Colour, f32_under_vec3_root());
    // The slot constrains only the root: an f32 root fills the brightness slot.
    check_accepted(Slot::Brightness, leaf(0, T::Lightness(0.5)));
}

validation::negative_control!(
    occupant_typecheck_f32_node_feeds_vec3_root,
    "the f32 lightness wired straight into mix_const's vec3 input must not type-check",
    expected = "the tree did not type-check",
    check_accepted(
        Slot::Colour,
        Expr::new(
            2,
            T::Mix(0.5),
            vec![leaf(0, T::Lch(0.7, 0.1, 0.0)), leaf(1, T::Lightness(0.5))]
        )
    )
);

// ----- an f32 root in the colour slot fails type-checking -----

fn check_refused(slot: Slot, root: Expr<T>, why: &str) {
    match Tree::new(slot, root) {
        Ok(_) => panic!("the tree type-checked; it must be refused for `{why}`"),
        Err(e) => assert!(
            e.to_string().contains(why),
            "the tree was refused for `{e}`, not for `{why}`"
        ),
    }
}

#[test]
fn occupant_typecheck_f32_root_in_colour_slot_fails() {
    check_refused(
        Slot::Colour,
        leaf(0, T::Lightness(0.5)),
        "the root, node 0, outputs f32; the colour slot takes vec3<f32>",
    );
    check_refused(
        Slot::Brightness,
        f32_under_vec3_root(),
        "the root, node 3, outputs vec3<f32>; the brightness slot takes f32",
    );
}

validation::negative_control!(
    occupant_typecheck_f32_root_in_colour_slot_fails,
    "a vec3 root in the colour slot type-checks, and must fail the refusal",
    expected = "the tree type-checked",
    check_refused(
        Slot::Colour,
        f32_under_vec3_root(),
        "the colour slot takes vec3<f32>"
    )
);

// ----- the other refusals -----

#[test]
fn occupant_typecheck_refuses_malformed_trees() {
    check_refused(
        Slot::Colour,
        Expr::new(1, T::Grey, vec![leaf(1, T::Lightness(0.5))]),
        "node 1: the id is used twice in the tree",
    );
    check_refused(
        Slot::Colour,
        Expr::new(0, T::Grey, vec![]),
        "node 0 takes 1 input(s); 0 given",
    );
    check_refused(
        Slot::Colour,
        Expr::new(1, T::Grey, vec![leaf(0, T::Lch(0.7, 0.1, 0.0))]),
        "node 1's input 0 takes f32; node 0 outputs vec3<f32>",
    );
}

validation::negative_control!(
    occupant_typecheck_refuses_malformed_trees,
    "a well-formed tree must fail the refusal",
    expected = "the tree type-checked",
    check_refused(
        Slot::Colour,
        Expr::new(1, T::Grey, vec![leaf(0, T::Lightness(0.5))]),
        "the id is used twice"
    )
);

// ----- a checked tree lowers to one function per node -----

fn check_lowered(root: Expr<T>, ids: &[u32]) {
    let tree = Tree::new(Slot::Colour, root).unwrap_or_else(|e| panic!("{e}"));
    let generated = tree.generate().unwrap_or_else(|e| panic!("{e}"));
    let got: Vec<u32> = generated.functions.iter().map(|f| f.id).collect();
    assert_eq!(got, ids, "the functions are not one per node in post-order");
    for f in &generated.functions {
        assert_eq!(f.name, codegen::function_name(f.id));
        assert!(generated.source.contains(&f.text));
    }
    assert!(generated
        .source
        .contains("fn colour(ctx: Ctx) -> vec3<f32> {\n    return node_3(ctx);\n}"));
}

#[test]
fn occupant_typecheck_lowers_to_one_function_per_node() {
    check_lowered(f32_under_vec3_root(), &[0, 1, 2, 3]);
}

validation::negative_control!(
    occupant_typecheck_lowers_to_one_function_per_node,
    "the pre-order is not the emission order",
    expected = "the functions are not one per node in post-order",
    check_lowered(f32_under_vec3_root(), &[3, 0, 2, 1])
);

/// Colour occupant trees: node types and the root's slot type.
mod expression_types {
    use crate::contract::stain::occupant::{Expr, Primitive, Slot, Tree, ValueType};
    use render::codegen::{schema::MapParam, Arg, Call, Param};
    use validation::negative_control;

    /// The tests' operations, each typed by §1's two output types.
    #[derive(Clone, Debug, PartialEq)]
    enum Op {
        /// `→ f32`: a scalar leaf.
        Scalar,
        /// `→ vec3`: a colour leaf.
        Colour,
        /// `f32 → vec3`: a ramp.
        Ramp,
        /// `vec3 → f32`: a lightness of a colour.
        Lightness,
        /// `vec3, f32 → vec3`: a colour scaled by a scalar.
        Scale,
    }

    impl Primitive for Op {
        fn output(&self) -> ValueType {
            match self {
                Op::Scalar | Op::Lightness => ValueType::F32,
                Op::Colour | Op::Ramp | Op::Scale => ValueType::Vec3,
            }
        }

        fn inputs(&self) -> Vec<ValueType> {
            match self {
                Op::Scalar | Op::Colour => vec![],
                Op::Ramp => vec![ValueType::F32],
                Op::Lightness => vec![ValueType::Vec3],
                Op::Scale => vec![ValueType::Vec3, ValueType::F32],
            }
        }

        fn call(&self) -> Call {
            let (name, function, args, params) = match self {
                Op::Scalar => (
                    "scalar",
                    "f32",
                    vec![Arg::Param(0)],
                    vec![Param::ranged("s", MapParam::S, 0.5)],
                ),
                Op::Colour => (
                    "colour",
                    "oklch_to_linear",
                    vec![Arg::Param(0), Arg::Param(1), Arg::Param(0)],
                    vec![
                        Param::ranged("L", MapParam::L, 0.6),
                        Param::ranged("C", MapParam::C, 0.1),
                    ],
                ),
                Op::Ramp => ("ramp", "ramp_grey", vec![Arg::Input(0)], vec![]),
                Op::Lightness => ("lightness", "length", vec![Arg::Input(0)], vec![]),
                Op::Scale => (
                    "scale",
                    "mix",
                    vec![Arg::Input(0), Arg::Input(0), Arg::Input(1)],
                    vec![],
                ),
            };
            Call {
                name: name.into(),
                function: function.into(),
                args,
                params,
            }
        }
    }

    fn leaf(id: u32, op: Op) -> Expr<Op> {
        Expr::new(id, op, vec![])
    }

    /// Every tree in `ok` type-checks in its slot; every tree in `refused` does not.
    fn check(ok: Vec<(Slot, Expr<Op>)>, refused: Vec<(Slot, Expr<Op>)>) {
        for (slot, root) in ok {
            if let Err(e) = Tree::new(slot, root.clone()) {
                panic!("a well-typed tree in the {slot:?} slot was refused: {e}\n{root:?}");
            }
        }
        for (slot, root) in refused {
            assert!(
                Tree::new(slot, root.clone()).is_err(),
                "an ill-typed tree type-checked in the {slot:?} slot: {root:?}"
            );
        }
    }

    /// An `f32` node directly under a `vec3` root: ramp(scalar).
    fn f32_feeds_vec3_root() -> Expr<Op> {
        Expr::new(1, Op::Ramp, vec![leaf(0, Op::Scalar)])
    }

    /// `f32` nodes at every depth under a `vec3` root: scale(ramp(lightness(colour)), lightness(scale(colour, scalar))).
    fn mixed_deep() -> Expr<Op> {
        Expr::new(
            9,
            Op::Scale,
            vec![
                Expr::new(
                    3,
                    Op::Ramp,
                    vec![Expr::new(2, Op::Lightness, vec![leaf(1, Op::Colour)])],
                ),
                Expr::new(
                    8,
                    Op::Lightness,
                    vec![Expr::new(
                        7,
                        Op::Scale,
                        vec![leaf(5, Op::Colour), leaf(6, Op::Scalar)],
                    )],
                ),
            ],
        )
    }

    /// An `f32` root over `vec3` nodes: lightness(scale(colour, scalar)).
    fn f32_root_over_vec3() -> Expr<Op> {
        Expr::new(
            3,
            Op::Lightness,
            vec![Expr::new(
                2,
                Op::Scale,
                vec![leaf(0, Op::Colour), leaf(1, Op::Scalar)],
            )],
        )
    }

    #[test]
    fn occupant_typecheck_only_the_root_is_constrained() {
        check(
            vec![
                (Slot::Colour, f32_feeds_vec3_root()),
                (Slot::Colour, mixed_deep()),
                (Slot::Colour, leaf(0, Op::Colour)),
                (Slot::Brightness, f32_root_over_vec3()),
                (Slot::Brightness, leaf(0, Op::Scalar)),
            ],
            vec![
                (Slot::Colour, leaf(0, Op::Scalar)),
                (Slot::Colour, f32_root_over_vec3()),
                (Slot::Brightness, f32_feeds_vec3_root()),
                (Slot::Brightness, mixed_deep()),
                (Slot::Brightness, leaf(0, Op::Colour)),
            ],
        );
    }

    negative_control!(
        occupant_typecheck_only_the_root_is_constrained,
        "an f32 root in the colour slot is refused",
        expected = "was refused",
        check(vec![(Slot::Colour, f32_root_over_vec3())], vec![])
    );

    #[test]
    fn occupant_typecheck_inner_types_still_checked() {
        // A slot constrains only the root, but each node's inputs are still its operation's: a `vec3` fed where `f32`
        // is taken, an `f32` where `vec3` is, and a missing input are refused, whatever the root.
        check(
            vec![],
            vec![
                (
                    Slot::Colour,
                    Expr::new(1, Op::Ramp, vec![leaf(0, Op::Colour)]),
                ),
                (
                    Slot::Brightness,
                    Expr::new(1, Op::Lightness, vec![leaf(0, Op::Scalar)]),
                ),
                (
                    Slot::Colour,
                    Expr::new(2, Op::Scale, vec![leaf(0, Op::Colour)]),
                ),
                (
                    Slot::Colour,
                    Expr::new(2, Op::Scale, vec![leaf(0, Op::Scalar), leaf(1, Op::Colour)]),
                ),
            ],
        );
    }

    negative_control!(
        occupant_typecheck_inner_types_still_checked,
        "a well-typed inner wiring is not refused",
        expected = "an ill-typed tree type-checked",
        check(
            vec![],
            vec![(
                Slot::Colour,
                Expr::new(2, Op::Scale, vec![leaf(0, Op::Colour), leaf(1, Op::Scalar)]),
            )],
        )
    );

    /// A checked tree whose root fills the slot generates the slot's function with the slot's signature.
    fn check_generates(slot: Slot, root: Expr<Op>, want: &str) {
        let tree = Tree::new(slot, root).unwrap_or_else(|e| panic!("{e}"));
        let g = tree.generate().unwrap_or_else(|e| panic!("{e}"));
        assert!(
            g.source.contains(want),
            "the generated slot function is not `{want}`:\n{}",
            g.source
        );
    }

    #[test]
    fn occupant_typecheck_root_sets_the_slot_function() {
        check_generates(
            Slot::Colour,
            mixed_deep(),
            "fn colour(ctx: Ctx) -> vec3<f32>",
        );
        check_generates(
            Slot::Brightness,
            f32_root_over_vec3(),
            "fn brightness(ctx: Ctx) -> f32",
        );
    }

    negative_control!(
        occupant_typecheck_root_sets_the_slot_function,
        "the colour slot's function is not an f32",
        expected = "is not",
        check_generates(Slot::Colour, mixed_deep(), "fn colour(ctx: Ctx) -> f32")
    );
}
