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

pub fn format_radix(bits: &str, radix: Radix) -> String {
    if bits.is_empty() || !bits.chars().all(|c| matches!(c, '0' | '1' | 'x' | 'z' | 'X' | 'Z')) {
        return bits.to_string();
    }
    let unknown = bits.chars().any(|c| !matches!(c, '0' | '1'));
    match radix {
        Radix::Bin => bits.to_string(),
        Radix::Hex => {
            let pad = (4 - bits.len() % 4) % 4;
            let padded: String = "0".repeat(pad) + bits;
            padded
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
                .collect()
        }
        Radix::Dec | Radix::Signed if unknown => "x".into(),
        Radix::Dec => match to_u64(bits) {
            Some(n) => n.to_string(),
            None => format_radix(bits, Radix::Hex),
        },
        Radix::Signed => match to_u64(bits) {
            Some(n) => {
                let w = bits.len() as u32;
                if w < 64 && bits.starts_with('1') { (n as i64 - (1i64 << w)).to_string() } else { (n as i64).to_string() }
            }
            None => format_radix(bits, Radix::Hex),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn radix_formats() {
        assert_eq!(format_radix("00010011", Radix::Hex), "13");
        assert_eq!(format_radix("10011", Radix::Hex), "13");
        assert_eq!(format_radix("1x0011", Radix::Hex), "x3");
        assert_eq!(format_radix("11111110", Radix::Signed), "-2");
        assert_eq!(format_radix("11111110", Radix::Dec), "254");
        assert_eq!(format_radix("1z", Radix::Dec), "x");
    }
}
