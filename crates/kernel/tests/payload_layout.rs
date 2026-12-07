//! The generated payload structs against dd_simstate_payload §1:
//! sizes, alignments and every field offset; the closure fields in both variants; `ICDescriptor`'s names. It prints
//! the recomputed widths and payload §7's memory rows.

use std::mem::{align_of, offset_of, size_of};

use kernel::payload::{FreeGroupWord, ICDescriptor, SimStateBase, SimStateFTLE};
use validation::negative_control;

/// Payload §1's `SimStateFTLE` offsets; `SimStateBase` is the same less `r_sh` and `p_sh`, 48 B earlier from `S`.
/// The last three are the escape rule's lagged n̂ register, three Reals.
/// `budget_bits` and `dE_reg` follow `total_substeps`.
const FTLE: [(&str, usize); 23] = [
    ("r", 0),
    ("p", 24),
    ("r_sh", 48),
    ("p_sh", 72),
    ("S", 96),
    ("theta", 100),
    ("mean_y", 104),
    ("C_ty", 108),
    ("E_0", 112),
    ("Lz_0", 116),
    ("packed_a", 120),
    ("packed_b", 124),
    ("times", 128),
    ("total_substeps", 132),
    ("budget_bits", 136),
    ("dE_reg", 140),
    ("closure_min", 144),
    ("closure_step", 148),
    ("_reserved", 150),
    ("coll_floor_bits", 152),
    ("_nhat_lag_0", 156),
    ("_nhat_lag_1", 160),
    ("_nhat_lag_2", 164),
];

fn ftle_offsets() -> Vec<(&'static str, usize)> {
    macro_rules! at {
        ($($f:ident),*) => { vec![$((stringify!($f), offset_of!(SimStateFTLE, $f))),*] };
    }
    at!(
        r,
        p,
        r_sh,
        p_sh,
        S,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2
    )
}

fn base_offsets() -> Vec<(&'static str, usize)> {
    macro_rules! at {
        ($($f:ident),*) => { vec![$((stringify!($f), offset_of!(SimStateBase, $f))),*] };
    }
    at!(
        r,
        p,
        S,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2
    )
}

/// `actual` offsets equal `expected`, field by field.
fn check_offsets(actual: &[(&str, usize)], expected: &[(&str, usize)]) {
    assert_eq!(actual, expected, "field offsets differ from payload §1");
}

/// Payload §1's table for `SimStateBase`: `FTLE` without the shadow, shifted down 48 B from `S`.
fn base_expected() -> Vec<(&'static str, usize)> {
    let shadow = |n: &str| n == "r_sh" || n == "p_sh";
    let shift = |(n, at): (&'static str, usize)| (n, if at >= 96 { at - 48 } else { at });
    FTLE.into_iter()
        .filter(|(n, _)| !shadow(n))
        .map(shift)
        .collect()
}

#[test]
fn payload_layout_offsets_match_payload_section_1() {
    check_offsets(&ftle_offsets(), &FTLE);
    check_offsets(&base_offsets(), &base_expected());
}

negative_control!(
    payload_layout_offsets_match_payload_section_1,
    "SimStateBase's offsets are not SimStateFTLE's, so the offset check must fail on them",
    expected = "field offsets differ from payload §1",
    check_offsets(&base_offsets(), &FTLE)
);

/// `(size, align)` is `expected` for `name`.
fn check_size(name: &str, actual: (usize, usize), expected: (usize, usize)) {
    assert_eq!(actual, expected, "{name}: (size_of, align_of)");
}

#[test]
fn payload_layout_sizes_are_176_128_and_8_aligned() {
    let ftle = (size_of::<SimStateFTLE>(), align_of::<SimStateFTLE>());
    let base = (size_of::<SimStateBase>(), align_of::<SimStateBase>());
    println!(
        "recomputed widths: SimStateFTLE {ftle:?}, SimStateBase {base:?} (size_of, align_of) B"
    );
    check_size("SimStateFTLE", ftle, (176, 8));
    check_size("SimStateBase", base, (128, 8));
    let word = (size_of::<FreeGroupWord>(), align_of::<FreeGroupWord>());
    check_size("FreeGroupWord", word, (16, 16));
    let ic = (size_of::<ICDescriptor>(), align_of::<ICDescriptor>());
    check_size("ICDescriptor", ic, (64, 4));
}

negative_control!(
    payload_layout_sizes_are_176_128_and_8_aligned,
    "168 B is the width without the re-boot's two registers, so the size check must fail on it",
    expected = "SimStateFTLE: (size_of, align_of)",
    check_size("SimStateFTLE", (168, 8), (size_of::<SimStateFTLE>(), 8))
);

/// Payload §7's hot and word memory, decimal GB to three places, for `bytes × copies × pixels`.
fn gb(bytes: usize, copies: usize, (w, h): (usize, usize)) -> String {
    format!("{:.3}", (bytes * copies * w * h) as f64 / 1e9)
}

/// The memory rows computed from the generated widths equal payload §7's quotes, at 176 / 128 B (with the re-boot's two
/// registers; 1.393, 0.995, 0.498, 5.574 and 1.991 GB hot at 168 / 120 B before them).
fn check_memory(ftle: usize, base: usize) {
    let (hd, uhd) = ((1920, 1080), (3840, 2160));
    let word = size_of::<FreeGroupWord>();
    let rows = [
        (
            "1080p E=3 FTLE-on",
            gb(ftle, 4, hd),
            gb(word, 4, hd),
            "1.460",
            "0.133",
        ),
        (
            "1080p E=3 FTLE-off",
            gb(base, 4, hd),
            gb(word, 4, hd),
            "1.062",
            "0.133",
        ),
        (
            "1080p E=1 FTLE-off",
            gb(base, 2, hd),
            gb(word, 2, hd),
            "0.531",
            "0.066",
        ),
        (
            "4K E=3 FTLE-on",
            gb(ftle, 4, uhd),
            gb(word, 4, uhd),
            "5.839",
            "0.531",
        ),
        (
            "4K E=1 FTLE-off",
            gb(base, 2, uhd),
            gb(word, 2, uhd),
            "2.123",
            "0.265",
        ),
    ];
    for (config, hot, word, quoted_hot, quoted_word) in rows {
        println!("payload §7 {config}: hot {hot} GB, word {word} GB");
        assert_eq!(
            (hot.as_str(), word.as_str()),
            (quoted_hot, quoted_word),
            "payload §7 row {config}"
        );
    }
}

#[test]
fn payload_layout_memory_rows_match_payload_section_7() {
    check_memory(size_of::<SimStateFTLE>(), size_of::<SimStateBase>());
}

negative_control!(
    payload_layout_memory_rows_match_payload_section_7,
    "at the old 136 B width the rows are 1.128 GB, so the memory check must fail",
    expected = "payload §7 row 1080p E=3 FTLE-on",
    check_memory(136, 88)
);

/// `closure_min` is an f32 and `closure_step` a u16 in `(closure_min, closure_step)`.
fn check_closure(min: &str, step: &str) {
    assert_eq!((min, step), ("f32", "u16"), "closure field types");
}

fn type_of<T>(_: &T) -> &'static str {
    std::any::type_name::<T>()
}

#[test]
fn closure_fields_are_f32_and_u16_in_both_variants() {
    let (f, b) = (SimStateFTLE::default(), SimStateBase::default());
    check_closure(type_of(&f.closure_min), type_of(&f.closure_step));
    check_closure(type_of(&b.closure_min), type_of(&b.closure_step));
}

negative_control!(
    closure_fields_are_f32_and_u16_in_both_variants,
    "`_reserved` is the u16 beside closure_step, not an f32, so the type check must fail on it",
    expected = "closure field types",
    check_closure(type_of(&SimStateFTLE::default()._reserved), "u16")
);

/// `names` holds `rho_mag` and `lambda_mag` and neither `rho0_mag` nor `rho1_mag`.
fn check_ic_names(names: &str) {
    let has = |n: &str| names.contains(&format!(" {n}: "));
    assert!(
        has("rho_mag") && has("lambda_mag"),
        "ICDescriptor lacks rho_mag or lambda_mag: {names}"
    );
    assert!(
        !has("rho0_mag") && !has("rho1_mag"),
        "ICDescriptor has rho0_mag or rho1_mag: {names}"
    );
}

#[test]
fn icdescriptor_names_are_rho_mag_and_lambda_mag() {
    check_ic_names(&format!("{:?}", ICDescriptor::default()));
}

negative_control!(
    icdescriptor_names_are_rho_mag_and_lambda_mag,
    "R-22's superseded names must fail the name check",
    expected = "ICDescriptor has rho0_mag or rho1_mag",
    check_ic_names("ICDescriptor { rho_mag: 0.0, lambda_mag: 0.0, rho0_mag: 0.0 }")
);

/// The payload layout (`SimStateBase`, `SimStateFTLE`, the free-group word, `ICDescriptor`), written from
/// dd_simstate_payload §0, §1, §7, dd_generation_root §3.3a, §3.6 and render contract Part 1, not from the
/// implementation. Offsets are computed from payload §1's own group widths; the corpus's quoted widths are read from
/// the docs. Each test has a registered negative control.
mod layout_by_spec {
    use std::any::type_name_of_val as ty;
    use std::mem::{align_of, offset_of, size_of};

    use kernel::payload::{FreeGroupWord, ICDescriptor, SimStateBase, SimStateFTLE};
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // Every offset, from payload §1's field widths (phase 48 B, shadow 48 B, accumulators 16 B, drift refs 8 B, packed
    // words 12 B, total_substeps 4 B, the budget word and the regularised drift 8 B, closure 8 B, the collision floor's
    // record 4 B, the escape rule's lagged n̂ register 12 B, three Reals in place of the record's 4 B of padding, and the
    // re-boot's two registers 8 B), and the type of each field.

    /// `(name, width in bytes, Rust type)` of payload §1, in order; the shadow rows only when `ftle`.
    fn section_1(ftle: bool) -> Vec<(&'static str, usize, &'static str)> {
        let v = "[[f32; 2]; 3]";
        let mut rows = vec![("r", 24, v), ("p", 24, v)];
        if ftle {
            rows.extend([("r_sh", 24, v), ("p_sh", 24, v)]);
        }
        for f in ["S", "theta", "mean_y", "C_ty", "E_0", "Lz_0"] {
            rows.push((f, 4, "f32"));
        }
        for u in [
            "packed_a",
            "packed_b",
            "times",
            "total_substeps",
            "budget_bits",
            "dE_reg",
        ] {
            rows.push((u, 4, "u32"));
        }
        rows.extend([
            ("closure_min", 4, "f32"),
            ("closure_step", 2, "u16"),
            ("_reserved", 2, "u16"),
            // the collision floor's record (payload §1), then the escape rule's lagged n̂ register
            ("coll_floor_bits", 4, "u32"),
            ("_nhat_lag_0", 4, "f32"),
            ("_nhat_lag_1", 4, "f32"),
            ("_nhat_lag_2", 4, "f32"),
            // the re-boot's two registers (payload §1, "Payload purity")
            ("_dmin_d2", 4, "u32"),
            ("_march_bits", 4, "u32"),
        ]);
        rows
    }

    /// Payload §1's struct size: the sum of its field widths (it packs exactly at f32).
    fn section_1_bytes(ftle: bool) -> usize {
        section_1(ftle).iter().map(|r| r.1).sum()
    }

    /// Payload §1's offsets: each field directly after the last, no padding (the struct packs exactly).
    fn expected(ftle: bool) -> Vec<(&'static str, usize, &'static str)> {
        let mut at = 0;
        section_1(ftle)
            .into_iter()
            .map(|(n, w, t)| {
                let row = (n, at, t);
                at += w;
                row
            })
            .collect()
    }

    fn ftle_actual() -> Vec<(&'static str, usize, &'static str)> {
        let s = SimStateFTLE::default();
        macro_rules! rows {
        ($($f:ident),*) => { vec![$((stringify!($f), offset_of!(SimStateFTLE, $f), ty(&s.$f))),*] };
    }
        rows!(
            r,
            p,
            r_sh,
            p_sh,
            S,
            theta,
            mean_y,
            C_ty,
            E_0,
            Lz_0,
            packed_a,
            packed_b,
            times,
            total_substeps,
            budget_bits,
            dE_reg,
            closure_min,
            closure_step,
            _reserved,
            coll_floor_bits,
            _nhat_lag_0,
            _nhat_lag_1,
            _nhat_lag_2,
            _dmin_d2,
            _march_bits
        )
    }

    fn base_actual() -> Vec<(&'static str, usize, &'static str)> {
        let s = SimStateBase::default();
        macro_rules! rows {
        ($($f:ident),*) => { vec![$((stringify!($f), offset_of!(SimStateBase, $f), ty(&s.$f))),*] };
    }
        rows!(
            r,
            p,
            S,
            theta,
            mean_y,
            C_ty,
            E_0,
            Lz_0,
            packed_a,
            packed_b,
            times,
            total_substeps,
            budget_bits,
            dE_reg,
            closure_min,
            closure_step,
            _reserved,
            coll_floor_bits,
            _nhat_lag_0,
            _nhat_lag_1,
            _nhat_lag_2,
            _dmin_d2,
            _march_bits
        )
    }

    fn check_layout(
        name: &str,
        actual: &[(&str, usize, &str)],
        expected: &[(&str, usize, &str)],
        size: usize,
        end: usize,
    ) {
        assert_eq!(
            actual, expected,
            "{name}: offsets or types differ from payload §1"
        );
        assert_eq!(
            end, size,
            "{name}: payload §1 has no padding, yet size_of is not the fields' sum"
        );
    }

    #[test]
    fn payload_layout_every_offset_and_type_from_section_1() {
        check_layout(
            "SimStateFTLE",
            &ftle_actual(),
            &expected(true),
            size_of::<SimStateFTLE>(),
            section_1_bytes(true),
        );
        check_layout(
            "SimStateBase",
            &base_actual(),
            &expected(false),
            size_of::<SimStateBase>(),
            section_1_bytes(false),
        );
    }

    negative_control!(
        payload_layout_every_offset_and_type_from_section_1,
        "SimStateBase against the FTLE table must fail",
        expected = "SimStateBase: offsets or types differ from payload §1",
        check_layout(
            "SimStateBase",
            &base_actual(),
            &expected(true),
            size_of::<SimStateBase>(),
            section_1_bytes(false)
        )
    );

    // ---------------------------------------------------------------------------------------------------------------
    // size_of/align_of are 176/8 (`SimStateFTLE`) and 128/8 (`SimStateBase`), and equal the widths the corpus quotes.

    /// The first number of bytes after `marker` in `text`.
    fn quoted_after(text: &str, marker: &str) -> usize {
        let at = text
            .find(marker)
            .unwrap_or_else(|| panic!("marker `{marker}` not in the doc"));
        let rest = &text[at + marker.len()..];
        let digits: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse().expect("a number")
    }

    fn doc(path: &str) -> String {
        std::fs::read_to_string(format!("{}/../../{path}", env!("CARGO_MANIFEST_DIR")))
            .unwrap_or_else(|e| panic!("read {path}: {e}"))
    }

    fn check_widths(ftle: (usize, usize), base: (usize, usize)) {
        assert_eq!(ftle, (176, 8), "SimStateFTLE (size_of, align_of)");
        assert_eq!(base, (128, 8), "SimStateBase (size_of, align_of)");
        let payload = doc("docs/design/principia_dd_simstate_payload.md");
        let render = doc("docs/contracts/principia_render_contract.md");
        let quotes = [
            (
                "payload §1 SimStateFTLE",
                quoted_after(&payload, "// SimStateFTLE: "),
                ftle.0,
            ),
            (
                "payload §1 SimStateBase",
                quoted_after(&payload, "// SimStateBase: drop r_sh,p_sh"),
                base.0,
            ),
            (
                "payload §7 FTLE-on",
                quoted_after(&payload, "Per-sample: hot `SimState` "),
                ftle.0,
            ),
            (
                "payload §7 FTLE-off",
                quoted_after(&payload, "B (FTLE-on) / "),
                base.0,
            ),
            (
                "render Part 1 FTLE-on",
                quoted_after(&render, "it is **"),
                ftle.0,
            ),
            (
                "render Part 1 FTLE-off",
                quoted_after(&render, "B (FTLE-on) / "),
                base.0,
            ),
        ];
        for (place, quoted, actual) in quotes {
            println!("{place}: corpus quotes {quoted} B, size_of is {actual} B");
            assert_eq!(
                quoted, actual,
                "{place}: the corpus quote is not the generated width"
            );
        }
    }

    #[test]
    fn payload_layout_widths_are_the_corpus_quotes() {
        check_widths(
            (size_of::<SimStateFTLE>(), align_of::<SimStateFTLE>()),
            (size_of::<SimStateBase>(), align_of::<SimStateBase>()),
        );
    }

    negative_control!(
        payload_layout_widths_are_the_corpus_quotes,
        "the retired 136/88 widths must fail",
        expected = "SimStateFTLE (size_of, align_of)",
        check_widths((136, 8), (88, 8))
    );

    // ---------------------------------------------------------------------------------------------------------------
    // §3.3a: the word buffer's element is one vec4<u32>, 16 B; §3.6: ICDescriptor is 12 f32 in order plus 16 B padding.

    /// §3.6's order.
    const IC: [&str; 12] = [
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

    fn ic_actual() -> Vec<(&'static str, usize, &'static str)> {
        let s = ICDescriptor::default();
        macro_rules! rows {
        ($($f:ident),*) => { vec![$((stringify!($f), offset_of!(ICDescriptor, $f), ty(&s.$f))),*] };
    }
        rows!(
            m0,
            m1,
            m2,
            q_mass,
            rho_mag,
            lambda_mag,
            rho_ratio,
            rho_angle,
            K_0,
            V_0,
            virial_ratio,
            r_min_pair_0
        )
    }

    fn check_ic(actual: &[(&str, usize, &str)], names: &[&str]) {
        let expected: Vec<(&str, usize, &str)> = names
            .iter()
            .enumerate()
            .map(|(i, n)| (*n, 4 * i, "f32"))
            .collect();
        assert_eq!(
            actual, expected,
            "ICDescriptor is not §3.6's 12 × f32 in order"
        );
        assert_eq!(size_of::<ICDescriptor>(), 64, "ICDescriptor is 64 B");
        let debug = format!("{:?}", ICDescriptor::default());
        for old in ["rho0_mag", "rho1_mag"] {
            assert!(!debug.contains(old), "ICDescriptor has `{old}`: {debug}");
        }
        let w = FreeGroupWord::default();
        assert_eq!(
            (size_of::<FreeGroupWord>(), ty(&w.free_group_word)),
            (16, "[u32; 4]"),
            "the word-buffer element is one vec4<u32>"
        );
    }

    #[test]
    fn icdescriptor_names_offsets_and_word_element() {
        check_ic(&ic_actual(), &IC);
    }

    negative_control!(
        icdescriptor_names_offsets_and_word_element,
        "'s superseded rho0_mag/rho1_mag names in place of rho_mag/lambda_mag must fail",
        expected = "ICDescriptor is not §3.6's 12 × f32 in order",
        check_ic(&ic_actual(), &{
            let mut n = IC;
            n[4] = "rho0_mag";
            n[5] = "rho1_mag";
            n
        })
    );
}

/// The payload's width, written from the requirement ("the payload width must be a function of the Real type, never
/// hardcoded to f32"; verify: instantiate for f32 and f64 and the DoubleF64 stub row, widths derive from
/// `size_of::<Real>()`, layout generated per precision) and its definition in dd_simstate_payload §1 ("The payload as
/// a function of `Real`", "The f64 layout", "The DoubleF64 stub row"), with padding declared, never implicit. Every
/// offset and size below is §1's text, not the generated file's. Each test registers a negative control.
mod width_by_real {
    use std::any::TypeId;
    use std::mem::{align_of, offset_of, size_of, size_of_val};

    use kernel::payload::{
        PayloadReal, SimStateBase, SimStateBaseOf, SimStateFTLE, SimStateFTLEOf, PAYLOAD_LAYOUTS,
    };
    use validation::negative_control;

    /// Every member offset of `SimStateFTLEOf<R>`, in declaration order, and the struct's size and alignment.
    fn ftle_layout<R: PayloadReal>() -> (Vec<(&'static str, usize)>, usize, usize) {
        type S<R> = SimStateFTLEOf<R>;
        let offsets = vec![
            ("r", offset_of!(S<R>, r)),
            ("p", offset_of!(S<R>, p)),
            ("r_sh", offset_of!(S<R>, r_sh)),
            ("p_sh", offset_of!(S<R>, p_sh)),
            ("S", offset_of!(S<R>, S)),
            ("theta", offset_of!(S<R>, theta)),
            ("mean_y", offset_of!(S<R>, mean_y)),
            ("C_ty", offset_of!(S<R>, C_ty)),
            ("E_0", offset_of!(S<R>, E_0)),
            ("Lz_0", offset_of!(S<R>, Lz_0)),
            ("packed_a", offset_of!(S<R>, packed_a)),
            ("packed_b", offset_of!(S<R>, packed_b)),
            ("times", offset_of!(S<R>, times)),
            ("total_substeps", offset_of!(S<R>, total_substeps)),
            ("budget_bits", offset_of!(S<R>, budget_bits)),
            ("dE_reg", offset_of!(S<R>, dE_reg)),
            ("closure_min", offset_of!(S<R>, closure_min)),
            ("closure_step", offset_of!(S<R>, closure_step)),
            ("_reserved", offset_of!(S<R>, _reserved)),
            ("coll_floor_bits", offset_of!(S<R>, coll_floor_bits)),
            ("_nhat_lag_0", offset_of!(S<R>, _nhat_lag_0)),
            ("_nhat_lag_1", offset_of!(S<R>, _nhat_lag_1)),
            ("_nhat_lag_2", offset_of!(S<R>, _nhat_lag_2)),
            ("_dmin_d2", offset_of!(S<R>, _dmin_d2)),
            ("_march_bits", offset_of!(S<R>, _march_bits)),
        ];
        (offsets, size_of::<S<R>>(), align_of::<S<R>>())
    }

    /// Every member offset of `SimStateBaseOf<R>`, in declaration order, and the struct's size and alignment.
    fn base_layout<R: PayloadReal>() -> (Vec<(&'static str, usize)>, usize, usize) {
        type S<R> = SimStateBaseOf<R>;
        let offsets = vec![
            ("r", offset_of!(S<R>, r)),
            ("p", offset_of!(S<R>, p)),
            ("S", offset_of!(S<R>, S)),
            ("theta", offset_of!(S<R>, theta)),
            ("mean_y", offset_of!(S<R>, mean_y)),
            ("C_ty", offset_of!(S<R>, C_ty)),
            ("E_0", offset_of!(S<R>, E_0)),
            ("Lz_0", offset_of!(S<R>, Lz_0)),
            ("packed_a", offset_of!(S<R>, packed_a)),
            ("packed_b", offset_of!(S<R>, packed_b)),
            ("times", offset_of!(S<R>, times)),
            ("total_substeps", offset_of!(S<R>, total_substeps)),
            ("budget_bits", offset_of!(S<R>, budget_bits)),
            ("dE_reg", offset_of!(S<R>, dE_reg)),
            ("closure_min", offset_of!(S<R>, closure_min)),
            ("closure_step", offset_of!(S<R>, closure_step)),
            ("_reserved", offset_of!(S<R>, _reserved)),
            ("coll_floor_bits", offset_of!(S<R>, coll_floor_bits)),
            ("_nhat_lag_0", offset_of!(S<R>, _nhat_lag_0)),
            ("_nhat_lag_1", offset_of!(S<R>, _nhat_lag_1)),
            ("_nhat_lag_2", offset_of!(S<R>, _nhat_lag_2)),
            ("_dmin_d2", offset_of!(S<R>, _dmin_d2)),
            ("_march_bits", offset_of!(S<R>, _march_bits)),
        ];
        (offsets, size_of::<S<R>>(), align_of::<S<R>>())
    }

    /// dd_simstate_payload §1's f32 `SimStateFTLE` (the WGSL block: 48 + 48 + 16 + 8 + 12 + 4 + 8 + 8 + 4 + 12 + 8 = 176 B,
    /// aligned to 8): the budget word and the regularised drift at 136 and 140, the collision floor's record
    /// `coll_floor_bits` at 152, the escape rule's lagged n̂ register `_nhat_lag_0..2` at 156, 160 and 164, and the
    /// re-boot's `_dmin_d2` and `_march_bits` at 168 and 172.
    const FTLE_F32: ([usize; 25], usize, usize) = (
        [
            0, 24, 48, 72, 96, 100, 104, 108, 112, 116, 120, 124, 128, 132, 136, 140, 144, 148,
            150, 152, 156, 160, 164, 168, 172,
        ],
        176,
        8,
    );
    /// §1's f32 `SimStateBase`: the same less the 48 B shadow, 128 B: `coll_floor_bits` at 104, `_nhat_lag_0..2` at 108,
    /// 112 and 116, the re-boot's two u32s at 120 and 124.
    const BASE_F32: ([usize; 23], usize, usize) = (
        [
            0, 24, 48, 52, 56, 60, 64, 68, 72, 76, 80, 84, 88, 92, 96, 100, 102, 104, 108, 112,
            116, 120, 124,
        ],
        128,
        8,
    );
    /// §1 "The f64 layout": `SimStateFTLE` at `r` 0 … `budget_bits` 256, `dE_reg` 260, `_reserved` 274,
    /// `coll_floor_bits` 276, which ends on the 8 B boundary at 280, so the lagged register's three f64s follow it with no
    /// hole, `_nhat_lag_0..2` at 280, 288 and 296; the re-boot's two u32s at 304 and 308, and the struct 312 B, aligned to
    /// 8, with an empty `_tail`.
    const FTLE_F64: ([usize; 25], usize, usize) = (
        [
            0, 48, 96, 144, 192, 200, 208, 216, 224, 232, 240, 244, 248, 252, 256, 260, 264, 272,
            274, 276, 280, 288, 296, 304, 308,
        ],
        312,
        8,
    );
    /// §1 "The f64 layout": `SimStateBase` "the same less `r_sh` and `p_sh`, 96 B earlier from `S`": 216 B, the budget
    /// word and the regularised drift at 160 and 164, `coll_floor_bits` at 180, `_nhat_lag_0..2` at 184, 192 and 200, the
    /// re-boot's two u32s at 208 and 212, and an empty `_tail`.
    const BASE_F64: ([usize; 23], usize, usize) = (
        [
            0, 48, 96, 104, 112, 120, 128, 136, 144, 148, 152, 156, 160, 164, 168, 176, 178, 180,
            184, 192, 200, 208, 212,
        ],
        216,
        8,
    );

    /// `got`'s offsets, size and alignment are `want`'s, for the struct named `what`.
    fn check_layout<const N: usize>(
        what: &str,
        got: (Vec<(&'static str, usize)>, usize, usize),
        want: ([usize; N], usize, usize),
    ) {
        let offsets: Vec<usize> = got.0.iter().map(|(_, o)| *o).collect();
        assert_eq!(
            (offsets.as_slice(), got.1, got.2),
            (&want.0[..], want.1, want.2),
            "{what}'s layout is not dd_simstate_payload §1's (members {:?})",
            got.0
        );
    }

    /// Every member offset, the size and the alignment of both structs at f32 (§1's WGSL
    /// block, unchanged by genericity) and at f64 (§1 "The f64 layout").
    #[test]
    fn payload_layouts_at_f32_and_f64_are_payload_s1() {
        check_layout("SimStateFTLE<f32>", ftle_layout::<f32>(), FTLE_F32);
        check_layout("SimStateBase<f32>", base_layout::<f32>(), BASE_F32);
        check_layout("SimStateFTLE<f64>", ftle_layout::<f64>(), FTLE_F64);
        check_layout("SimStateBase<f64>", base_layout::<f64>(), BASE_F64);
        // The declared tail sits where §1 puts it: after the lagged register and the re-boot's two u32s, at the end, empty
        // at both widths.
        assert_eq!(
            [
                offset_of!(SimStateFTLEOf<f64>, _tail),
                offset_of!(SimStateBaseOf<f64>, _tail),
                offset_of!(SimStateFTLEOf<f32>, _tail),
                offset_of!(SimStateBaseOf<f32>, _tail),
            ],
            [312, 216, 176, 128],
            "the declared tail is not where dd_simstate_payload §1 puts it"
        );
    }

    negative_control!(
        payload_layouts_at_f32_and_f64_are_payload_s1,
        "the f64 instantiation held to the f32 layout, as a payload hardcoded to f32 would be",
        expected = "layout is not dd_simstate_payload §1's",
        check_layout("SimStateFTLE<f64>", ftle_layout::<f64>(), FTLE_F32)
    );

    /// Each member's byte size in `SimStateFTLEOf<R>`, `_tail` included, in declaration order.
    fn ftle_member_sizes<R: PayloadReal>() -> Vec<(&'static str, usize)> {
        let s = SimStateFTLEOf::<R>::default();
        vec![
            ("r", size_of_val(&s.r)),
            ("p", size_of_val(&s.p)),
            ("r_sh", size_of_val(&s.r_sh)),
            ("p_sh", size_of_val(&s.p_sh)),
            ("S", size_of_val(&s.S)),
            ("theta", size_of_val(&s.theta)),
            ("mean_y", size_of_val(&s.mean_y)),
            ("C_ty", size_of_val(&s.C_ty)),
            ("E_0", size_of_val(&s.E_0)),
            ("Lz_0", size_of_val(&s.Lz_0)),
            ("packed_a", size_of_val(&s.packed_a)),
            ("packed_b", size_of_val(&s.packed_b)),
            ("times", size_of_val(&s.times)),
            ("total_substeps", size_of_val(&s.total_substeps)),
            ("budget_bits", size_of_val(&s.budget_bits)),
            ("dE_reg", size_of_val(&s.dE_reg)),
            ("closure_min", size_of_val(&s.closure_min)),
            ("closure_step", size_of_val(&s.closure_step)),
            ("_reserved", size_of_val(&s._reserved)),
            ("coll_floor_bits", size_of_val(&s.coll_floor_bits)),
            ("_nhat_lag_0", size_of_val(&s._nhat_lag_0)),
            ("_nhat_lag_1", size_of_val(&s._nhat_lag_1)),
            ("_nhat_lag_2", size_of_val(&s._nhat_lag_2)),
            ("_dmin_d2", size_of_val(&s._dmin_d2)),
            ("_march_bits", size_of_val(&s._march_bits)),
            ("_tail", size_of_val(&s._tail)),
        ]
    }

    /// Each member's byte size in `SimStateBaseOf<R>`, `_tail` included, in declaration order.
    fn base_member_sizes<R: PayloadReal>() -> Vec<(&'static str, usize)> {
        let s = SimStateBaseOf::<R>::default();
        vec![
            ("r", size_of_val(&s.r)),
            ("p", size_of_val(&s.p)),
            ("S", size_of_val(&s.S)),
            ("theta", size_of_val(&s.theta)),
            ("mean_y", size_of_val(&s.mean_y)),
            ("C_ty", size_of_val(&s.C_ty)),
            ("E_0", size_of_val(&s.E_0)),
            ("Lz_0", size_of_val(&s.Lz_0)),
            ("packed_a", size_of_val(&s.packed_a)),
            ("packed_b", size_of_val(&s.packed_b)),
            ("times", size_of_val(&s.times)),
            ("total_substeps", size_of_val(&s.total_substeps)),
            ("budget_bits", size_of_val(&s.budget_bits)),
            ("dE_reg", size_of_val(&s.dE_reg)),
            ("closure_min", size_of_val(&s.closure_min)),
            ("closure_step", size_of_val(&s.closure_step)),
            ("_reserved", size_of_val(&s._reserved)),
            ("coll_floor_bits", size_of_val(&s.coll_floor_bits)),
            ("_nhat_lag_0", size_of_val(&s._nhat_lag_0)),
            ("_nhat_lag_1", size_of_val(&s._nhat_lag_1)),
            ("_nhat_lag_2", size_of_val(&s._nhat_lag_2)),
            ("_dmin_d2", size_of_val(&s._dmin_d2)),
            ("_march_bits", size_of_val(&s._march_bits)),
            ("_tail", size_of_val(&s._tail)),
        ]
    }

    /// Padding is declared, never implicit: the members, the declared tail included, fill the struct, with no implicit
    /// padding at `what`'s precision.
    fn check_no_implicit_padding(what: &str, members: &[(&'static str, usize)], size: usize) {
        let sum: usize = members.iter().map(|(_, s)| s).sum();
        assert_eq!(
            sum,
            size,
            "{what} has {} B of implicit padding (members {members:?})",
            size as isize - sum as isize
        );
    }

    /// §1 "Layout at a `Real` of `w` bytes": the tail padding each width needs is declared, never implicit,
    /// `(size − end)/4` u32s, empty at f32 and at f64; nothing is implicit at either instantiation.
    #[test]
    fn payload_padding_is_declared_at_every_instantiation() {
        check_no_implicit_padding(
            "SimStateFTLE<f32>",
            &ftle_member_sizes::<f32>(),
            size_of::<SimStateFTLEOf<f32>>(),
        );
        check_no_implicit_padding(
            "SimStateBase<f32>",
            &base_member_sizes::<f32>(),
            size_of::<SimStateBaseOf<f32>>(),
        );
        check_no_implicit_padding(
            "SimStateFTLE<f64>",
            &ftle_member_sizes::<f64>(),
            size_of::<SimStateFTLEOf<f64>>(),
        );
        check_no_implicit_padding(
            "SimStateBase<f64>",
            &base_member_sizes::<f64>(),
            size_of::<SimStateBaseOf<f64>>(),
        );
        let tails = [
            size_of_val(&SimStateFTLEOf::<f32>::default()._tail),
            size_of_val(&SimStateBaseOf::<f32>::default()._tail),
            size_of_val(&SimStateFTLEOf::<f64>::default()._tail),
            size_of_val(&SimStateBaseOf::<f64>::default()._tail),
        ];
        assert_eq!(
            tails,
            [0, 0, 0, 0],
            "the declared tails are not §1's (empty at f32 and at f64)"
        );
    }

    negative_control!(
    payload_padding_is_declared_at_every_instantiation,
    "the f64 members without the lagged register's last Real, the struct's last 8 B, leave them unaccounted (the \
     declared tail, which this control dropped before is empty at f64 now)",
    expected = "B of implicit padding",
    {
        let members: Vec<_> = ftle_member_sizes::<f64>()
            .into_iter()
            .filter(|(n, _)| *n != "_nhat_lag_2")
            .collect();
        check_no_implicit_padding(
            "SimStateFTLE<f64>",
            &members,
            size_of::<SimStateFTLEOf<f64>>(),
        )
    }
);

    /// §1 "Which fields follow `Real`": the members that are f32 in §1's block. Every other member keeps its width.
    const FOLLOWS_REAL: [&str; 14] = [
        "r",
        "p",
        "r_sh",
        "p_sh",
        "S",
        "theta",
        "mean_y",
        "C_ty",
        "E_0",
        "Lz_0",
        "closure_min",
        "_nhat_lag_0",
        "_nhat_lag_1",
        "_nhat_lag_2",
    ];

    /// Between the instantiation `narrow` (`wn`-byte `Real`) and `wide` (`ww`-byte), each member that follows the `Real`
    /// scales by `ww / wn` exactly and each other one (but the tail) keeps its width.
    fn check_scaling(
        narrow: &[(&'static str, usize)],
        wn: usize,
        wide: &[(&'static str, usize)],
        ww: usize,
    ) {
        assert_eq!(narrow.len(), wide.len());
        for (&(name, n), &(_, w)) in narrow.iter().zip(wide) {
            if name == "_tail" {
                continue;
            }
            if FOLLOWS_REAL.contains(&name) {
                assert_eq!(
                w * wn,
                n * ww,
                "`{name}` is {n} B at a {wn}-B Real and {w} B at a {ww}-B Real: it does not follow the Real"
            );
            } else {
                assert_eq!(w, n, "`{name}` changed width with the Real ({n} B, {w} B)");
            }
        }
    }

    /// The width is a function of the `Real`: from f32 to f64 exactly §1's float members double and the
    /// packed words, counter and u16s keep their widths; the f32 structs are the generic ones at f32, not a separate
    /// hardcoded declaration.
    #[test]
    fn payload_width_follows_the_real() {
        check_scaling(
            &ftle_member_sizes::<f32>(),
            size_of::<f32>(),
            &ftle_member_sizes::<f64>(),
            size_of::<f64>(),
        );
        check_scaling(
            &base_member_sizes::<f32>(),
            size_of::<f32>(),
            &base_member_sizes::<f64>(),
            size_of::<f64>(),
        );
        // The fixed-width members hold §1's widths: u32 words and counter, u16 step index and reserve, and the
        // collision floor's u32 record.
        let fixed: Vec<(&str, usize)> = ftle_member_sizes::<f64>()
            .into_iter()
            .filter(|(n, _)| !FOLLOWS_REAL.contains(n) && *n != "_tail")
            .collect();
        assert_eq!(
            fixed,
            [
                ("packed_a", 4),
                ("packed_b", 4),
                ("times", 4),
                ("total_substeps", 4),
                ("budget_bits", 4),
                ("dE_reg", 4),
                ("closure_step", 2),
                ("_reserved", 2),
                ("coll_floor_bits", 4),
                ("_dmin_d2", 4),
                ("_march_bits", 4)
            ],
            "the fixed-width members are not §1's"
        );
        assert_eq!(
            (TypeId::of::<SimStateFTLE>(), TypeId::of::<SimStateBase>()),
            (
                TypeId::of::<SimStateFTLEOf<f32>>(),
                TypeId::of::<SimStateBaseOf<f32>>()
            ),
            "the f32 structs are not the generic structs at f32"
        );
    }

    negative_control!(
        payload_width_follows_the_real,
        "the f64 member sizes given as the narrow side against themselves at twice the width",
        expected = "does not follow the Real",
        check_scaling(
            &ftle_member_sizes::<f64>(),
            size_of::<f32>(),
            &ftle_member_sizes::<f64>(),
            size_of::<f64>(),
        )
    );

    /// §1 "Layout at a `Real` of `w` bytes": a struct storing `reals` `Real`s, the lagged register's three among them,
    /// ends at `reals·w + 40` (32 B of u32s, the budget word, the regularised drift and the re-boot's two last among
    /// them, 4 B of u16s and the collision floor's 4 B record) and is aligned to 8 or to the `Real`'s alignment if
    /// greater.
    fn s1_size(reals: usize, w: usize, align: usize) -> usize {
        (reals * w + 40).next_multiple_of(align.max(8))
    }

    /// A generated row: the `Real`'s name, size and alignment, and each struct's `(name, size, alignment)` at it.
    type Row = (
        &'static str,
        usize,
        usize,
        [(&'static str, usize, usize); 2],
    );

    /// Each row of the generated table is §1's width function at the row's `Real` size and alignment.
    fn check_rows(rows: &[Row]) {
        for (real, w, a, structs) in rows {
            let want = [
                ("SimStateFTLE", s1_size(34, *w, *a), *a.max(&8)),
                ("SimStateBase", s1_size(22, *w, *a), *a.max(&8)),
            ];
            assert_eq!(
                structs, &want,
                "the {real} row is not dd_simstate_payload §1's width function at w = {w}"
            );
        }
    }

    /// The generated precision rows are f32, f64 and the DoubleF64 stub (a pair of f64s, 16 B aligned to 8; §1 "The
    /// DoubleF64 stub row"); each row's sizes are §1's function of its width (584 B and 392 B for DoubleF64); and the
    /// instantiated rows are the instantiated types' sizes.
    #[test]
    fn payload_rows_are_the_width_function() {
        let rows: Vec<Row> = PAYLOAD_LAYOUTS
            .iter()
            .map(|r| (r.real, r.real_size, r.real_align, r.structs))
            .collect();
        let heads: Vec<_> = PAYLOAD_LAYOUTS
            .iter()
            .map(|r| (r.real, r.real_size, r.real_align, r.instantiated))
            .collect();
        assert_eq!(
            heads,
            [
                ("f32", size_of::<f32>(), align_of::<f32>(), true),
                ("f64", size_of::<f64>(), align_of::<f64>(), true),
                ("DoubleF64", 2 * size_of::<f64>(), align_of::<f64>(), false),
            ],
            "the precision rows are not f32, f64 and the DoubleF64 stub"
        );
        check_rows(&rows);
        assert_eq!(
            (rows[2].3[0].1, rows[2].3[1].1),
            (584, 392),
            "the DoubleF64 row is not §1's 584 B and 392 B"
        );
        assert_eq!(
            [rows[0].3, rows[1].3],
            [
                [
                    (
                        "SimStateFTLE",
                        size_of::<SimStateFTLEOf<f32>>(),
                        align_of::<SimStateFTLEOf<f32>>()
                    ),
                    (
                        "SimStateBase",
                        size_of::<SimStateBaseOf<f32>>(),
                        align_of::<SimStateBaseOf<f32>>()
                    ),
                ],
                [
                    (
                        "SimStateFTLE",
                        size_of::<SimStateFTLEOf<f64>>(),
                        align_of::<SimStateFTLEOf<f64>>()
                    ),
                    (
                        "SimStateBase",
                        size_of::<SimStateBaseOf<f64>>(),
                        align_of::<SimStateBaseOf<f64>>()
                    ),
                ],
            ],
            "an instantiated row differs from the type it describes"
        );
    }

    negative_control!(
    payload_rows_are_the_width_function,
    "the DoubleF64 row's sizes claimed at an f64's width, as a width hardcoded below the Real would give",
    expected = "is not dd_simstate_payload §1's width function",
    {
        let r = &PAYLOAD_LAYOUTS[2];
        check_rows(&[(r.real, 8, r.real_align, r.structs)])
    }
);
}

/// The generic `ICDescriptor`, written from the rule that the payload width is a function of the `Real` type, never
/// hardcoded to f32, for `SimState` and `ICDescriptor` both, the descriptor's 64 B being its f32 instantiation
/// (checked by instantiating for f32 and f64 and the DoubleF64 stub row, widths from `size_of::<Real>()`, the layout
/// generated per precision, 64 B with declared padding at f32), and from the layout's definition in
/// dd_generation_root §3.6 ("Layout at a `Real` of `w` bytes": the twelve fields, in §3.6's order, are `Real`s at
/// `k·w`; `_pad`, four u32s, 16 B, at `12w`; aligned to `Real`'s alignment; size `12w + 16`, the declared `_tail`
/// empty; the table's 64 B / 112 B / 208 B rows). Every offset and size below is §3.6's text, not the generated
/// file's. Each test registers a negative control.
mod generic_descriptor {
    use std::any::{Any, TypeId};
    use std::mem::{align_of, offset_of, size_of, size_of_val};

    use kernel::payload::{ICDescriptor, ICDescriptorOf, PayloadReal, PAYLOAD_LAYOUTS};
    use validation::negative_control;

    /// §3.6's twelve fields, in its order.
    const FIELDS: [&str; 12] = [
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

    /// `ICDescriptorOf<R>`'s layout as built: each member's (name, offset, size, type), `_pad` and `_tail` included, in
    /// declaration order, and the struct's size and alignment.
    type Built = (Vec<(&'static str, usize, usize, TypeId)>, usize, usize);

    fn type_of<T: Any>(_: &T) -> TypeId {
        TypeId::of::<T>()
    }

    fn built<R: PayloadReal + Any>() -> Built {
        type D<R> = ICDescriptorOf<R>;
        let d = D::<R>::default();
        let members = vec![
            (
                "m0",
                offset_of!(D<R>, m0),
                size_of_val(&d.m0),
                type_of(&d.m0),
            ),
            (
                "m1",
                offset_of!(D<R>, m1),
                size_of_val(&d.m1),
                type_of(&d.m1),
            ),
            (
                "m2",
                offset_of!(D<R>, m2),
                size_of_val(&d.m2),
                type_of(&d.m2),
            ),
            (
                "q_mass",
                offset_of!(D<R>, q_mass),
                size_of_val(&d.q_mass),
                type_of(&d.q_mass),
            ),
            (
                "rho_mag",
                offset_of!(D<R>, rho_mag),
                size_of_val(&d.rho_mag),
                type_of(&d.rho_mag),
            ),
            (
                "lambda_mag",
                offset_of!(D<R>, lambda_mag),
                size_of_val(&d.lambda_mag),
                type_of(&d.lambda_mag),
            ),
            (
                "rho_ratio",
                offset_of!(D<R>, rho_ratio),
                size_of_val(&d.rho_ratio),
                type_of(&d.rho_ratio),
            ),
            (
                "rho_angle",
                offset_of!(D<R>, rho_angle),
                size_of_val(&d.rho_angle),
                type_of(&d.rho_angle),
            ),
            (
                "K_0",
                offset_of!(D<R>, K_0),
                size_of_val(&d.K_0),
                type_of(&d.K_0),
            ),
            (
                "V_0",
                offset_of!(D<R>, V_0),
                size_of_val(&d.V_0),
                type_of(&d.V_0),
            ),
            (
                "virial_ratio",
                offset_of!(D<R>, virial_ratio),
                size_of_val(&d.virial_ratio),
                type_of(&d.virial_ratio),
            ),
            (
                "r_min_pair_0",
                offset_of!(D<R>, r_min_pair_0),
                size_of_val(&d.r_min_pair_0),
                type_of(&d.r_min_pair_0),
            ),
            (
                "_pad",
                offset_of!(D<R>, _pad),
                size_of_val(&d._pad),
                type_of(&d._pad),
            ),
            (
                "_tail",
                offset_of!(D<R>, _tail),
                size_of_val(&d._tail),
                TypeId::of::<()>(),
            ),
        ];
        (members, size_of::<D<R>>(), align_of::<D<R>>())
    }

    /// §3.6 "Layout at a `Real` of `w` bytes" at a `Real` of `w` bytes aligned to `a`, with the `Real`'s type `real`:
    /// field `k` a `Real` at `k·w`; `_pad` four u32s at `12w`; `_tail` empty at `12w + 16`; size `12w + 16`; alignment
    /// `a`.
    fn s3_6(w: usize, a: usize, real: TypeId) -> Built {
        let mut members: Vec<(&'static str, usize, usize, TypeId)> = FIELDS
            .iter()
            .enumerate()
            .map(|(k, &n)| (n, k * w, w, real))
            .collect();
        members.push(("_pad", 12 * w, 16, TypeId::of::<[u32; 4]>()));
        members.push(("_tail", 12 * w + 16, 0, TypeId::of::<()>()));
        (members, 12 * w + 16, a)
    }

    fn check_layout(what: &str, got: Built, want: Built) {
        assert_eq!(
            got, want,
            "{what}'s layout is not dd_generation_root §3.6's"
        );
    }

    /// Every member of `ICDescriptor` at f32 and at f64 sits where §3.6 puts it, each field a `Real` of that width, the
    /// padding four u32s, the tail empty; 64 B aligned to 4 at f32, 112 B aligned to 8 at f64.
    #[test]
    fn descriptor_layout_is_generation_root_3_6() {
        check_layout(
            "ICDescriptor<f32>",
            built::<f32>(),
            s3_6(4, 4, TypeId::of::<f32>()),
        );
        check_layout(
            "ICDescriptor<f64>",
            built::<f64>(),
            s3_6(8, 8, TypeId::of::<f64>()),
        );
        // §3.6's table, as written.
        assert_eq!(
            [
                (
                    size_of::<ICDescriptorOf<f32>>(),
                    align_of::<ICDescriptorOf<f32>>()
                ),
                (
                    size_of::<ICDescriptorOf<f64>>(),
                    align_of::<ICDescriptorOf<f64>>()
                ),
            ],
            [(64, 4), (112, 8)],
            "ICDescriptor is not §3.6's 64 B at f32 and 112 B at f64"
        );
    }

    negative_control!(
        descriptor_layout_is_generation_root_3_6,
        "the f64 descriptor held to the f32 layout, as a descriptor hardcoded to f32 would be",
        expected = "layout is not dd_generation_root §3.6's",
        check_layout(
            "ICDescriptor<f64>",
            built::<f64>(),
            s3_6(4, 4, TypeId::of::<f32>())
        )
    );

    /// The members, `_pad` and `_tail` included, fill the struct: no implicit padding at either instantiation.
    fn check_no_implicit_padding(what: &str, b: &Built) {
        let sum: usize = b.0.iter().map(|m| m.2).sum();
        assert_eq!(
            sum,
            b.1,
            "{what} has {} B of implicit padding",
            b.1 as isize - sum as isize
        );
    }

    #[test]
    fn descriptor_padding_is_declared_at_every_instantiation() {
        check_no_implicit_padding("ICDescriptor<f32>", &built::<f32>());
        check_no_implicit_padding("ICDescriptor<f64>", &built::<f64>());
    }

    negative_control!(
        descriptor_padding_is_declared_at_every_instantiation,
        "the f64 descriptor's members without its declared `_pad` leave 16 B unaccounted",
        expected = "B of implicit padding",
        {
            let (m, size, align) = built::<f64>();
            let m = m.into_iter().filter(|x| x.0 != "_pad").collect();
            check_no_implicit_padding("ICDescriptor<f64>", &(m, size, align))
        }
    );

    /// The descriptor's 64 B is its f32 instantiation: the f32 `ICDescriptor` is the generic struct at f32, not a separate
    /// declaration, and an f64 value not representable at f32 survives in the f64 descriptor's fields (they are stored at
    /// the `Real`'s width, so `E₀ = K_0 + V_0` can be formed at it).
    fn check_f32_is_the_instantiation(f32_named: TypeId) {
        assert_eq!(
            f32_named,
            TypeId::of::<ICDescriptorOf<f32>>(),
            "ICDescriptor is not ICDescriptorOf<f32>"
        );
    }

    #[test]
    fn descriptor_f32_is_the_generic_at_f32() {
        check_f32_is_the_instantiation(TypeId::of::<ICDescriptor>());
        assert_eq!(
            size_of::<ICDescriptor>(),
            64,
            "ICDescriptor at f32 is not 64 B"
        );
        let fine = 1.0 + f64::EPSILON;
        assert_ne!(fine as f32 as f64, fine);
        let d = ICDescriptorOf::<f64> {
            K_0: fine,
            V_0: -fine,
            ..Default::default()
        };
        assert_eq!(
            (d.K_0, d.V_0, d.K_0 + d.V_0),
            (fine, -fine, 0.0),
            "the f64 descriptor does not store its fields at f64"
        );
    }

    negative_control!(
        descriptor_f32_is_the_generic_at_f32,
        "the f64 instantiation offered as the f32 ICDescriptor",
        expected = "ICDescriptor is not ICDescriptorOf<f32>",
        check_f32_is_the_instantiation(TypeId::of::<ICDescriptorOf<f64>>())
    );

    /// §3.6's size at a `Real` of `w` bytes aligned to `a`: `12w + 16`, rounded up to `a` (§3.6: a multiple of it at
    /// every row, so the rounding adds nothing).
    fn s3_6_size(w: usize, a: usize) -> usize {
        (12 * w + 16).next_multiple_of(a)
    }

    /// Each generated row's `descriptor` is §3.6's width function at the row's `Real` size and alignment.
    /// A generated row: the `Real`'s name, size and alignment, and its `descriptor` as `(name, size, alignment)`.
    type Row = (&'static str, usize, usize, (&'static str, usize, usize));

    fn check_rows(rows: &[Row]) {
        for (real, w, a, d) in rows {
            assert_eq!(
            *d,
            ("ICDescriptor", s3_6_size(*w, *a), *a),
            "the {real} row's ICDescriptor is not dd_generation_root §3.6's width function at w = {w}"
        );
        }
    }

    /// The generated rows carry `ICDescriptor`'s layout per precision, f32, f64 and the
    /// DoubleF64 stub (16 B aligned to 8): §3.6's table, 64 B, 112 B and 208 B; the instantiated rows are the types'.
    #[test]
    fn descriptor_rows_are_the_width_function() {
        let rows: Vec<_> = PAYLOAD_LAYOUTS
            .iter()
            .map(|r| (r.real, r.real_size, r.real_align, r.descriptor))
            .collect();
        assert_eq!(
            rows.iter().map(|r| (r.0, r.1, r.2)).collect::<Vec<_>>(),
            [("f32", 4, 4), ("f64", 8, 8), ("DoubleF64", 16, 8)],
            "the precision rows are not f32, f64 and the DoubleF64 stub"
        );
        check_rows(&rows);
        assert_eq!(
            rows.iter().map(|r| r.3).collect::<Vec<_>>(),
            [
                ("ICDescriptor", 64, 4),
                ("ICDescriptor", 112, 8),
                ("ICDescriptor", 208, 8)
            ],
            "the ICDescriptor rows are not §3.6's table"
        );
        assert_eq!(
            [rows[0].3, rows[1].3],
            [
                (
                    "ICDescriptor",
                    size_of::<ICDescriptorOf<f32>>(),
                    align_of::<ICDescriptorOf<f32>>()
                ),
                (
                    "ICDescriptor",
                    size_of::<ICDescriptorOf<f64>>(),
                    align_of::<ICDescriptorOf<f64>>()
                ),
            ],
            "an instantiated row's ICDescriptor differs from the type it describes"
        );
    }

    negative_control!(
    descriptor_rows_are_the_width_function,
    "the DoubleF64 row's descriptor claimed at an f64's width, as a width hardcoded below the Real would give",
    expected = "is not dd_generation_root §3.6's width function",
    {
        let r = &PAYLOAD_LAYOUTS[2];
        check_rows(&[(r.real, 8, r.real_align, r.descriptor)])
    }
);
}
