//! Java-exact number formatting and parsing.
//!
//! `Double.toString` / `Float.toString` (JDK 19+ algorithm): the shortest
//! decimal digit string that round-trips, ties broken toward the value
//! closest to the true value with even last digit — exactly the rule the
//! `ryu` crate implements, so digits come from ryu and are re-rendered in
//! Java's presentation forms (decimal inside [1e-3, 1e7), scientific
//! `d.dddEn` outside).

/// Formats a f64 exactly like Java `Double.toString`.
pub fn java_double_to_string(v: f64) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let neg = v < 0.0 || (v == 0.0 && v.is_sign_negative());
    let a = v.abs();
    let (digits, exp10) = shortest_digits_f64(a);
    render(neg, &digits, exp10)
}

/// Formats a f32 exactly like Java `Float.toString`.
pub fn java_float_to_string(v: f32) -> String {
    if v.is_nan() {
        return "NaN".to_string();
    }
    if v.is_infinite() {
        return if v > 0.0 { "Infinity" } else { "-Infinity" }.to_string();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0.0" } else { "0.0" }.to_string();
    }
    let neg = v < 0.0;
    let a = v.abs();
    let (digits, exp10) = shortest_digits_f32(a);
    render(neg, &digits, exp10)
}

/// Renders digits + decimal exponent in Java's presentation.
/// `exp10 = floor(log10(a))`: a ∈ [10^exp10, 10^(exp10+1)).
/// Decimal form iff -3 <= exp10 <= 6 (a ∈ [1e-3, 1e7)).
fn render(neg: bool, digits: &[u8], exp10: i32) -> String {
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    let n = digits.len();
    debug_assert!(n >= 1);
    if exp10 >= -3 && exp10 <= 6 {
        // Decimal form.
        let int_len = (exp10 + 1) as isize; // digits before the point
        if int_len >= n as isize {
            // e.g. digits="123", exp10=4 -> 12300
            out.push_str(&digits.iter().map(|d| (d + b'0') as char).collect::<String>());
            for _ in 0..(int_len - n as isize) {
                out.push('0');
            }
            out.push_str(".0");
        } else if int_len > 0 {
            let i = int_len as usize;
            out.extend(digits.iter().map(|d| (d + b'0') as char).take(i));
            out.push('.');
            out.extend(digits.iter().map(|d| (d + b'0') as char).skip(i));
        } else {
            // 0.000ddd
            out.push_str("0.");
            for _ in 0..(-int_len) {
                out.push('0');
            }
            out.extend(digits.iter().map(|d| (d + b'0') as char));
        }
    } else {
        // Scientific: d.dddEn
        out.push((digits[0] + b'0') as char);
        if n > 1 {
            out.push('.');
            out.extend(digits.iter().map(|d| (d + b'0') as char).skip(1));
        } else {
            out.push_str(".0");
        }
        out.push('E');
        out.push_str(&exp10.to_string());
    }
    out
}

/// Returns (digits, exp10) with digits = shortest round-trip decimal
/// digits (no leading zero), exp10 = floor(log10(|v|)).
///
/// HotSpot renders at least TWO significant digits; when ryu's shortest
/// form has one digit, we extend to the two-digit decimal closest to the
/// value that still round-trips (e.g. `5E-324` -> `4.9E-324`, exactly as
/// HotSpot prints `Double.MIN_VALUE`).
fn shortest_digits_f64(a: f64) -> (Vec<u8>, i32) {
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(a);
    let (digits, exp10) = parse_scientific(s).expect("ryu output parseable");
    if a.to_bits() & 0x7FF0_0000_0000_0000 == 0 && digits.len() == 1 {
        if let Some((d, e)) = two_digit_subnormal_f64(a, java_parse_double) {
            return (d, e);
        }
    }
    (digits, exp10)
}

fn shortest_digits_f32(a: f32) -> (Vec<u8>, i32) {
    let mut buf = ryu::Buffer::new();
    let s = buf.format_finite(a);
    let (digits, exp10) = parse_scientific(s).expect("ryu output parseable");
    if a.to_bits() & 0x7F80_0000 == 0 && digits.len() == 1 {
        if let Some((d, e)) = two_digit_subnormal_f32(a, java_parse_float) {
            return (d, e);
        }
    }
    (digits, exp10)
}

/// Parses ryu's output ("1.23e4", "123", "1e-3") into (digits, exp10)
/// where the value = digits × 10^(exp10 - len + 1).
fn parse_scientific(s: &str) -> Option<(Vec<u8>, i32)> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut digits = Vec::new();
    let mut exp10: i32 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        digits.push(bytes[i] - b'0');
        i += 1;
    }
    let mut point = digits.len() as i32;
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            digits.push(bytes[i] - b'0');
            i += 1;
        }
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        i += 1;
        let neg = if i < bytes.len() && bytes[i] == b'-' {
            i += 1;
            true
        } else {
            if i < bytes.len() && bytes[i] == b'+' {
                i += 1;
            }
            false
        };
        let mut e: i32 = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            e = e * 10 + (bytes[i] - b'0') as i32;
            i += 1;
        }
        exp10 = if neg { -e } else { e };
    }
    while digits.len() > 1 && *digits.last().unwrap() == 0 {
        digits.pop();
    }
    let mut lead = 0;
    while lead < digits.len() && digits[lead] == 0 {
        lead += 1;
    }
    if lead == digits.len() {
        return Some((vec![0], 0));
    }
    if lead > 0 {
        digits.drain(0..lead);
        point -= lead as i32;
    }
    // value = digits × 10^(point - len + exp10) → exp10' = point + exp10 - 1
    let e = point + exp10 - 1;
    Some((digits, e))
}

/// HotSpot renders subnormals with at least two significant digits: the
/// correctly rounded 2-digit decimal of the value, if it round-trips
/// (`Double.MIN_VALUE` -> `4.9E-324`), otherwise the nearest 2-digit
/// decimal that does. RyU's 1-digit shortest form is replaced.
fn two_digit_subnormal_f64(a: f64, parse: fn(&str) -> Option<f64>) -> Option<(Vec<u8>, i32)> {
    let s = format!("{:.1e}", a); // correctly rounded 2-digit mantissa
    let (dg, e10) = parse_scientific(&s)?;
    let rt = |dg: &Vec<u8>, e10: i32| -> bool { parse(&render(false, dg, e10)) == Some(a) };
    if rt(&dg, e10) {
        return Some((dg, e10));
    }
    let m0 = (dg[0] * 10 + dg[1]) as i32;
    for step in 1..=10i32 {
        for m in [m0 + step, m0 - step] {
            if !(10..=99).contains(&m) {
                continue;
            }
            let (d2, e2) = mant_to_digits(m, e10);
            if rt(&d2, e2) {
                return Some((d2, e2));
            }
        }
    }
    None
}

fn two_digit_subnormal_f32(a: f32, parse: fn(&str) -> Option<f32>) -> Option<(Vec<u8>, i32)> {
    let s = format!("{:.1e}", a);
    let (dg, e10) = parse_scientific(&s)?;
    let rt = |dg: &Vec<u8>, e10: i32| -> bool { parse(&render(false, dg, e10)) == Some(a) };
    if rt(&dg, e10) {
        return Some((dg, e10));
    }
    let m0 = (dg[0] * 10 + dg[1]) as i32;
    for step in 1..=10i32 {
        for m in [m0 + step, m0 - step] {
            if !(10..=99).contains(&m) {
                continue;
            }
            let (d2, e2) = mant_to_digits(m, e10);
            if rt(&d2, e2) {
                return Some((d2, e2));
            }
        }
    }
    None
}

/// 2-digit mantissa integer (10..=99) to (digits, exp10), with carry/borrow.
fn mant_to_digits(m: i32, e10: i32) -> (Vec<u8>, i32) {
    match m {
        100 => (vec![1, 0], e10 + 1),
        _ => (vec![(m / 10) as u8, (m % 10) as u8], e10),
    }
}

/// Java-compatible `Double.parseDouble` for the common decimal grammar
/// plus NaN/Infinity. Returns None if invalid per Java rules (callers
/// throw NumberFormatException).
pub fn java_parse_double(s: &str) -> Option<f64> {
    parse_fp(s, false)
}

pub fn java_parse_float(s: &str) -> Option<f32> {
    parse_fp(s, true).map(|v| v as f32)
}

fn parse_fp(s: &str, is_float: bool) -> Option<f64> {
    // Java grammar (parseDouble/parseFloat ignore leading & trailing
    // whitespace — FloatingDecimal trims):
    //   [+-]? ( "Infinity" | "NaN" | digits [ . [digits] ] [ (e|E) [+-]? digits ] [fFdD]? | . digits ... )
    let s = s.trim();
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = match b[0] {
        b'-' => {
            i = 1;
            true
        }
        b'+' => {
            i = 1;
            false
        }
        _ => false,
    };
    let rest = &s[i..];
    if rest == "NaN" {
        return Some(f64::NAN);
    }
    if rest == "Infinity" {
        return Some(if neg { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    // Reject anything Java would reject that Rust accepts.
    let lower = rest.to_ascii_lowercase();
    for bad in ["inf", "nan", "_", "0x"] {
        if lower.contains(bad) {
            // "0x" handled below for hex floats; placeholder.
            if bad != "0x" {
                return None;
            }
        }
    }
    // Validate the decimal grammar manually.
    let (mant, exp): (&str, i64) = {
        let epos = rest.find(|c| c == 'e' || c == 'E');
        match epos {
            Some(p) => {
                let exp_s = &rest[p + 1..];
                let (sign, digits) = match exp_s.as_bytes().first() {
                    Some(b'+') => (1, &exp_s[1..]),
                    Some(b'-') => (-1, &exp_s[1..]),
                    _ => (1, exp_s),
                };
                if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                    return None;
                }
                let mut e: i64 = 0;
                for c in digits.bytes() {
                    e = e.saturating_mul(10).saturating_add((c - b'0') as i64);
                }
                (&rest[..p], sign * e)
            }
            None => (rest, 0),
        }
    };
    let mant_clean = mant.strip_suffix(['f', 'F', 'd', 'D']).unwrap_or(mant);
    if mant_clean.is_empty() {
        return None;
    }
    // digits [. digits] | . digits
    let (int_part, frac_part) = match mant_clean.split_once('.') {
        Some((a, b2)) => (a, b2),
        None => (mant_clean, ""),
    };
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    if !int_part.bytes().all(|c| c.is_ascii_digit()) || !frac_part.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Build canonical scientific string for Rust parse.
    let mut norm = String::with_capacity(rest.len() + 8);
    if int_part.is_empty() {
        norm.push('0');
    } else {
        norm.push_str(int_part);
    }
    if !frac_part.is_empty() {
        norm.push('.');
        norm.push_str(frac_part);
    }
    if exp != 0 {
        norm.push('e');
        norm.push_str(&exp.to_string());
    }
    let v: f64 = norm.parse().ok()?;
    let v = if neg { -v } else { v };
    if is_float {
        Some(v as f32 as f64)
    } else {
        Some(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubles_match_java() {
        let cases: Vec<(f64, &str)> = vec![
            (0.0, "0.0"),
            (-0.0, "-0.0"),
            (1.0, "1.0"),
            (-1.0, "-1.0"),
            (1.5, "1.5"),
            (0.5, "0.5"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (1e7, "1.0E7"),
            (9999999.0, "9999999.0"),
            (1.0E7, "1.0E7"),
            (12345678.0, "1.2345678E7"),
            (f64::MAX, "1.7976931348623157E308"),
            (f64::from_bits(1), "4.9E-324"),
            (f64::MIN_POSITIVE, "2.2250738585072014E-308"),
            (0.1, "0.1"),
            (1.1, "1.1"),
            (2.0 / 3.0, "0.6666666666666666"),
            (100.0, "100.0"),
            (3.14159, "3.14159"),
            (-2.5e-10, "-2.5E-10"),
            (123456.789, "123456.789"),
            (1e-3, "0.001"),
        ];
        // Values probed against HotSpot 21 (see docs/RESULTS.md):
        let hs_cases: Vec<(u64, &str)> = vec![
            (1, "4.9E-324"),
            (2, "9.9E-324"),
            (3, "1.5E-323"),
            (5, "2.5E-323"),
            (10, "4.9E-323"),
            (100, "4.94E-322"),
            (1000, "4.94E-321"),
            (4095, "2.023E-320"),
            (4096, "2.0237E-320"),
            (4915, "2.4283E-320"),
            (4916, "2.429E-320"),
            (8192, "4.0474E-320"),
            (10000, "4.9407E-320"),
            (300000, "1.482197E-318"),
            (1000000, "4.940656E-318"),
            (2000000, "9.881313E-318"),
            (4503599627370495, "2.225073858507201E-308"),
        ];
        for (bits, want) in hs_cases {
            let v = f64::from_bits(bits);
            assert_eq!(java_double_to_string(v), want, "bits {bits}");
        }
        let hs_f32: Vec<(u32, &str)> = vec![
            (1, "1.4E-45"),
            (2, "2.8E-45"),
            (3, "4.2E-45"),
            (5, "7.0E-45"),
            (10, "1.4E-44"),
            (100, "1.4E-43"),
            (1000, "1.401E-42"),
            (8388606, "1.1754941E-38"),
            (8388607, "1.1754942E-38"),
            (8388608, "1.1754944E-38"),
            (16777215, "2.3509886E-38"),
        ];
        for (bits, want) in hs_f32 {
            let v = f32::from_bits(bits);
            assert_eq!(java_float_to_string(v), want, "fbits {bits}");
        }
        for (v, want) in cases {
            assert_eq!(java_double_to_string(v), want, "value {v}");
        }
        assert_eq!(java_double_to_string(f64::NAN), "NaN");
        assert_eq!(java_double_to_string(f64::INFINITY), "Infinity");
        assert_eq!(java_double_to_string(f64::NEG_INFINITY), "-Infinity");
    }

    #[test]
    fn floats_match_java() {
        let cases: Vec<(f32, &str)> = vec![
            (0.0, "0.0"),
            (1.0, "1.0"),
            (1.5, "1.5"),
            (1e7f32, "1.0E7"),
            (0.001f32, "0.001"),
            (1e-4f32, "1.0E-4"),
            (f32::MAX, "3.4028235E38"),
            (0.1f32, "0.1"),
            (3.4e38f32, "3.4E38"),
        ];
        for (v, want) in cases {
            assert_eq!(java_float_to_string(v), want, "value {v}");
        }
    }

    #[test]
    fn parse_double_java_grammar() {
        assert_eq!(java_parse_double("1.5"), Some(1.5));
        assert_eq!(java_parse_double("-2"), Some(-2.0));
        assert_eq!(java_parse_double("1."), Some(1.0));
        assert_eq!(java_parse_double(".5"), Some(0.5));
        assert_eq!(java_parse_double("1e3"), Some(1000.0));
        assert_eq!(java_parse_double("1E-3"), Some(0.001));
        assert_eq!(java_parse_double("+2.5d"), Some(2.5));
        assert!(java_parse_double("NaN").unwrap().is_nan());
        assert_eq!(java_parse_double("-Infinity"), Some(f64::NEG_INFINITY));
        assert_eq!(java_parse_double(" 1.5"), Some(1.5)); // Java trims whitespace
        assert_eq!(java_parse_double("1.5 "), Some(1.5));
        assert_eq!(java_parse_double("\t2\n"), Some(2.0));
        assert_eq!(java_parse_double("1_0"), None);
        assert_eq!(java_parse_double("0x10"), None);
        assert_eq!(java_parse_double(""), None);
        assert_eq!(java_parse_double("e5"), None);
        assert_eq!(java_parse_double("1e"), None);
        assert_eq!(java_parse_double("nan"), None); // case-sensitive in Java
        assert_eq!(java_parse_double("infinity"), None);
    }

    #[test]
    fn parse_roundtrip_shortest() {
        // Java guarantees Double.parseDouble(Double.toString(x)) == x.
        for i in 0..2000u64 {
            let bits = i.wrapping_mul(0x9E3779B97F4A7C15);
            let v = f64::from_bits(bits & 0x7FEFFFFFFFFFFFFF);
            if !v.is_finite() {
                continue;
            }
            let s = java_double_to_string(v);
            let back = java_parse_double(&s).unwrap();
            assert_eq!(back.to_bits(), v.to_bits(), "roundtrip {v} via {s}");
        }
    }
}

/// IEEE-754 biased exponent (Java Math.getExponent semantics).
pub fn f32_exponent(v: f32) -> i32 {
    let b = v.to_bits();
    let e = ((b >> 23) & 0xFF) as i32 - 127;
    if (b & 0x7F80_0000) == 0x7F80_0000 { 127 } else if e == -127 { -126 } else { e }
}

pub fn f64_exponent(v: f64) -> i32 {
    let b = v.to_bits();
    let e = ((b >> 52) & 0x7FF) as i32 - 1023;
    if (b & 0x7FF0_0000_0000_0000) == 0x7FF0_0000_0000_0000 { 1023 } else if e == -1023 { -1022 } else { e }
}
