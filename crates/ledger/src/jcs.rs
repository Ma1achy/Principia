//! JCS, RFC 8785's canonical JSON, as far as the workspace writes it: a number and a string. The engine's canonical
//! serialisation and the Print graph's files are both written with these two, so their bytes agree.

/// An f64 in JCS's number format (RFC 8785 §3.2.2.3, ECMAScript's Number-to-String): `0` for both zeros; otherwise
/// the shortest digits d₁…d_k that read back to the same f64 (the nearest of them, ties to even), with n the position
/// of the decimal point (the value is 0.d₁…d_k × 10ⁿ): plain digits and n − k zeros when k ≤ n ≤ 21; the point after
/// the n-th digit when 0 < n ≤ 21; `0.`, −n zeros and the digits when −6 < n ≤ 0; otherwise d₁, `.` and d₂…d_k when
/// k > 1, `e`, the sign of n − 1 (`+` or `-`) and its magnitude (`1e+21`, `1.5e-7`). A negative value has `-` before
/// it. NaN and the infinities have no JSON form, and are an error.
pub fn number(value: f64) -> Result<String, String> {
    if !value.is_finite() {
        return Err(format!(
            "{value} has no JSON form, so no canonical serialisation"
        ));
    }
    if value == 0.0 {
        return Ok("0".to_owned());
    }
    // ryu's shortest round-trip digits, nearest with ties to even (RFC 8785 §3.2.2.3 names it), read out of its text.
    let mut buffer = ryu::Buffer::new();
    let text = buffer.format_finite(value.abs());
    let (mantissa, exponent) = match text.split_once('e') {
        Some((m, e)) => (m, e.parse::<isize>().map_err(|e| e.to_string())?),
        None => (text, 0),
    };
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let all = format!("{int}{frac}");
    let significant = all.trim_start_matches('0');
    let digits = significant.trim_end_matches('0');
    // The value is 0.d₁…d_k × 10ⁿ: the point sits after `int`, moved by the exponent, less the leading zeros dropped.
    // Each length is a few tens of characters at most, so the casts are exact.
    let k = digits.len() as isize;
    let n = int.len() as isize + exponent - (all.len() - significant.len()) as isize;
    let mut out = String::new();
    if value < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(digits);
        out.push_str(&"0".repeat((n - k).unsigned_abs()));
    } else if 0 < n && n <= 21 {
        let (before, after) = digits.split_at(n.unsigned_abs());
        out.push_str(before);
        out.push('.');
        out.push_str(after);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        out.push_str(&"0".repeat(n.unsigned_abs()));
        out.push_str(digits);
    } else {
        let (first, rest) = digits.split_at(1);
        out.push_str(first);
        if !rest.is_empty() {
            out.push('.');
            out.push_str(rest);
        }
        let e = n - 1;
        out.push('e');
        out.push(if e < 0 { '-' } else { '+' });
        out.push_str(&e.unsigned_abs().to_string());
    }
    Ok(out)
}

/// A string as JCS writes it (RFC 8785 §3.2.2.2): `"` and `\` escaped; the controls U+0000 to U+001F as `\b`, `\t`,
/// `\n`, `\f`, `\r` or `\u00xx` in lower-case hex; every other character as itself.
pub fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{08}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{0c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
