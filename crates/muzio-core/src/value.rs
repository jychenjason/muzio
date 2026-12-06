//! Formatting of waveform bit strings using design type information.
use crate::design::{DesignDb, TypeId};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Radix {
    Hex,
    Dec,
    Signed,
    Bin,
}

/// Formats `bits` (MSB first) in `radix`; an enum-typed value shows its name when it has one.
pub fn format(bits: &str, radix: Radix, db: &DesignDb, type_id: Option<TypeId>) -> String {
    format_as(bits, radix, db, type_id, None)
}

/// [`format`], with the names of an [`crate::alias::Alias`] first.
pub fn format_as(bits: &str, radix: Radix, db: &DesignDb, type_id: Option<TypeId>, alias: Option<&crate::alias::Alias>) -> String {
    if let Some(a) = alias.filter(|a| !a.is_empty()) {
        if let Some(name) = to_u64(bits).and_then(|n| a.get(&n)) {
            return name.clone();
        }
    }
    if let Some(t) = type_id.and_then(|id| db.type_info(id)) {
        if t.kind == "enum" {
            if let Some(n) = to_u64(bits) {
                if let Some(m) = t.members.iter().find(|m| m.value == Some(n)) {
                    return m.name.clone();
                }
            }
        }
    }
    format_radix(bits, radix)
}

/// Splits a struct value into `(field name, field bits, field type)` in declaration order.
pub fn struct_fields<'a>(bits: &str, db: &'a DesignDb, type_id: TypeId) -> Vec<(&'a str, String, Option<TypeId>)> {
    let Some(t) = db.type_info(type_id).filter(|t| t.kind == "struct") else { return vec![] };
    let w = bits.len() as u32;
    t.members
        .iter()
        .filter(|m| m.lsb + m.width <= w)
        .map(|m| {
            let hi = (w - (m.lsb + m.width)) as usize;
            (m.name.as_str(), bits[hi..hi + m.width as usize].to_string(), m.type_id)
        })
        .collect()
}

fn to_u64(bits: &str) -> Option<u64> {
    if bits.is_empty() || bits.len() > 64 {
        return None;
    }
    u64::from_str_radix(bits, 2).ok()
}

/// A value in `radix`, written as Verilog writes a number with that base: `'h1f` (no leading
/// zeros), `'d31`, `'sd-` as `-'sd5`, `'b00011111` (every bit). A 1-bit value is its bit alone.
pub fn format_radix(bits: &str, radix: Radix) -> String {
    if bits.is_empty() || !bits.chars().all(|c| matches!(c, '0' | '1' | 'x' | 'z' | 'X' | 'Z')) {
        return bits.to_string();
    }
    if bits.len() == 1 {
        return bits.to_ascii_lowercase();
    }
    let unknown = bits.chars().any(|c| !matches!(c, '0' | '1'));
    match radix {
        Radix::Bin => format!("'b{}", bits.to_ascii_lowercase()),
        Radix::Hex => format!("'h{}", hex_digits(bits)),
        Radix::Dec if unknown => "'dx".into(),
        Radix::Signed if unknown => "'sdx".into(),
        Radix::Dec => match to_u64(bits) {
            Some(n) => format!("'d{n}"),
            None => format_radix(bits, Radix::Hex),
        },
        Radix::Signed => match to_u64(bits) {
            Some(n) => {
                let w = bits.len() as u32;
                let v = if w < 64 && bits.starts_with('1') { n as i64 - (1i64 << w) } else { n as i64 };
                if v < 0 { format!("-'sd{}", v.unsigned_abs()) } else { format!("'sd{v}") }
            }
            None => format_radix(bits, Radix::Hex),
        },
    }
}

/// Hex digits of `bits` without leading zeros (one digit at least); a nibble with an x or z
/// reads x or z.
fn hex_digits(bits: &str) -> String {
    let pad = (4 - bits.len() % 4) % 4;
    let padded: String = "0".repeat(pad) + bits;
    let digits: String = padded
        .as_bytes()
        .chunks(4)
        .map(|nib| {
            let s = std::str::from_utf8(nib).unwrap();
            if s.contains(['x', 'X']) {
                'x'
            } else if s.contains(['z', 'Z']) {
                'z'
            } else {
                char::from_digit(u32::from_str_radix(s, 2).unwrap(), 16).unwrap()
            }
        })
        .collect();
    let t = digits.trim_start_matches('0');
    if t.is_empty() { "0".into() } else { t.into() }
}

/// A value as typed or shown, for comparing: lower case, without a Verilog base prefix (`'h`,
/// `8'h`, `'sd`…) and without leading zeros, its sign kept. A name stays as it is.
pub fn plain_number(text: &str) -> String {
    let t = text.trim().to_ascii_lowercase();
    let (neg, rest) = match t.strip_prefix('-') { Some(r) => (true, r), None => (false, t.as_str()) };
    let body = match rest.find('\'') {
        Some(q) if rest[..q].chars().all(|c| c.is_ascii_digit()) => {
            let after = &rest[q + 1..];
            let after = after.strip_prefix('s').unwrap_or(after);
            match after.chars().next() {
                Some('h' | 'd' | 'b' | 'o') => &after[1..],
                _ => return t,
            }
        }
        Some(_) => return t,
        None => rest,
    };
    let body = body.replace('_', "");
    if body.is_empty() || !body.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, 'x' | 'z')) {
        return t;
    }
    let digits = body.trim_start_matches('0');
    let digits = if digits.is_empty() { "0" } else { digits };
    if neg && digits != "0" { format!("-{digits}") } else { digits.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radix_formats_as_verilog_numbers() {
        assert_eq!(format_radix("00010011", Radix::Hex), "'h13", "no leading zeros");
        assert_eq!(format_radix("10011", Radix::Hex), "'h13");
        assert_eq!(format_radix("00000000", Radix::Hex), "'h0");
        assert_eq!(format_radix("1x0011", Radix::Hex), "'hx3");
        assert_eq!(format_radix("0000x011", Radix::Hex), "'hx", "a leading zero nibble goes, one with an x reads x");
        assert_eq!(format_radix("11111110", Radix::Signed), "-'sd2");
        assert_eq!(format_radix("01111110", Radix::Signed), "'sd126");
        assert_eq!(format_radix("11111110", Radix::Dec), "'d254");
        assert_eq!(format_radix("1z", Radix::Dec), "'dx");
        assert_eq!(format_radix("0011", Radix::Bin), "'b0011", "binary keeps every bit");
        assert_eq!(format_radix("1", Radix::Hex), "1", "one bit: the bit alone");
        assert_eq!(format_radix("Z", Radix::Dec), "z");
    }

    #[test]
    fn typed_and_shown_values_compare_without_base_and_leading_zeros() {
        for (a, b) in [("'h13", "13"), ("8'h13", "0013"), ("'b0011", "11"), ("'d254", "254"), ("-'sd2", "-2"), ("'hX3", "x3"), ("'h0", "0")] {
            assert_eq!(plain_number(a), plain_number(b), "{a} ~ {b}");
        }
        assert_eq!(plain_number("IDLE"), "idle", "a name is a name");
        assert_ne!(plain_number("'h13"), plain_number("'h14"));
    }
}
