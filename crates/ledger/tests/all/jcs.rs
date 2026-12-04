//! The JCS writer (`ledger::jcs`) that the engine's canonical serialisation and the Print graph's files both write
//! with: numbers in ECMAScript's Number-to-String form, strings with the escapes RFC 8785 names. Each test has a
//! negative control.

use ledger::jcs::{number, quote};
use validation::negative_control;

/// RFC 8785's number samples, as bits and text, the corners of each branch of the format.
fn number_samples() -> Vec<(u64, &'static str)> {
    vec![
        (0x0000_0000_0000_0000, "0"),
        (0x8000_0000_0000_0000, "0"),
        (0x0000_0000_0000_0001, "5e-324"),
        (0x8000_0000_0000_0001, "-5e-324"),
        (0x7fef_ffff_ffff_ffff, "1.7976931348623157e+308"),
        (0xffef_ffff_ffff_ffff, "-1.7976931348623157e+308"),
        (0x4340_0000_0000_0000, "9007199254740992"),
        (0xc340_0000_0000_0000, "-9007199254740992"),
        (0x4430_0000_0000_0000, "295147905179352830000"),
        (0x44b5_2d02_c7e1_4af5, "9.999999999999997e+22"),
        (0x44b5_2d02_c7e1_4af6, "1e+23"),
        (0x44b5_2d02_c7e1_4af7, "1.0000000000000001e+23"),
        (0x444b_1ae4_d6e2_ef4e, "999999999999999700000"),
        (0x444b_1ae4_d6e2_ef4f, "999999999999999900000"),
        (0x444b_1ae4_d6e2_ef50, "1e+21"),
        (0x3eb0_c6f7_a0b5_ed8c, "9.999999999999997e-7"),
        (0x3eb0_c6f7_a0b5_ed8d, "0.000001"),
        (0x41b3_de43_5555_5553, "333333333.3333332"),
        (0x41b3_de43_5555_5555, "333333333.3333333"),
        (0x41b3_de43_5555_5557, "333333333.33333343"),
        (0xbecb_f647_612f_3696, "-0.0000033333333333333333"),
        (0x4314_3ff3_c1cb_0959, "1424953923781206.2"),
        (0x3ff0_0000_0000_0000, "1"),
        (0xbff8_0000_0000_0000, "-1.5"),
    ]
}

fn check_numbers(format: impl Fn(f64) -> String) {
    for (bits, text) in number_samples() {
        assert_eq!(
            format(f64::from_bits(bits)),
            text,
            "{bits:016x} is not in JCS's number format"
        );
    }
}

#[test]
fn jcs_numbers_are_written_in_ecmascripts_form() {
    check_numbers(|v| number(v).unwrap());
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(number(bad).is_err(), "{bad} has no JSON form");
    }
}

negative_control!(
    jcs_numbers_are_written_in_ecmascripts_form,
    "Rust's own float text (1e23 as 100000000000000000000000), which JCS's format is not",
    expected = "is not in JCS's number format",
    check_numbers(|v| format!("{v}"))
);

fn check_quotes(write: impl Fn(&str) -> String) {
    for (text, want) in [
        ("plain", "\"plain\""),
        ("a\"b\\c", "\"a\\\"b\\\\c\""),
        ("\u{8}\t\n\u{c}\r", "\"\\b\\t\\n\\f\\r\""),
        ("\u{1}\u{1f}", "\"\\u0001\\u001f\""),
        ("\u{7f} é/", "\"\u{7f} é/\""),
    ] {
        assert_eq!(
            write(text),
            want,
            "{text:?} is not written as JCS writes it"
        );
    }
}

#[test]
fn jcs_strings_escape_what_rfc_8785_names() {
    check_quotes(quote);
}

negative_control!(
    jcs_strings_escape_what_rfc_8785_names,
    "Rust's debug text, which escapes \\u{1} as \\u{1} and not as \\u0001",
    expected = "is not written as JCS writes it",
    check_quotes(|s| format!("{s:?}"))
);
